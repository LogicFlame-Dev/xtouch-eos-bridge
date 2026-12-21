//! App settings (one per machine) and where mapping files live.
//!
//! Settings are saved automatically by the UI. Mappings are separate
//! `.eosmap` files, so you can keep one per show or per surface.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::devices::{self, DeviceInfo};
use crate::mapping::{EosConfig, Mapping, MappingFile};

pub const MAPPING_EXT: &str = "eosmap";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub eos: EosConfig,
    /// Device id from the registry.
    pub device: Option<String>,
    pub midi_in: Option<String>,
    pub midi_out: Option<String>,
    /// Active mapping file. `None` = the device's built-in default.
    pub mapping: Option<PathBuf>,
    /// Start the bridge as soon as the app opens.
    pub autostart: bool,
    /// Closing the window quits, instead of leaving the bridge running in the tray.
    pub quit_on_close: bool,
    /// Names for Eos users, by user number ("1" = "Scott M | LogicProductions").
    /// Eos doesn't send user labels over OSC, so they're typed in here.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub user_names: std::collections::BTreeMap<String, String>,
    /// A second surface (Akai Fire, Launchpad) used as a programming keypad
    /// beside the main one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prog: Option<ProgSurface>,
    /// Don't look for new builds on GitHub.
    pub no_update_check: bool,
    /// Only tell about full releases, not test builds (pre-releases).
    pub stable_only: bool,
    /// A version the user chose to skip ("2.34.0").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_update: Option<String>,
}

/// The programming surface: always shows the keypad, leaves faders to the
/// main surface, and locks with it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProgSurface {
    pub device: String,
    pub midi_in: Option<String>,
    pub midi_out: Option<String>,
    /// Mapping file for it. `None` = the device's built-in default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mapping: Option<PathBuf>,
}

impl ProgSurface {
    pub fn device(&self) -> Option<DeviceInfo> {
        devices::find(&self.device)
    }

    /// Its mapping, loaded and checked.
    pub fn load_mapping(&self) -> Result<Mapping> {
        let device = self
            .device()
            .ok_or_else(|| anyhow::anyhow!("unknown device {}", self.device))?;
        let src = match &self.mapping {
            Some(p) if p.exists() => MappingSource::File(p.clone()),
            _ => MappingSource::BuiltIn(device.id),
        };
        Ok(load_mapping(&src, &device)?.for_programming())
    }
}

/// Surfaces that can be a programming keypad (they have a pad grid).
pub fn prog_capable(d: &DeviceInfo) -> bool {
    d.grid.is_some()
}

impl Settings {
    /// The name typed in for an Eos user, if any.
    pub fn user_name(&self, id: u32) -> Option<&str> {
        self.user_names
            .get(&id.to_string())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    }
}

pub fn config_dir() -> PathBuf {
    directories::ProjectDirs::from("dev", "LogicFlame", "Eos Bridge")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn mappings_dir() -> PathBuf {
    config_dir().join("mappings")
}

fn settings_path() -> PathBuf {
    config_dir().join("settings.toml")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(settings_path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = settings_path();
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(&path, toml::to_string_pretty(self)?)
            .with_context(|| format!("saving {}", path.display()))
    }
}

/// Where a mapping comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum MappingSource {
    BuiltIn(&'static str),
    File(PathBuf),
}

impl MappingSource {
    pub fn label(&self) -> String {
        match self {
            MappingSource::BuiltIn(_) => "Built-in default".into(),
            MappingSource::File(p) => p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }
}

pub fn read_mapping_text(src: &MappingSource, device: &DeviceInfo) -> Result<String> {
    match src {
        MappingSource::BuiltIn(_) => Ok(device.default_mapping.to_string()),
        MappingSource::File(p) => {
            std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))
        }
    }
}

/// Parse and validate a mapping for a device.
pub fn load_mapping(src: &MappingSource, device: &DeviceInfo) -> Result<Mapping> {
    let text = read_mapping_text(src, device)?;
    let mut file =
        Mapping::parse(&text).with_context(|| format!("in mapping {:?}", src.label()))?;
    // A built-in mapping is shared by several models of the same family.
    if matches!(src, MappingSource::BuiltIn(_)) {
        file.device = device.id.to_string();
    }
    let dev = (device.build)();
    Mapping::resolve(file, dev.as_ref()).with_context(|| format!("in mapping {:?}", src.label()))
}

/// All mapping files for a device in the user's mappings folder.
pub fn list_mappings(device_id: &str) -> Vec<(PathBuf, MappingFile)> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(mappings_dir()) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some(MAPPING_EXT) {
            continue;
        }
        if let Ok(f) = std::fs::read_to_string(&p)
            .map_err(anyhow::Error::from)
            .and_then(|t| Mapping::parse(&t))
        {
            if family(&f.device) == family(device_id) {
                out.push((p, f));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Launchpads share mappings across models.
fn family(id: &str) -> &str {
    if id.starts_with("launchpad") {
        "launchpad"
    } else {
        id
    }
}

pub fn save_mapping(path: &Path, file: &MappingFile) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let body = toml::to_string_pretty(file)?;
    let text = format!("# Eos Bridge mapping. Edit here or in the app's Mapping screen.\n\n{body}");
    std::fs::write(path, text).with_context(|| format!("saving {}", path.display()))
}

pub fn resolve_source(settings: &Settings, device: &DeviceInfo) -> MappingSource {
    match &settings.mapping {
        Some(p) if p.exists() => MappingSource::File(p.clone()),
        _ => MappingSource::BuiltIn(device.id),
    }
}

pub fn device_from(settings: &Settings) -> Option<DeviceInfo> {
    settings.device.as_deref().and_then(devices::find)
}

/// This computer's IP address on the network that reaches `host`
/// (what Eos needs as its OSC TX IP). No packets are sent.
pub fn local_ip_toward(host: &str) -> Option<std::net::IpAddr> {
    use std::net::{ToSocketAddrs, UdpSocket};
    let probe = |target: &str| -> Option<std::net::IpAddr> {
        let addr = (target, 9).to_socket_addrs().ok()?.find(|a| a.is_ipv4())?;
        let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
        sock.connect(addr).ok()?;
        Some(sock.local_addr().ok()?.ip())
    };
    match probe(host) {
        Some(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        // Eos on this machine: still show the LAN address in case it's useful.
        _ => probe("192.168.255.255")
            .or_else(|| probe("10.255.255.255"))
            .filter(|ip| !ip.is_unspecified()),
    }
}
