//! Eos Bridge: connect MIDI control surfaces to ETC Eos over OSC.
//!
//! Runs as a desktop app by default. `--headless` runs with the saved
//! settings and no window (for a show PC that just needs to boot and go).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod desktop_entry;
mod devices;
mod discover;
mod engine;
mod eos;
mod mapping;
mod midi;
mod screen;
mod settings;
mod ui;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::Parser;

#[derive(Parser)]
#[command(version, about = "Connect MIDI control surfaces to ETC Eos over OSC")]
struct Cli {
    /// Run without a window, using the saved settings (Ctrl+C to stop).
    #[arg(long)]
    headless: bool,
    /// List MIDI ports and supported surfaces, then exit.
    #[arg(long)]
    list_ports: bool,
    /// Write a device's built-in mapping to a file to start customising it.
    #[arg(long, value_names = ["DEVICE", "FILE"], num_args = 2)]
    export_mapping: Option<Vec<String>>,
    /// Preview the app with animated sample data (no hardware or Eos needed).
    /// Optionally name the surface, e.g. `--demo launchpad-mk2`, or two for a
    /// programming surface too: `--demo xtouch-compact+akai-fire`.
    #[arg(long, value_name = "DEVICE", num_args = 0..=1, default_missing_value = "xtouch-compact")]
    demo: Option<String>,
    /// Log detail: error, warn, info, debug or trace.
    #[arg(long, default_value = "info")]
    log: String,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new(format!("eos_bridge={}", cli.log))
            }),
        )
        .with_target(false)
        .init();

    if cli.list_ports {
        println!("Surfaces:");
        for d in devices::registry() {
            println!("  {:<22} {}", d.id, d.name);
        }
        println!("MIDI inputs:");
        for p in midi::input_names() {
            println!("  {p}");
        }
        println!("MIDI outputs:");
        for p in midi::output_names() {
            println!("  {p}");
        }
        return Ok(());
    }

    if let Some(args) = cli.export_mapping {
        let d = devices::find(&args[0])
            .with_context(|| format!("unknown device {:?} (see --list-ports)", args[0]))?;
        std::fs::write(&args[1], d.default_mapping)
            .with_context(|| format!("writing {}", args[1]))?;
        println!("Wrote {}", args[1]);
        return Ok(());
    }

    if cli.headless {
        return headless();
    }

    #[cfg(target_os = "linux")]
    desktop_entry::ensure_installed();
    ui::run(cli.demo).map_err(|e| anyhow::anyhow!("{e}"))
}

fn headless() -> Result<()> {
    let s = settings::Settings::load();
    let Some(device) = settings::device_from(&s) else {
        bail!("no surface configured yet: open the app once to set it up");
    };
    let ins = midi::input_names();
    let outs = midi::output_names();
    let midi_in = s
        .midi_in
        .clone()
        .filter(|p| ins.contains(p))
        .or_else(|| midi::best_port(&ins, &device));
    let midi_out = s
        .midi_out
        .clone()
        .filter(|p| outs.contains(p))
        .or_else(|| midi::best_port(&outs, &device));
    let (Some(midi_in), Some(midi_out)) = (midi_in, midi_out) else {
        bail!(
            "{} not found. Is it plugged in? (see --list-ports)",
            device.name
        );
    };
    let mapping = settings::load_mapping(&settings::resolve_source(&s, &device), &device)?;
    let status = Arc::new(Mutex::new(engine::Status::default()));
    // The programming surface, if set up and plugged in.
    let prog = s.prog.as_ref().and_then(|p| {
        let info = p.device()?;
        let (pin, pout) = (p.midi_in.clone()?, p.midi_out.clone()?);
        if !ins.contains(&pin) || !outs.contains(&pout) || pin == midi_in {
            eprintln!(
                "Programming surface {} not found; running without it",
                info.name
            );
            return None;
        }
        match p.load_mapping() {
            Ok(mapping) => Some(engine::ProgConfig {
                device: info.id,
                midi_in: pin,
                midi_out: pout,
                mapping,
                status: Arc::new(Mutex::new(engine::Status::default())),
            }),
            Err(e) => {
                eprintln!("Programming surface mapping: {e:#}");
                None
            }
        }
    });
    let cfg = engine::BridgeConfig {
        device: device.id,
        midi_in,
        midi_out,
        eos: s.eos.clone(),
        mapping,
        prog,
    };
    let handle = engine::start(cfg, status.clone(), Arc::new(|| {}));
    loop {
        if handle.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(handle);
    let error = engine::lock(&status).error.clone();
    if let Some(e) = error {
        bail!(e);
    }
    Ok(())
}
