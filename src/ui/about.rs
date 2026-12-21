//! About dialog.

use egui::{RichText, Stroke};

use super::theme::*;
use super::App;

pub fn show(app: &mut App, ctx: &egui::Context) {
    let frame = egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::same(28));
    let resp = egui::Modal::new(egui::Id::unique("about"))
        .frame(frame)
        .backdrop_color(egui::Color32::from_black_alpha(170))
        .show(ctx, |ui| {
            ui.set_width(440.0);
            ui.vertical_centered(|ui| {
                ui.add(egui::Image::new(&app.logo).fit_to_exact_size(egui::vec2(112.0, 112.0)));
                ui.add_space(8.0);
                ui.label(RichText::new("Eos Bridge").size(28.0).strong().color(TEXT));
                ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).color(ACCENT).monospace());
                ui.add_space(6.0);
                ui.label(RichText::new("Connect MIDI control surfaces to ETC Eos over OSC.").color(DIM));
                ui.add_space(14.0);
            });

            egui::Frame::new()
                .fill(CARD)
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Grid::new("about_grid").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                        ui.label(RichText::new("Made by").color(FAINT));
                        ui.hyperlink_to("LogicFlame Development", "https://logicflame.dev");
                        ui.end_row();
                        ui.label(RichText::new("Source").color(FAINT));
                        ui.hyperlink_to(format!("github.com/{}", crate::update::repo()), env!("CARGO_PKG_REPOSITORY"));
                        ui.end_row();
                        ui.label(RichText::new("Licence").color(FAINT));
                        ui.label(RichText::new("MIT").color(TEXT));
                        ui.end_row();
                        ui.label(RichText::new("Surfaces").color(FAINT));
                        ui.label(RichText::new("X-Touch Compact, Akai Fire, Launchpad MK2 / X / Mini MK3 / Pro MK3").color(TEXT));
                        ui.end_row();
                        ui.label(RichText::new("Built with").color(FAINT));
                        ui.label(RichText::new("Rust, egui, midir, rosc, tokio, ureq").color(TEXT));
                        ui.end_row();
                        ui.label(RichText::new("Settings").color(FAINT));
                        let dir = crate::settings::config_dir().display().to_string();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&dir).monospace().size(11.5).color(DIM));
                            if ui.small_button("Copy").clicked() {
                                ui.ctx().copy_text(dir.clone());
                            }
                        });
                        ui.end_row();
                    });
                });
            ui.add_space(10.0);
            ui.label(
                RichText::new("ETC and Eos are trademarks of Electronic Theatre Controls, Inc. This project is not affiliated with ETC, Behringer or Novation.")
                    .size(11.0)
                    .color(FAINT),
            );
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                if super::widgets::big_button(ui, "Close", ACCENT).clicked() {
                    app.show_about = false;
                }
            });
        });
    if resp.should_close() {
        app.show_about = false;
    }
}
