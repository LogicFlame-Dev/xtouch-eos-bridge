//! Linux desktop integration.
//!
//! On Wayland (GNOME, KDE Plasma and most others) the compositor ignores the icon a
//! window sets for itself. It looks up a `.desktop` file whose name matches the
//! window's app id (`eos-bridge`) and shows that file's icon in the title bar, dock
//! and task switcher. So on start-up we make sure a menu entry and icon exist for
//! the current user. Nothing is written when they are already up to date.

use std::path::{Path, PathBuf};

pub const APP_ID: &str = "eos-bridge";

const ICON_256: &[u8] = include_bytes!("../assets/icon-256.png");
const ICON_512: &[u8] = include_bytes!("../assets/icon-512.png");

/// Install or refresh the user's menu entry and icons. Errors are logged, not fatal.
pub fn ensure_installed() {
    let Some(base) = directories::BaseDirs::new() else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // Installed from the .deb: the system menu entry and icons are there.
    if exe.starts_with("/usr/") {
        return;
    }
    if let Err(e) = install(base.data_dir(), &exe) {
        tracing::warn!("could not install the desktop icon: {e}");
    }
}

fn install(data_dir: &Path, exe: &Path) -> std::io::Result<()> {
    let icons = data_dir.join("icons/hicolor");
    let mut changed = false;
    changed |= write_if_changed(
        &icons.join("256x256/apps").join(format!("{APP_ID}.png")),
        ICON_256,
    )?;
    changed |= write_if_changed(
        &icons.join("512x512/apps").join(format!("{APP_ID}.png")),
        ICON_512,
    )?;
    let entry = desktop_file(exe);
    changed |= write_if_changed(&desktop_path(data_dir), entry.as_bytes())?;
    if changed {
        // Some desktops cache icons; refresh them if the tools exist. Failure is harmless.
        let _ = std::process::Command::new("gtk-update-icon-cache")
            .arg("-q")
            .arg("-t")
            .arg(&icons)
            .status();
        let _ = std::process::Command::new("update-desktop-database")
            .arg(data_dir.join("applications"))
            .status();
    }
    Ok(())
}

fn desktop_path(data_dir: &Path) -> PathBuf {
    data_dir
        .join("applications")
        .join(format!("{APP_ID}.desktop"))
}

fn desktop_file(exe: &Path) -> String {
    // Desktop Entry spec: quote the path and escape characters that are special inside quotes.
    let mut quoted = String::from("\"");
    for c in exe.display().to_string().chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Eos Bridge\n\
         GenericName=Lighting Control Bridge\n\
         Comment=Connect MIDI control surfaces to ETC Eos\n\
         Exec={quoted}\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=AudioVideo;Utility;\n\
         StartupWMClass={APP_ID}\n"
    )
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> std::io::Result<bool> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_once_and_points_at_the_exe() {
        let dir = std::env::temp_dir().join(format!("eos-bridge-desktop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let exe = Path::new("/opt/my apps/eos-bridge");
        install(&dir, exe).unwrap();
        let entry = std::fs::read_to_string(desktop_path(&dir)).unwrap();
        assert!(entry.contains("Exec=\"/opt/my apps/eos-bridge\""));
        assert!(entry.contains("StartupWMClass=eos-bridge"));
        assert!(dir
            .join("icons/hicolor/256x256/apps/eos-bridge.png")
            .exists());
        // Second run changes nothing.
        let before = std::fs::metadata(desktop_path(&dir))
            .unwrap()
            .modified()
            .unwrap();
        install(&dir, exe).unwrap();
        assert_eq!(
            before,
            std::fs::metadata(desktop_path(&dir))
                .unwrap()
                .modified()
                .unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
