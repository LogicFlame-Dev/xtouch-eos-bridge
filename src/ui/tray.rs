//! Tray icon, so the bridge keeps running with the window closed.
//!
//! Windows and macOS: the icon lives on the UI thread (eframe's event loop
//! pumps its messages). Linux: it needs GTK, so it gets its own GTK thread.

use std::sync::mpsc::{channel, Receiver};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrayAction {
    Show,
    StartStop,
    Lock,
    Quit,
}

pub struct Tray {
    rx: Receiver<TrayAction>,
    /// Kept alive here on Windows/macOS (on Linux the GTK thread owns it).
    #[cfg(all(feature = "tray", not(target_os = "linux")))]
    _icon: tray_icon::TrayIcon,
}

impl Tray {
    pub fn poll(&self) -> Option<TrayAction> {
        self.rx.try_recv().ok()
    }
}

#[cfg(not(feature = "tray"))]
pub fn create(_ctx: egui::Context, _icon: &egui::IconData) -> Option<Tray> {
    None
}

#[cfg(feature = "tray")]
pub fn create(ctx: egui::Context, icon: &egui::IconData) -> Option<Tray> {
    use tray_icon::menu::{MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

    let (tx, rx) = channel();
    {
        let (tx, ctx) = (tx.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let action = match e.id.0.as_str() {
                "show" => TrayAction::Show,
                "startstop" => TrayAction::StartStop,
                "lock" => TrayAction::Lock,
                "quit" => TrayAction::Quit,
                _ => return,
            };
            let _ = tx.send(action);
            ctx.request_repaint();
        })));
    }
    {
        let (tx, ctx) = (tx.clone(), ctx.clone());
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            // Left click (or double click) opens the window; right click shows the menu.
            let show = matches!(
                e,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick { .. }
            );
            if show {
                let _ = tx.send(TrayAction::Show);
                ctx.request_repaint();
            }
        }));
    }

    let (rgba, w, h) = (icon.rgba.clone(), icon.width, icon.height);
    let build = move || -> Option<tray_icon::TrayIcon> {
        let menu = tray_icon::menu::Menu::new();
        let items = [
            MenuItem::with_id("show", "Show Eos Bridge", true, None),
            MenuItem::with_id("startstop", "Start / Stop bridge", true, None),
            MenuItem::with_id("lock", "Lock / Unlock surface", true, None),
        ];
        for i in &items {
            menu.append(i).ok()?;
        }
        menu.append(&PredefinedMenuItem::separator()).ok()?;
        menu.append(&MenuItem::with_id("quit", "Quit", true, None))
            .ok()?;
        let icon = tray_icon::Icon::from_rgba(rgba, w, h).ok()?;
        tray_icon::TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .with_tooltip("Eos Bridge")
            .with_icon(icon)
            .build()
            .map_err(|e| tracing::warn!("tray icon: {e}"))
            .ok()
    };

    #[cfg(target_os = "linux")]
    {
        let (ok_tx, ok_rx) = channel();
        std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                if gtk::init().is_err() {
                    let _ = ok_tx.send(false);
                    return;
                }
                let icon = build();
                let _ = ok_tx.send(icon.is_some());
                if icon.is_some() {
                    gtk::main();
                }
            })
            .ok()?;
        let ok = ok_rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap_or(false);
        ok.then_some(Tray { rx })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let icon = build()?;
        Some(Tray { rx, _icon: icon })
    }
}
