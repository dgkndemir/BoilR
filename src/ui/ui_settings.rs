use boilr_core::update_check::{check_for_updates, UpdateStatus};
use copypasta::ClipboardProvider;
use eframe::egui;
use egui::ScrollArea;
use tokio::sync::watch;

use super::{
    ui_colors::{BACKGROUND_COLOR, EXTRA_BACKGROUND_COLOR},
    ui_import_games::FetchStatus,
    MyEguiApp,
};
pub const SECTION_SPACING: f32 = 25.0;
pub(crate) const VERSION: &str = match option_env!("BOILR_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

impl MyEguiApp {
    pub(crate) fn render_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Settings");

        let scroll_style = ui.style_mut();
        scroll_style.visuals.extreme_bg_color = BACKGROUND_COLOR;
        scroll_style.visuals.widgets.inactive.bg_fill = EXTRA_BACKGROUND_COLOR;
        scroll_style.visuals.widgets.active.bg_fill = EXTRA_BACKGROUND_COLOR;
        scroll_style.visuals.selection.bg_fill = EXTRA_BACKGROUND_COLOR;
        scroll_style.visuals.widgets.hovered.bg_fill = EXTRA_BACKGROUND_COLOR;

        ScrollArea::vertical()
            .stick_to_right(true)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.reset_style();

                self.render_steamgriddb_settings(ui);

                self.render_steam_settings(ui);

                for platform in &mut self.platforms {
                    platform.render_ui(ui);
                    ui.add_space(SECTION_SPACING);
                }
                ui.horizontal(|ui| {
                    ui.label(format!("Version: {VERSION}"));
                    self.render_update_check(ui);
                });
            });
    }

    fn render_update_check(&mut self, ui: &mut egui::Ui) {
        let mut trigger_check = false;
        match &*self.update_status.borrow() {
            FetchStatus::NeedsFetched => {
                if ui.button("Check for updates").clicked() {
                    trigger_check = true;
                }
            }
            FetchStatus::Fetching => {
                ui.spinner();
                ui.label("Checking for updates...");
                ui.ctx().request_repaint();
            }
            FetchStatus::Fetched(Ok(UpdateStatus::UpToDate { latest_tag })) => {
                ui.label(format!("Up to date ({latest_tag})"));
                if ui.button("Check again").clicked() {
                    trigger_check = true;
                }
            }
            FetchStatus::Fetched(Ok(UpdateStatus::UpdateAvailable { latest_tag, url })) => {
                ui.label(format!("Update available: {latest_tag}"));
                ui.hyperlink_to("Download", url);
            }
            FetchStatus::Fetched(Err(err)) => {
                ui.colored_label(egui::Color32::RED, format!("Update check failed: {err}"));
                if ui.button("Retry").clicked() {
                    trigger_check = true;
                }
            }
        }
        if trigger_check {
            self.start_update_check();
        }
    }

    fn start_update_check(&mut self) {
        let (tx, rx) = watch::channel(FetchStatus::Fetching);
        self.update_status = rx;
        self.rt.spawn(async move {
            let result = check_for_updates(VERSION).await;
            let _ = tx.send(FetchStatus::Fetched(result));
        });
    }

    fn render_steam_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Steam");
        ui.horizontal(|ui| {
            let mut empty_string = "".to_string();
            let steam_location = self
                .settings
                .steam
                .location
                .as_mut()
                .unwrap_or(&mut empty_string);
            ui.label("Steam Location: ");
            if ui.text_edit_singleline(steam_location).changed() {
                if steam_location.trim().is_empty() {
                    self.settings.steam.location = None;
                } else {
                    self.settings.steam.location = Some(steam_location.to_string());
                }
            }
        });
        ui.checkbox(
            &mut self.settings.steam.create_collections,
            "Create collections",
        )
        .on_hover_text("Tries to create a games collection for each platform");
        ui.checkbox(&mut self.settings.steam.optimize_for_big_picture, "Optimize for big picture").on_hover_text("Set icons to be larger horizontal images, this looks nice in steam big picture mode, but a bit off in desktop mode");
        ui.checkbox(
            &mut self.settings.steam.stop_steam,
            "Stop Steam before import",
        )
        .on_hover_text("Stops Steam if it is running when import starts");
        ui.checkbox(
            &mut self.settings.steam.start_steam,
            "Start Steam after import",
        )
        .on_hover_text("Starts Steam is it is not running after the import");
        if !self.steam_users.is_empty() {
            ui.label("Sync to Steam accounts:");
            let all_ids: Vec<String> = self.steam_users.iter().map(|u| u.user_id.clone()).collect();
            for user_id in &all_ids {
                let mut selected = self.settings.steam.selected_users.is_empty()
                    || self.settings.steam.selected_users.contains(user_id);
                if ui.checkbox(&mut selected, user_id).clicked() {
                    if self.settings.steam.selected_users.is_empty() {
                        self.settings.steam.selected_users = all_ids
                            .iter()
                            .filter(|id| *id != user_id)
                            .cloned()
                            .collect();
                    } else if selected {
                        if !self.settings.steam.selected_users.contains(user_id) {
                            self.settings.steam.selected_users.push(user_id.clone());
                        }
                    } else {
                        self.settings
                            .steam
                            .selected_users
                            .retain(|id| id != user_id);
                    }
                }
            }
        }
        ui.add_space(SECTION_SPACING);
    }

    fn render_steamgriddb_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("SteamGridDB");
        ui.checkbox(&mut self.settings.steamgrid_db.enabled, "Download images");
        if self.settings.steamgrid_db.enabled {
            ui.horizontal(|ui| {
                let mut auth_key = self
                    .settings
                    .steamgrid_db
                    .auth_key
                    .clone()
                    .unwrap_or_default();
                ui.label("Authentication key: ");
                if ui.text_edit_singleline(&mut auth_key).changed() {
                    if auth_key.is_empty() {
                        self.settings.steamgrid_db.auth_key = None;
                    } else {
                        self.settings.steamgrid_db.auth_key = Some(auth_key.to_string());
                    }
                }
                if auth_key.is_empty() && ui.button("Paste from clipboard").clicked() {
                    if let Ok(mut clipboard_ctx) = copypasta::ClipboardContext::new() {
                        if let Ok(content) = clipboard_ctx.get_contents() {
                            self.settings.steamgrid_db.auth_key = Some(content);
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(
                    "To download images you need an API Key from SteamGridDB, you can find yours",
                );
                ui.hyperlink_to(
                    "here",
                    "https://www.steamgriddb.com/profile/preferences/api",
                )
            });
            ui.checkbox(&mut self.settings.steamgrid_db.prefer_animated, "Prefer animated images").on_hover_text("Prefer downloading animated images over static images (this can slow Steam down but looks neat)");
            ui.checkbox(
                &mut self.settings.steamgrid_db.only_download_boilr_images,
                "Only download images for BoilR shortcuts",
            );
            ui.checkbox(
                &mut self.settings.steamgrid_db.allow_nsfw,
                "Allow NSFW images",
            );
        }
        ui.add_space(SECTION_SPACING);
    }
}
