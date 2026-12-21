//! Find Eos consoles on the local network.
//!
//! Every Eos console (and Nomad) runs an OSC TCP server on port 3032. The scan
//! tries that port on each address of the local subnet(s). For each address
//! that answers, it sends `/eos/get/version` and waits for `/eos/out/get/version`,
//! so only real Eos systems are reported.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rosc::{decoder, encoder, OscMessage, OscPacket, OscType};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;

use crate::eos::{frame, unframe};

pub const EOS_TCP_PORT: u16 = 3032;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
const REPLY_TIMEOUT: Duration = Duration::from_millis(1200);
/// Never scan more than this many addresses per interface (a /22).
const MAX_HOSTS_PER_NET: u32 = 1022;

#[derive(Debug, Clone, PartialEq)]
pub struct Console {
    pub ip: IpAddr,
    /// Eos version string, if the console answered.
    pub version: Option<String>,
    /// Whether this is the computer the bridge is running on.
    pub this_computer: bool,
}

#[derive(Debug, Default, Clone)]
pub struct ScanState {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub networks: Vec<String>,
    pub found: Vec<Console>,
    pub error: Option<String>,
}

pub type SharedScan = Arc<Mutex<ScanState>>;

fn lock(s: &SharedScan) -> std::sync::MutexGuard<'_, ScanState> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// Addresses to try: this machine, plus every host on each private IPv4 network
/// it's connected to.
pub fn targets() -> (Vec<(Ipv4Addr, bool)>, Vec<String>) {
    let mut hosts: Vec<(Ipv4Addr, bool)> = vec![(Ipv4Addr::LOCALHOST, true)];
    let mut nets = vec![];
    let ifaces = if_addrs::get_if_addrs().unwrap_or_default();
    for iface in ifaces {
        let if_addrs::IfAddr::V4(v4) = iface.addr else {
            continue;
        };
        let ip = v4.ip;
        if ip.is_loopback() || !(ip.is_private() || ip.is_link_local()) {
            continue;
        }
        // Use the real netmask, but no bigger than a /22 to keep the scan quick.
        let prefix = v4.prefixlen.clamp(22, 30);
        let mask = u32::MAX << (32 - prefix);
        let net = u32::from(ip) & mask;
        let size = (!mask).min(MAX_HOSTS_PER_NET + 1);
        nets.push(format!(
            "{}/{} ({})",
            Ipv4Addr::from(net),
            prefix,
            iface.name
        ));
        for h in 1..size {
            let addr = Ipv4Addr::from(net + h);
            if !hosts.iter().any(|(a, _)| *a == addr) {
                hosts.push((addr, addr == ip));
            }
        }
    }
    (hosts, nets)
}

/// Ask one address whether it's an Eos console. `None` if nothing is listening.
pub async fn probe(addr: SocketAddr) -> Option<Option<String>> {
    let mut stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .ok()?
        .ok()?;
    let req = OscPacket::Message(OscMessage {
        addr: "/eos/get/version".into(),
        args: vec![],
    });
    let bytes = encoder::encode(&req).ok()?;
    if stream.write_all(&frame(&bytes, false)).await.is_err() {
        return Some(None);
    }
    let version = tokio::time::timeout(REPLY_TIMEOUT, async {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
            for pkt in unframe(&mut buf, false) {
                if let Ok((_, p)) = decoder::decode_udp(&pkt) {
                    if let Some(v) = find_version(p) {
                        return Some(v);
                    }
                }
            }
        }
    })
    .await
    .ok()
    .flatten();
    let _ = stream.shutdown().await;
    Some(version)
}

fn find_version(p: OscPacket) -> Option<String> {
    match p {
        OscPacket::Message(m) if m.addr == "/eos/out/get/version" => match m.args.first() {
            Some(OscType::String(s)) => Some(s.clone()),
            Some(other) => Some(format!("{other:?}")),
            None => Some(String::new()),
        },
        OscPacket::Message(_) => None,
        OscPacket::Bundle(b) => b.content.into_iter().find_map(find_version),
    }
}

/// Run a scan on a background thread, reporting progress into `state`.
pub fn start(state: SharedScan, repaint: crate::engine::Repaint) {
    {
        let mut s = lock(&state);
        if s.running {
            return;
        }
        *s = ScanState {
            running: true,
            ..Default::default()
        };
    }
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let mut s = lock(&state);
                s.running = false;
                s.error = Some(e.to_string());
                return;
            }
        };
        rt.block_on(async {
            let (hosts, nets) = targets();
            {
                let mut s = lock(&state);
                s.total = hosts.len();
                s.networks = nets;
            }
            repaint();
            let sem = Arc::new(Semaphore::new(96));
            let mut tasks = vec![];
            for (ip, this_computer) in hosts {
                let sem = sem.clone();
                let state = state.clone();
                let repaint = repaint.clone();
                tasks.push(tokio::spawn(async move {
                    let _permit = sem.acquire().await;
                    let result = probe(SocketAddr::new(IpAddr::V4(ip), EOS_TCP_PORT)).await;
                    let mut s = lock(&state);
                    s.done += 1;
                    if let Some(version) = result {
                        // Only list things that really answered like Eos.
                        if version.is_some() {
                            s.found.push(Console {
                                ip: IpAddr::V4(ip),
                                version,
                                this_computer,
                            });
                            s.found.sort_by_key(|c| (!c.this_computer, c.ip));
                        }
                    }
                    drop(s);
                    repaint();
                }));
            }
            for t in tasks {
                let _ = t.await;
            }
        });
        lock(&state).running = false;
        repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn recognises_an_eos_reply() {
        // A fake console that answers /eos/get/version.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 256];
            let _ = sock.read(&mut buf).await;
            let reply = encoder::encode(&OscPacket::Message(OscMessage {
                addr: "/eos/out/get/version".into(),
                args: vec![OscType::String("3.3.1.12".into())],
            }))
            .unwrap();
            sock.write_all(&frame(&reply, false)).await.unwrap();
        });
        assert_eq!(probe(addr).await, Some(Some("3.3.1.12".into())));
    }

    #[tokio::test]
    async fn nothing_listening() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        assert_eq!(probe(addr).await, None);
    }

    #[test]
    fn targets_include_localhost() {
        let (hosts, _) = targets();
        assert!(hosts.contains(&(Ipv4Addr::LOCALHOST, true)));
    }
}
