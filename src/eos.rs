//! OSC connection to an ETC Eos console (or Nomad).
//!
//! Two ways to talk to Eos:
//!
//! - **UDP**: send to `host:send_port`, listen on `listen_port`. Eos must be
//!   told this computer's IP as its "OSC TX IP".
//! - **TCP**: connect to Eos's built-in OSC server (port 3032, OSC 1.0
//!   length-prefixed, or 3037, OSC 1.1 SLIP). Eos replies over the same
//!   connection, so nothing in Eos has to point back at this computer.
//!   This is the easy option when the bridge runs on another machine.
//!
//! Either way, incoming messages are decoded into [`EosEvent`]s and handed to
//! the engine over a channel.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use rosc::{decoder, encoder, OscMessage, OscPacket, OscType};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tracing::{debug, trace, warn};

use crate::mapping::{EosConfig, Transport};

/// A user Eos lists for the show (`/eos/out/get/userlist`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EosUser {
    pub id: u32,
    /// The console the user is on, from `/eos/out/get/userlist`: its type
    /// ("ETCnomad") and its computer name. Eos sends no user labels over OSC.
    pub kind: String,
    pub name: String,
}

impl EosUser {
    /// "User 1: Scott M" with a name typed into the app, otherwise
    /// "User 1: Scotts-SmackBoo (ETCnomad)" from the console Eos reports.
    pub fn title(&self, custom: Option<&str>) -> String {
        if let Some(n) = custom.map(str::trim).filter(|n| !n.is_empty()) {
            return format!("User {}: {n}", self.id);
        }
        match (self.name.is_empty(), self.kind.is_empty()) {
            (true, true) => format!("User {}", self.id),
            (false, true) => format!("User {}: {}", self.id, self.name),
            (true, false) => format!("User {}: {}", self.id, self.kind),
            (false, false) => format!("User {}: {} ({})", self.id, self.name, self.kind),
        }
    }
}

#[derive(Debug, Clone)]
pub enum EosEvent {
    /// A fader level pushed by Eos, normalised to 0..1.
    FaderLevel { bank: u32, index: u32, level: f32 },
    /// A fader's label (sent when a fader bank changes page). Empty = nothing on it.
    FaderName {
        bank: u32,
        #[allow(dead_code)]
        index: u32,
        name: String,
    },
    /// How many palettes / presets of a kind (`cp`, `fp`, `bp`, `ip`, `preset`) exist.
    PaletteCount { kind: String, count: u32 },
    /// One palette / preset: its list position, number and label.
    Palette {
        kind: String,
        index: u32,
        number: String,
        label: String,
    },
    /// A parameter of the current selection, e.g. `pan` or `color/hue`, 0..1.
    Param { path: String, value: f32 },
    /// One of the encoder wheels Eos shows for the current selection, e.g.
    /// index 3, label "Hue  [120]". An empty label means the wheel went away.
    Wheel {
        index: u32,
        label: String,
        value: Option<f32>,
    },
    /// Number of channels currently selected.
    SelectedCount(u32),
    /// The selection as Eos shows it ("1-5 [..] Desc"), empty when nothing is
    /// selected. Changes whenever the selection does, even if the count doesn't.
    ActiveChan(String),
    /// Text Eos shows for the active or pending cue, e.g. "1/5 Opening 3.0 100%".
    CueText { pending: bool, text: String },
    /// The console was locked or unlocked (`/eos/out/event/locked`).
    Locked(bool),
    /// A softkey label Eos shows (`/eos/out/softkey/<n>`); empty = no softkey.
    Softkey { index: u32, label: String },
    /// The users in the show: (user id, console type, console name).
    Users(Vec<EosUser>, String),

    /// The OSC user's command line, e.g. "LIVE: Cue 1 : Chan 1 Thru 5 @".
    CmdLine(String),
    /// The open show's name (from its file name). Empty when the show was cleared.
    ShowName(String),
    /// How far the active cue has run, 0..1.
    CueProgress(f32),
    /// A TCP connection to Eos was (re)established: subscribe again.
    Connected,
    /// The TCP connection to Eos dropped; the bridge keeps retrying.
    Disconnected(String),
    /// Anything else (used only to detect that Eos is talking to us).
    Other,
}

enum Link {
    Udp {
        sock: Arc<UdpSocket>,
        target: SocketAddr,
    },
    Tcp {
        out: mpsc::UnboundedSender<Vec<u8>>,
    },
}

pub struct EosClient {
    link: Link,
    describe: String,
    /// The OSC user whose `/eos/out/user/<n>/...` messages are read.
    user: Arc<AtomicU32>,
}

impl EosClient {
    /// Read another user's selection and command line from now on.
    pub fn set_user(&self, user: u32) {
        self.user.store(user, Ordering::Relaxed);
    }

    pub async fn connect(cfg: &EosConfig) -> Result<(Self, mpsc::UnboundedReceiver<EosEvent>)> {
        match cfg.transport {
            Transport::Udp => Self::connect_udp(cfg).await,
            Transport::Tcp | Transport::TcpSlip => Ok(Self::connect_tcp(cfg)),
        }
    }

    async fn connect_udp(cfg: &EosConfig) -> Result<(Self, mpsc::UnboundedReceiver<EosEvent>)> {
        let sock = UdpSocket::bind(("0.0.0.0", cfg.listen_port))
            .await
            .with_context(|| {
                format!(
                    "could not listen on UDP port {} (is another bridge already running?)",
                    cfg.listen_port
                )
            })?;
        let target = tokio::net::lookup_host((cfg.host.as_str(), cfg.send_port))
            .await
            .with_context(|| format!("could not resolve Eos host {:?}", cfg.host))?
            .next()
            .with_context(|| format!("no address found for Eos host {:?}", cfg.host))?;

        let sock = Arc::new(sock);
        let (tx, rx) = mpsc::unbounded_channel();
        let user = Arc::new(AtomicU32::new(cfg.user));
        let ruser = user.clone();
        let rsock = sock.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 65536];
            loop {
                match rsock.recv_from(&mut buf).await {
                    Ok((n, _from)) => match decoder::decode_udp(&buf[..n]) {
                        Ok((_, packet)) => {
                            if !dispatch(packet, ruser.load(Ordering::Relaxed), &tx) {
                                return;
                            }
                        }
                        Err(e) => debug!("bad OSC packet from Eos: {e:?}"),
                    },
                    Err(e) => {
                        // Windows reports ICMP "port unreachable" as a recv error
                        // when Eos isn't listening yet; just keep going.
                        trace!("OSC recv error: {e}");
                    }
                }
            }
        });

        let local = sock
            .local_addr()
            .map(|a| a.port())
            .unwrap_or(cfg.listen_port);
        let describe = format!("UDP: sending to {target}, listening on {local}");
        Ok((
            Self {
                link: Link::Udp { sock, target },
                describe,
                user,
            },
            rx,
        ))
    }

    fn connect_tcp(cfg: &EosConfig) -> (Self, mpsc::UnboundedReceiver<EosEvent>) {
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let slip = cfg.transport == Transport::TcpSlip;
        let addr = format!("{}:{}", cfg.host, cfg.tcp_port);
        let describe = format!(
            "TCP {}: connecting to {addr}",
            if slip { "SLIP" } else { "OSC 1.0" }
        );
        let user = Arc::new(AtomicU32::new(cfg.user));
        tokio::spawn(tcp_loop(addr, slip, user.clone(), ev_tx, out_rx));
        (
            Self {
                link: Link::Tcp { out: out_tx },
                describe,
                user,
            },
            ev_rx,
        )
    }

    pub fn describe(&self) -> &str {
        &self.describe
    }

    pub async fn send(&self, addr: &str, args: Vec<OscType>) {
        trace!("OSC -> {addr} {args:?}");
        let packet = OscPacket::Message(OscMessage {
            addr: addr.to_string(),
            args,
        });
        let bytes = match encoder::encode(&packet) {
            Ok(b) => b,
            Err(e) => {
                warn!("OSC encode failed for {addr}: {e:?}");
                return;
            }
        };
        match &self.link {
            Link::Udp { sock, target } => {
                if let Err(e) = sock.send_to(&bytes, *target).await {
                    warn!("OSC send to {target} failed: {e}");
                }
            }
            Link::Tcp { out } => {
                let _ = out.send(bytes);
            }
        }
    }

    pub async fn send_msg(&self, msg: OscMessage) {
        self.send(&msg.addr, msg.args).await;
    }
}

const SLIP_END: u8 = 0xC0;
const SLIP_ESC: u8 = 0xDB;
const SLIP_ESC_END: u8 = 0xDC;
const SLIP_ESC_ESC: u8 = 0xDD;

/// Frame one OSC packet for the TCP stream.
pub fn frame(packet: &[u8], slip: bool) -> Vec<u8> {
    if !slip {
        let mut out = (packet.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(packet);
        return out;
    }
    let mut out = Vec::with_capacity(packet.len() + 4);
    out.push(SLIP_END);
    for &b in packet {
        match b {
            SLIP_END => out.extend_from_slice(&[SLIP_ESC, SLIP_ESC_END]),
            SLIP_ESC => out.extend_from_slice(&[SLIP_ESC, SLIP_ESC_ESC]),
            b => out.push(b),
        }
    }
    out.push(SLIP_END);
    out
}

/// Pull complete packets out of the receive buffer, leaving any partial one.
pub fn unframe(buf: &mut Vec<u8>, slip: bool) -> Vec<Vec<u8>> {
    let mut packets = vec![];
    if !slip {
        loop {
            if buf.len() < 4 {
                break;
            }
            let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
            if buf.len() < 4 + len {
                break;
            }
            packets.push(buf[4..4 + len].to_vec());
            buf.drain(..4 + len);
        }
        return packets;
    }
    while let Some(end) = buf.iter().position(|&b| b == SLIP_END) {
        let raw: Vec<u8> = buf.drain(..=end).collect();
        let mut pkt = Vec::with_capacity(raw.len());
        let mut esc = false;
        for &b in &raw[..raw.len() - 1] {
            match (esc, b) {
                (true, SLIP_ESC_END) => pkt.push(SLIP_END),
                (true, SLIP_ESC_ESC) => pkt.push(SLIP_ESC),
                (true, other) => pkt.push(other),
                (false, SLIP_ESC) => {
                    esc = true;
                    continue;
                }
                (false, b) => pkt.push(b),
            }
            esc = false;
        }
        if !pkt.is_empty() {
            packets.push(pkt);
        }
    }
    packets
}

/// Keep a TCP connection to Eos open, reconnecting every couple of seconds.
async fn tcp_loop(
    addr: String,
    slip: bool,
    user: Arc<AtomicU32>,
    events: mpsc::UnboundedSender<EosEvent>,
    mut out: mpsc::UnboundedReceiver<Vec<u8>>,
) {
    let mut announced_failure = false;
    loop {
        if events.is_closed() {
            return;
        }
        let stream = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(&addr)).await;
        let stream = match stream {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                if !announced_failure {
                    let _ = events.send(EosEvent::Disconnected(format!(
                        "can't reach Eos at {addr}: {e}"
                    )));
                    announced_failure = true;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            Err(_) => {
                if !announced_failure {
                    let _ = events.send(EosEvent::Disconnected(format!(
                        "timed out connecting to Eos at {addr}"
                    )));
                    announced_failure = true;
                }
                continue;
            }
        };
        announced_failure = false;
        let _ = stream.set_nodelay(true);
        // Never replay button presses queued while we were disconnected.
        while out.try_recv().is_ok() {}
        if events.send(EosEvent::Connected).is_err() {
            return;
        }

        let (mut rd, mut wr) = stream.into_split();
        let mut buf = Vec::with_capacity(8192);
        let mut chunk = vec![0u8; 8192];
        let reason = loop {
            tokio::select! {
                msg = out.recv() => match msg {
                    None => return, // engine gone
                    Some(bytes) => {
                        if let Err(e) = wr.write_all(&frame(&bytes, slip)).await {
                            break format!("send failed: {e}");
                        }
                    }
                },
                r = rd.read(&mut chunk) => match r {
                    Ok(0) => break "Eos closed the connection".to_string(),
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        for pkt in unframe(&mut buf, slip) {
                            match decoder::decode_udp(&pkt) {
                                Ok((_, p)) => {
                                    if !dispatch(p, user.load(Ordering::Relaxed), &events) {
                                        return;
                                    }
                                }
                                Err(e) => debug!("bad OSC packet from Eos: {e:?}"),
                            }
                        }
                        if buf.len() > 1 << 20 {
                            break "garbage on the connection".to_string();
                        }
                    }
                    Err(e) => break format!("receive failed: {e}"),
                },
            }
        };
        let _ = events.send(EosEvent::Disconnected(format!(
            "lost Eos at {addr}: {reason}"
        )));
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Builders for the Eos OSC commands the bridge uses.
pub mod cmd {
    use rosc::{OscMessage, OscType};

    fn m(addr: String, args: Vec<OscType>) -> OscMessage {
        OscMessage { addr, args }
    }

    pub fn subscribe() -> OscMessage {
        m("/eos/subscribe".into(), vec![OscType::Int(1)])
    }
    pub fn ping() -> OscMessage {
        m("/eos/ping".into(), vec![])
    }
    pub fn fader_bank_config(bank: u32, count: u32) -> OscMessage {
        m(format!("/eos/fader/{bank}/config/{count}"), vec![])
    }
    /// Set up (or jump) a fader bank straight to `page`.
    pub fn fader_bank_page(bank: u32, page: u32, count: u32) -> OscMessage {
        m(format!("/eos/fader/{bank}/config/{page}/{count}"), vec![])
    }
    /// How many palettes / presets of a kind exist (answered on `/eos/out/get/<kind>/count`).
    pub fn palette_count(kind: &str) -> OscMessage {
        m(format!("/eos/get/{kind}/count"), vec![])
    }
    /// Details of the palette at list position `index` (0-based).
    pub fn palette_at(kind: &str, index: u32) -> OscMessage {
        m(format!("/eos/get/{kind}/index/{index}"), vec![])
    }
    /// Fire palette / preset `number` on the selection.
    pub fn palette_fire(kind: &str, number: &str) -> OscMessage {
        m(format!("/eos/{kind}/{number}/fire"), vec![])
    }
    pub fn set_fader(bank: u32, index: u32, level01: f32) -> OscMessage {
        m(
            format!("/eos/fader/{bank}/{index}"),
            vec![OscType::Float(level01.clamp(0.0, 1.0))],
        )
    }
    pub fn fader_page(bank: u32, delta: i32) -> OscMessage {
        m(format!("/eos/fader/{bank}/page/{delta}"), vec![])
    }
    /// Press (`down`) or release softkey 1-12 (6 softkeys on 2 pages).
    pub fn softkey(index: u32, down: bool) -> OscMessage {
        m(
            format!("/eos/softkey/{index}"),
            vec![OscType::Float(if down { 1.0 } else { 0.0 })],
        )
    }
    pub fn key(name: &str) -> OscMessage {
        m(format!("/eos/key/{name}"), vec![])
    }
    /// `value01` is 0..1; Eos expects a percentage.
    pub fn set_param(path: &str, value01: f32) -> OscMessage {
        m(
            format!("/eos/param/{path}"),
            vec![OscType::Float(value01.clamp(0.0, 1.0) * 100.0)],
        )
    }
    /// Turn an Eos encoder wheel by `ticks` (relative, like the console's own
    /// encoders), so the value moves from wherever it is now and never jumps.
    pub fn wheel(path: &str, ticks: i32, fine: bool) -> OscMessage {
        let name = match path {
            "color/hue" => "hue",
            "color/sat" => "saturation",
            "color_wheel" => "color_select",
            "gobo" => "gobo_select",
            "gobo_rotate" => "gobo_ind\\spd",
            other => other,
        };
        let mode = if fine { "fine" } else { "coarse" };
        m(
            format!("/eos/wheel/{mode}/{name}"),
            vec![OscType::Int(ticks)],
        )
    }
    /// Turn the wheel Eos lists at `index` for the current selection
    /// (from `/eos/out/active/wheel/<index>`). Works for every parameter the
    /// selection has, whatever Eos calls it.
    pub fn active_wheel(index: u32, ticks: i32, fine: bool) -> OscMessage {
        let mode = if fine { "fine" } else { "coarse" };
        m(
            format!("/eos/active/wheel/{mode}/{index}"),
            vec![OscType::Int(ticks)],
        )
    }
    /// Ask for the OSC user's selected channels (answered on `/eos/out/get/chans`).
    pub fn get_selected_count() -> OscMessage {
        m("/eos/get/chans".into(), vec![])
    }
    /// Ask for the show's users (answered on `/eos/out/get/userlist`).
    pub fn get_user_list() -> OscMessage {
        m("/eos/get/userlist".into(), vec![])
    }
    /// Ask for the show file's path (answered on `/eos/out/get/show/path`).
    pub fn get_show_path() -> OscMessage {
        m("/eos/get/show/path".into(), vec![])
    }
    /// Make OSC act as this Eos user, so selection and the command line match
    /// what's happening on the console for that user.
    pub fn set_user(user: u32) -> OscMessage {
        m("/eos/user".into(), vec![OscType::Int(user as i32)])
    }
    pub fn sub_level(sub: u32, level01: f32) -> OscMessage {
        m(
            format!("/eos/sub/{sub}"),
            vec![OscType::Float(level01.clamp(0.0, 1.0))],
        )
    }
    pub fn sub_fire(sub: u32, down: bool) -> OscMessage {
        m(
            format!("/eos/sub/{sub}/fire"),
            vec![OscType::Float(if down { 1.0 } else { 0.0 })],
        )
    }
    pub fn macro_fire(number: u32) -> OscMessage {
        m("/eos/macro/fire".into(), vec![OscType::Int(number as i32)])
    }
    pub fn new_command(text: &str) -> OscMessage {
        m(
            "/eos/newcmd".into(),
            vec![OscType::String(text.to_string())],
        )
    }
}

/// Returns false once the engine has gone away.
fn dispatch(packet: OscPacket, user: u32, tx: &mpsc::UnboundedSender<EosEvent>) -> bool {
    match packet {
        OscPacket::Message(msg) => {
            trace!("OSC <- {} {:?}", msg.addr, msg.args);
            let ev = parse(&msg, user).unwrap_or(EosEvent::Other);
            tx.send(ev).is_ok()
        }
        OscPacket::Bundle(b) => b.content.into_iter().all(|p| dispatch(p, user, tx)),
    }
}

fn arg_f32(msg: &OscMessage, i: usize) -> Option<f32> {
    let v = match msg.args.get(i)? {
        OscType::Float(f) => *f,
        OscType::Double(d) => *d as f32,
        OscType::Int(n) => *n as f32,
        OscType::Long(n) => *n as f32,
        OscType::String(s) => s.trim().parse().ok()?,
        _ => return None,
    };
    v.is_finite().then_some(v)
}

/// Decode the Eos output messages the bridge cares about.
pub fn parse(msg: &OscMessage, user: u32) -> Option<EosEvent> {
    let a = msg.addr.as_str();

    // Fader levels: /eos/fader/<bank>/<index> or /eos/out/fader/<bank>/<index>
    if let Some(rest) = a
        .strip_prefix("/eos/out/fader/")
        .or_else(|| a.strip_prefix("/eos/fader/"))
    {
        // Labels: /eos/fader/<bank>/<index>/name = "Cue 1/2"
        if let Some(r) = rest.strip_suffix("/name") {
            let mut parts = r.split('/');
            if let (Some(Ok(bank)), Some(Ok(index)), None) = (
                parts.next().map(str::parse),
                parts.next().map(str::parse),
                parts.next(),
            ) {
                let name = match msg.args.first() {
                    Some(OscType::String(s)) => s.trim().to_string(),
                    _ => String::new(),
                };
                return Some(EosEvent::FaderName { bank, index, name });
            }
            return None;
        }
        let mut parts = rest.split('/');
        if let (Some(b), Some(i), None) = (parts.next(), parts.next(), parts.next()) {
            if let (Ok(bank), Ok(index)) = (b.parse(), i.parse()) {
                let raw = arg_f32(msg, 0)?;
                // Some Eos builds send 0..1, others 0..100.
                let level = if raw > 1.0 { raw / 100.0 } else { raw }.clamp(0.0, 1.0);
                return Some(EosEvent::FaderLevel { bank, index, level });
            }
        }
        return None;
    }

    // The OSC user's command line (only ever sent for that user).
    if a == "/eos/out/cmd" || a == format!("/eos/out/user/{user}/cmd") {
        let text = match msg.args.first() {
            Some(OscType::String(s)) => s.trim().to_string(),
            _ => String::new(),
        };
        return Some(EosEvent::CmdLine(text));
    }

    // Users: <args per user (3)>, then (<id>, <console type>, <console name>) each.
    if a == "/eos/out/get/userlist" {
        let per = arg_f32(msg, 0).map_or(3, |v| v as usize).max(1);
        let text = |i: usize| match msg.args.get(i) {
            Some(OscType::String(s)) => s.trim().to_string(),
            _ => String::new(),
        };
        let mut users: Vec<EosUser> = msg.args[1.min(msg.args.len())..]
            .chunks(per)
            .enumerate()
            .filter_map(|(k, _)| {
                let base = 1 + k * per;
                let id = arg_f32(msg, base)?;
                // Any further texts a newer Eos adds go after the second.
                let rest: Vec<String> = (base + 2..base + per)
                    .map(text)
                    .filter(|t| !t.is_empty())
                    .collect();
                (id >= 0.0).then(|| EosUser {
                    id: id as u32,
                    kind: text(base + 1),
                    name: rest.join(" | "),
                })
            })
            .collect();
        users.sort_by_key(|u| u.id);
        users.dedup_by_key(|u| u.id);
        return Some(EosEvent::Users(users, format!("{:?}", msg.args)));
    }

    // The show: its file path when asked, and every time a show is saved, loaded
    // or cleared (/eos/out/event/show/<saved|loaded|cleared> = <path>).
    if a == "/eos/out/get/show/path"
        || a == "/eos/out/show/name"
        || a.starts_with("/eos/out/event/show/")
    {
        let text = match msg.args.first() {
            Some(OscType::String(s)) => s.as_str(),
            _ => "",
        };
        if a.ends_with("/cleared") {
            return Some(EosEvent::ShowName(String::new()));
        }
        let name = if a == "/eos/out/show/name" {
            text.trim().to_string()
        } else {
            show_name(text)
        };
        return Some(EosEvent::ShowName(name));
    }

    // Console lockout: /eos/out/event/locked = 1 (locked) or 0 (unlocked).
    if a == "/eos/out/event/locked" {
        let on = match msg.args.first() {
            None => true,
            Some(OscType::Bool(b)) => *b,
            Some(OscType::String(s)) => matches!(s.trim(), "1" | "true" | "True" | "locked"),
            Some(_) => arg_f32(msg, 0).is_some_and(|v| v > 0.5),
        };
        return Some(EosEvent::Locked(on));
    }

    // Active (selected) channels as text, e.g. "41 [0] Desc @ 773" or "1-5, 8 [..]".
    // Empty when nothing is selected.
    if a == "/eos/out/active/chan" || a == "/eos/out/get/chans" {
        let text = match msg.args.first() {
            Some(OscType::String(s)) => s.as_str(),
            None => "",
            _ => return None,
        };
        if a == "/eos/out/active/chan" {
            return Some(EosEvent::ActiveChan(text.trim().to_string()));
        }
        return Some(EosEvent::SelectedCount(count_channels(text)));
    }

    // Palettes and presets: /eos/out/get/<kind>/count and
    // /eos/out/get/<kind>/<number>/list/<arg index>/<arg count> = index, uid, label, ...
    if let Some(rest) = a.strip_prefix("/eos/out/get/") {
        let parts: Vec<&str> = rest.split('/').collect();
        if let Some(kind) = parts.first().filter(|k| PALETTE_KINDS.contains(k)) {
            if parts.len() == 2 && parts[1] == "count" {
                let count = arg_f32(msg, 0)?.max(0.0) as u32;
                return Some(EosEvent::PaletteCount {
                    kind: kind.to_string(),
                    count,
                });
            }
            if parts.len() == 5 && parts[2] == "list" && parts[3] == "0" {
                let index = arg_f32(msg, 0)?.max(0.0) as u32;
                let label = match msg.args.get(2) {
                    Some(OscType::String(s)) => s.trim().to_string(),
                    _ => String::new(),
                };
                return Some(EosEvent::Palette {
                    kind: kind.to_string(),
                    index,
                    number: parts[1].to_string(),
                    label,
                });
            }
        }
        return None;
    }

    // Playback: /eos/out/active/cue/text, /eos/out/pending/cue/text, /eos/out/active/cue
    for (prefix, pending) in [
        ("/eos/out/active/cue", false),
        ("/eos/out/pending/cue", true),
    ] {
        if a == format!("{prefix}/text") {
            let text = match msg.args.first() {
                Some(OscType::String(s)) => s.trim().to_string(),
                _ => String::new(),
            };
            return Some(EosEvent::CueText { pending, text });
        }
    }
    if a == "/eos/out/active/cue" {
        let v = arg_f32(msg, 0)?;
        return Some(EosEvent::CueProgress(
            if v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0),
        ));
    }

    // Encoder wheels for the selection: /eos/out/active/wheel/<n> = "Hue  [120]", <category>, <value>
    // Softkey labels: /eos/out/softkey/<n> = "Fan"
    if let Some(n) = a.strip_prefix("/eos/out/softkey/") {
        let index = n.parse().ok()?;
        let label = match msg.args.first() {
            Some(OscType::String(s)) => s.trim().to_string(),
            _ => String::new(),
        };
        return Some(EosEvent::Softkey { index, label });
    }

    if let Some(n) = a.strip_prefix("/eos/out/active/wheel/") {
        let index = n.parse().ok()?;
        let label = match msg.args.first() {
            Some(OscType::String(s)) => s.clone(),
            _ => String::new(),
        };
        let value = arg_f32(msg, 2);
        return Some(EosEvent::Wheel {
            index,
            label,
            value,
        });
    }

    let user_sel = format!("/eos/out/user/{user}/selected/");

    // Selection count
    if a == "/eos/out/selected/count"
        || a == "/eos/out/active/chan/count"
        || a.strip_prefix(&user_sel) == Some("count")
    {
        let n = arg_f32(msg, 0)?;
        return Some(EosEvent::SelectedCount(n.max(0.0) as u32));
    }
    if a.strip_prefix(&user_sel) == Some("channels") {
        return Some(EosEvent::SelectedCount(msg.args.len() as u32));
    }

    // Parameters of the selection
    let param_rest = a.strip_prefix("/eos/out/param/").or_else(|| {
        a.strip_prefix(&user_sel)
            .and_then(|r| r.strip_prefix("param/"))
    });
    if let Some(rest) = param_rest {
        let v = arg_f32(msg, 0)?;
        let path = rest.strip_suffix("/percent").unwrap_or(rest).to_string();
        return Some(EosEvent::Param {
            path,
            value: (v / 100.0).clamp(0.0, 1.0),
        });
    }

    None
}

/// A cue as Eos describes it: "1/5 Opening 3.0 100%" -> list "1", cue "5",
/// label "Opening". Empty text means no cue.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CueInfo {
    pub list: String,
    pub cue: String,
    pub label: String,
}

/// A show's name from its file path: "C:\\...\\Winter Gala.esf3d" -> "Winter Gala".
/// Any date or time Eos adds when saving ("Winter Gala 2026-12-21 04-30-12 AM")
/// is dropped too.
pub fn show_name(path: &str) -> String {
    let file = path.trim().rsplit(['/', '\\']).next().unwrap_or("");
    let stem = match file.rsplit_once('.') {
        Some((stem, ext)) if ext.to_ascii_lowercase().starts_with("esf") => stem,
        _ => file,
    };
    strip_timestamp(stem)
}

/// Drop trailing date / time words: "2026-12-21", "04-30-12", "4.30.12", "04:30",
/// "20261221", "AM" / "PM" after a time, and "(1)"-style copies. A plain number
/// like the 2 in "Hamlet 2" stays.
fn strip_timestamp(stem: &str) -> String {
    let words: Vec<&str> = stem.split([' ', '_']).filter(|w| !w.is_empty()).collect();
    let is_stamp = |w: &str| {
        let w = w.trim_matches(|c| c == '(' || c == ')' || c == '[' || c == ']');
        let digits = w.chars().filter(char::is_ascii_digit).count();
        let seps = w
            .chars()
            .filter(|c| matches!(c, '-' | '.' | ':' | '/'))
            .count();
        let only = w
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ':' | '/'));
        only && digits >= 2 && (seps >= 1 || digits >= 6)
    };
    let mut end = words.len();
    let mut cut = false;
    while end > 1 {
        let w = words[end - 1];
        let ampm = matches!(w.to_ascii_lowercase().as_str(), "am" | "pm");
        // "0430" or "AM" only count right after a date or time.
        let clock = w.len() >= 3 && w.chars().all(|c| c.is_ascii_digit());
        if is_stamp(w) || ((ampm || clock) && end > 2 && is_stamp(words[end - 2])) {
            end -= 1;
            cut = true;
        } else {
            break;
        }
    }
    if !cut {
        return stem.trim().to_string();
    }
    words[..end]
        .join(" ")
        .trim_end_matches(['-', ' '])
        .to_string()
}

pub fn parse_cue_text(text: &str) -> Option<CueInfo> {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let first = words.remove(0);
    let (list, cue) = match first.split_once('/') {
        Some((l, c)) => (l.to_string(), c.to_string()),
        None => (String::new(), first.to_string()),
    };
    // Trailing time and percentage ("3.0", "0:05", "100%") aren't part of the label.
    // At most two of them, so a label like "Scene 2" keeps its number.
    for _ in 0..2 {
        if words
            .last()
            .is_some_and(|w| w.chars().all(|c| c.is_ascii_digit() || ".:%".contains(c)))
        {
            words.pop();
        }
    }
    Some(CueInfo {
        list,
        cue,
        label: words.join(" "),
    })
}

/// Kinds of palettes / presets the bridge can list and fire.
pub const PALETTE_KINDS: &[&str] = &["cp", "fp", "bp", "ip", "preset"];

/// Split a wheel label like "Hue  [120]" into ("Hue", "120").
pub fn wheel_label(label: &str) -> (String, String) {
    match label.split_once('[') {
        Some((name, rest)) => (
            name.trim().to_string(),
            rest.trim_end().trim_end_matches(']').trim().to_string(),
        ),
        None => (label.trim().to_string(), String::new()),
    }
}

/// Does the Eos wheel called `wheel_name` control the mapping parameter `path`?
#[cfg(test)]
pub fn wheel_matches(path: &str, wheel_name: &str) -> bool {
    wheel_rank(path, wheel_name).is_some()
}

/// How well an Eos wheel fits a mapping parameter: `Some(0)` is the parameter
/// itself, `Some(1)` a stand-in used when the selection doesn't have it (hue on
/// a mover with a colour wheel turns the colour wheel). Eos abbreviates names on
/// the encoders ("Saturatn", "Color Whl"), so a few spellings are accepted.
pub fn wheel_rank(path: &str, wheel_name: &str) -> Option<u8> {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase()
    };
    let w = norm(wheel_name).replace("colour", "color");
    if w.is_empty() {
        return None;
    }
    let aliases: &[&str] = match path {
        "color/hue" => &["hue"],
        "color/sat" => &["saturation", "saturatn", "sat"],
        "ctc" => &["ctc", "cct", "colortemp", "colortemperature", "ct"],
        "intens" => &["intens", "intensity", "int"],
        "frost" => &["frost", "frost1", "diffusion", "diff"],
        _ => &[],
    };
    let starts = |p: &[&str]| p.iter().any(|k| w.starts_with(k));
    let has = |p: &[&str]| p.iter().any(|k| w.contains(k));
    let colour_wheel =
        starts(&["color", "clr", "col"]) && has(&["wheel", "whl", "sel", "scrol", "scrl"]);
    let gobo_spin = w.starts_with("gobo") && has(&["ind", "rot", "spd", "spin"]);
    match path {
        "color_wheel" => return colour_wheel.then_some(0),
        "gobo" => {
            return (w.starts_with("gobo") && !gobo_spin && has(&["wheel", "whl", "sel", "gobo1"]))
                .then_some(0)
        }
        "gobo_rotate" => return gobo_spin.then_some(0),
        _ => {}
    }
    if aliases.contains(&w.as_str()) {
        return Some(0);
    }
    if aliases.is_empty() && w == norm(path.rsplit('/').next().unwrap_or(path)) {
        return Some(0);
    }
    if path == "color/hue" && colour_wheel {
        // Colour wheel / colour select / scroller on fixtures without hue.
        return Some(1);
    }
    None
}

/// Count channels in Eos's selection text: "1-5, 8 [...] label" -> 6.
pub fn count_channels(text: &str) -> u32 {
    let list = text.split('[').next().unwrap_or("").trim();
    if list.is_empty() {
        return 0;
    }
    let mut total = 0u32;
    for tok in list.split(',') {
        let tok = tok.trim().to_ascii_lowercase();
        let tok = tok.replace(" thru ", "-");
        // Only the leading channel spec counts; stop at the label.
        let spec: String = tok
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '-' || *c == '.' || *c == ' ')
            .collect();
        let spec = spec.split_whitespace().next().unwrap_or("");
        let n = match spec.split_once('-') {
            Some((a, b)) => match (
                a.split('.').next().unwrap_or("").parse::<u32>(),
                b.split('.').next().unwrap_or("").parse::<u32>(),
            ) {
                (Ok(a), Ok(b)) if b >= a => b - a + 1,
                _ => 1,
            },
            None => 1,
        };
        total += n;
    }
    total.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_and_fader_names() {
        assert!(matches!(
            parse(&m("/eos/out/get/cp/count", vec![OscType::Int(12)]), 1),
            Some(EosEvent::PaletteCount { kind, count: 12 }) if kind == "cp"
        ));
        let msg = m(
            "/eos/out/get/cp/7/list/0/6",
            vec![
                OscType::Int(6),
                OscType::String("uid".into()),
                OscType::String("Deep Red".into()),
            ],
        );
        match parse(&msg, 1) {
            Some(EosEvent::Palette {
                kind,
                index: 6,
                number,
                label,
            }) => {
                assert_eq!(
                    (kind.as_str(), number.as_str(), label.as_str()),
                    ("cp", "7", "Deep Red")
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(parse(
            &m("/eos/out/get/cp/7/channels/list/0/4", vec![OscType::Int(6)]),
            1
        )
        .is_none());
        assert!(matches!(
            parse(&m("/eos/fader/2/3/name", vec![OscType::String("Sub 5".into())]), 1),
            Some(EosEvent::FaderName { bank: 2, index: 3, name }) if name == "Sub 5"
        ));
    }

    #[test]
    fn cue_text() {
        assert_eq!(
            parse_cue_text("1/5 Opening Look 3.0 100%"),
            Some(CueInfo {
                list: "1".into(),
                cue: "5".into(),
                label: "Opening Look".into()
            })
        );
        assert_eq!(parse_cue_text("2/10.5 0:05 45%").unwrap().label, "");
        assert_eq!(parse_cue_text(""), None);
        assert_eq!(
            parse_cue_text("1/5 Scene 2 3.0 100%").unwrap().label,
            "Scene 2"
        );
        assert!(matches!(
            parse(
                &m(
                    "/eos/out/pending/cue/text",
                    vec![OscType::String("1/6 Next 5".into())]
                ),
                1
            ),
            Some(EosEvent::CueText { pending: true, .. })
        ));
    }

    #[test]
    fn active_wheel_labels() {
        let msg = OscMessage {
            addr: "/eos/out/active/wheel/5".into(),
            args: vec![
                OscType::String("Hue  [120]".into()),
                OscType::Int(3),
                OscType::Float(120.0),
            ],
        };
        match parse(&msg, 1) {
            Some(EosEvent::Wheel {
                index: 5,
                label,
                value: Some(v),
            }) => {
                assert_eq!(wheel_label(&label), ("Hue".to_string(), "120".to_string()));
                assert_eq!(v, 120.0);
            }
            other => panic!("{other:?}"),
        }
        assert!(wheel_matches("color/sat", "Saturatn"));
        assert!(wheel_matches("ctc", "CTC"));
        assert!(wheel_matches("pan", "Pan"));
        assert!(!wheel_matches("color/hue", "Pan"));
        assert!(!wheel_matches("pan", ""));
        assert_eq!(wheel_rank("color/hue", "Hue"), Some(0));
        assert_eq!(wheel_rank("color/hue", "Color Select"), Some(1));
        assert_eq!(wheel_rank("color/hue", "Colour Whl 1"), Some(1));
        assert_eq!(wheel_rank("color/hue", "Color Mix"), None);
        assert_eq!(wheel_rank("color/sat", "Color Select"), None);
        assert_eq!(wheel_rank("color_wheel", "Color Select"), Some(0));
        assert_eq!(wheel_rank("gobo", "Gobo Select"), Some(0));
        assert_eq!(wheel_rank("gobo", "Gobo Ind/Spd"), None);
        assert_eq!(wheel_rank("gobo_rotate", "Gobo Ind/Spd"), Some(0));
        assert_eq!(wheel_rank("intens", "Intens"), Some(0));
        assert_eq!(wheel_rank("iris", "Iris"), Some(0));
    }

    fn m(addr: &str, args: Vec<OscType>) -> OscMessage {
        OscMessage {
            addr: addr.into(),
            args,
        }
    }

    #[test]
    fn fader_levels_both_scales() {
        match parse(&m("/eos/fader/1/3", vec![OscType::Float(0.5)]), 1) {
            Some(EosEvent::FaderLevel {
                bank: 1,
                index: 3,
                level,
            }) => assert_eq!(level, 0.5),
            other => panic!("{other:?}"),
        }
        match parse(&m("/eos/out/fader/1/10", vec![OscType::Float(75.0)]), 1) {
            Some(EosEvent::FaderLevel {
                bank: 1,
                index: 10,
                level,
            }) => assert_eq!(level, 0.75),
            other => panic!("{other:?}"),
        }
        // A fader's name is not a level.
        assert!(!matches!(
            parse(
                &m("/eos/fader/1/3/name", vec![OscType::String("x".into())]),
                1
            ),
            Some(EosEvent::FaderLevel { .. })
        ));
    }

    #[test]
    fn params_and_selection() {
        match parse(
            &m(
                "/eos/out/user/1/selected/param/color/hue",
                vec![OscType::Float(50.0)],
            ),
            1,
        ) {
            Some(EosEvent::Param { path, value }) => {
                assert_eq!(path, "color/hue");
                assert_eq!(value, 0.5);
            }
            other => panic!("{other:?}"),
        }
        match parse(
            &m("/eos/out/param/pan/percent", vec![OscType::Float(25.0)]),
            1,
        ) {
            Some(EosEvent::Param { path, .. }) => assert_eq!(path, "pan"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            parse(
                &m("/eos/out/user/1/selected/count", vec![OscType::Int(3)]),
                1
            ),
            Some(EosEvent::SelectedCount(3))
        ));
    }

    #[tokio::test]
    async fn udp_round_trip() {
        // Pretend to be Eos on a free port.
        let console = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let cfg = EosConfig {
            host: "127.0.0.1".into(),
            send_port: console.local_addr().unwrap().port(),
            listen_port: 0,
            ..EosConfig::default()
        };
        let (client, mut rx) = EosClient::connect(&cfg).await.unwrap();

        // Bridge -> Eos
        client.send_msg(cmd::set_fader(1, 4, 0.5)).await;
        let mut buf = [0u8; 1024];
        let (n, from) = console.recv_from(&mut buf).await.unwrap();
        match decoder::decode_udp(&buf[..n]).unwrap().1 {
            OscPacket::Message(m) => {
                assert_eq!(m.addr, "/eos/fader/1/4");
                assert_eq!(m.args, vec![OscType::Float(0.5)]);
            }
            _ => panic!(),
        }

        // Eos -> bridge (reply to wherever the bridge is listening)
        let pkt = encoder::encode(&OscPacket::Message(m(
            "/eos/out/user/1/selected/count",
            vec![OscType::Int(5)],
        )))
        .unwrap();
        console.send_to(&pkt, from).await.unwrap();
        let ev = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(ev, EosEvent::SelectedCount(5)), "{ev:?}");
    }

    #[test]
    fn active_channel_text() {
        assert_eq!(count_channels(""), 0);
        assert_eq!(count_channels("   "), 0);
        assert_eq!(
            count_channels("41 [0] F-LED Test_Use_Only _4_3_L_Direct @ 773"),
            1
        );
        assert_eq!(count_channels("1-5, 8 [100] Mixed"), 6);
        assert_eq!(count_channels("2, 6-7"), 3);
        assert_eq!(count_channels("101.1 [50] Desc"), 1);
        assert!(matches!(
            parse(&m("/eos/out/active/chan", vec![OscType::String("".into())]), 1),
            Some(EosEvent::ActiveChan(t)) if t.is_empty()
        ));
        assert!(matches!(
            parse(
                &m(
                    "/eos/out/get/chans",
                    vec![OscType::String("1-4 [0] Spot".into())]
                ),
                1
            ),
            Some(EosEvent::SelectedCount(4))
        ));
    }

    #[test]
    fn framing_round_trips() {
        let pkt = vec![1, 2, SLIP_END, 3, SLIP_ESC, 4];
        for slip in [false, true] {
            let mut stream = frame(&pkt, slip);
            stream.extend(frame(&[9, 9, 9, 9], slip));
            // Feed it in two pieces to check partial frames are kept.
            let mut buf = stream[..5].to_vec();
            let mut got = unframe(&mut buf, slip);
            buf.extend_from_slice(&stream[5..]);
            got.extend(unframe(&mut buf, slip));
            assert_eq!(got, vec![pkt.clone(), vec![9, 9, 9, 9]], "slip={slip}");
            assert!(buf.is_empty());
        }
    }

    #[tokio::test]
    async fn tcp_round_trip() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cfg = EosConfig {
            host: "127.0.0.1".into(),
            transport: Transport::Tcp,
            tcp_port: listener.local_addr().unwrap().port(),
            ..EosConfig::default()
        };
        let (client, mut rx) = EosClient::connect(&cfg).await.unwrap();
        let (mut console, _) = listener.accept().await.unwrap();
        let ev = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(ev, EosEvent::Connected));

        client.send_msg(cmd::key("go_0")).await;
        let mut len = [0u8; 4];
        console.read_exact(&mut len).await.unwrap();
        let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
        console.read_exact(&mut body).await.unwrap();
        match decoder::decode_udp(&body).unwrap().1 {
            OscPacket::Message(m) => assert_eq!(m.addr, "/eos/key/go_0"),
            _ => panic!(),
        }

        let reply = encoder::encode(&OscPacket::Message(m(
            "/eos/fader/1/2",
            vec![OscType::Float(0.25)],
        )))
        .unwrap();
        console.write_all(&frame(&reply, false)).await.unwrap();
        let ev = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(
                ev,
                EosEvent::FaderLevel {
                    bank: 1,
                    index: 2,
                    ..
                }
            ),
            "{ev:?}"
        );
    }

    #[test]
    fn user_list() {
        let ev = parse(
            &m(
                "/eos/out/get/userlist",
                vec![
                    OscType::Int(3),
                    OscType::Int(2),
                    OscType::String("Ion Xe".into()),
                    OscType::String("FOH".into()),
                    OscType::Int(1),
                    OscType::String("ETCnomad".into()),
                    OscType::String("PC-Name".into()),
                ],
            ),
            1,
        );
        let Some(EosEvent::Users(u, _)) = ev else {
            panic!("{ev:?}")
        };
        assert_eq!(u.len(), 2);
        assert_eq!(
            (u[0].id, u[0].kind.as_str(), u[0].name.as_str()),
            (1, "ETCnomad", "PC-Name")
        );
        assert_eq!(u[1].id, 2);
    }

    #[test]
    fn show_name_from_path() {
        let ev = |addr, path: &str| parse(&m(addr, vec![OscType::String(path.into())]), 1);
        let name = |e: Option<EosEvent>| match e {
            Some(EosEvent::ShowName(n)) => n,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            name(ev(
                "/eos/out/get/show/path",
                r"C:\Users\user\Documents\ETC\Eos\ShowArchive\Winter Gala.esf3d"
            )),
            "Winter Gala"
        );
        assert_eq!(
            name(ev("/eos/out/event/show/loaded", "/shows/panto.v2.esf3d")),
            "panto.v2"
        );
        assert_eq!(name(ev("/eos/out/event/show/cleared", "")), "");
        for (file, want) in [
            ("Winter Gala 2026-12-21 04-30-12 AM.esf3d", "Winter Gala"),
            ("Winter Gala_2026-12-21_0430.esf3d", "Winter Gala"),
            ("Panto 12.21.2026 4.30.12 PM.esf3d", "Panto"),
            ("Panto 20261221 043012.esf3d", "Panto"),
            ("Hamlet 2.esf3d", "Hamlet 2"),
            ("2026-12-21.esf3d", "2026-12-21"),
        ] {
            assert_eq!(show_name(file), want, "{file}");
        }
    }

    #[test]
    fn console_lock_event() {
        let ev = |args| parse(&m("/eos/out/event/locked", args), 1);
        assert!(matches!(
            ev(vec![OscType::Int(1)]),
            Some(EosEvent::Locked(true))
        ));
        assert!(matches!(
            ev(vec![OscType::Float(0.0)]),
            Some(EosEvent::Locked(false))
        ));
        assert!(matches!(ev(vec![]), Some(EosEvent::Locked(true))));
    }
}
