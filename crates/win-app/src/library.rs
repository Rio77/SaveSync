use super::*;
use egui::{pos2, vec2, Align2, FontId, Rect, Sense};
fn platform(id: &str) -> Option<&'static str> {
    let key = if savesync_core::eden::is_game(id) {
        "eden"
    } else {
        savesync_core::emulators::system(id)?
    };
    Some(match key {
        "azahar" => "Azahar",
        "cemu" => "Cemu",
        "citra" => "Citra",
        "dolphin" => "Dolphin",
        "duckstation" => "DuckStation",
        "eden" => "Eden",
        "melonds" => "melonDS",
        "mgba" => "mGBA",
        "pcsx2" => "PCSX2",
        "ppsspp" => "PPSSPP",
        "retroarch" => "RetroArch",
        "rpcs3" => "RPCS3",
        "ryujinx" => "Ryujinx",
        "vita3k" => "Vita3K",
        "yuzu" => "Yuzu",
        _ => return None,
    })
}
impl SaveSyncApp {
    pub(super) fn draw_activity(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            if ui
                .button(self.tr("Actividad reciente", "Recent activity"))
                .clicked()
            {
                if let Ok(p) = AppPaths::discover() {
                    self.activity = savesync_core::activity::recent(&p);
                    self.activity_limit = 20;
                }
            }
            if self.activity_limit > 0 {
                if self.activity.is_empty() {
                    ui.label(self.tr("Sin actividad", "No activity"));
                }
                if ui
                    .small_button(self.tr("Cerrar historial", "Close history"))
                    .clicked()
                {
                    self.tab = Tab::Games;
                }
                for row in self.activity.iter().take(self.activity_limit) {
                    let title = match row.result.as_str() {
                        "uploaded" => self.tr("Subida", "Uploaded"),
                        "downloaded" => self.tr("Descarga", "Downloaded"),
                        "restored" => self.tr("Restaurada", "Restored"),
                        "conflict" => self.tr("Conflicto", "Conflict"),
                        "paused" => self.tr("En pausa", "Paused"),
                        "unverified" => self.tr("Sin verificar", "Unverified"),
                        "cloud_error" => self.tr("Error de nube", "Cloud error"),
                        "invalid" => self.tr("Copia no válida", "Invalid save"),
                        _ => "Error",
                    };
                    ui.label(format!(
                        "{} · {} · {} · {} · {} · {:.1} s",
                        row.name,
                        title,
                        if row.automatic { "Auto" } else { "Manual" },
                        fmt_age(row.at, self.es()),
                        fmt_bytes(row.bytes),
                        row.duration_ms as f64 / 1000.0
                    ));
                }
                if self.activity.len() > self.activity_limit
                    && ui.small_button(self.tr("Ver más", "Show more")).clicked()
                {
                    self.activity_limit += 20;
                }
            }
        });
    }
    pub(super) fn navigation(&mut self, ctx: &egui::Context, connected: bool) {
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_gray(29))
                    .inner_margin(egui::Margin::symmetric(18., 10.)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        if connected {
                            Color32::LIGHT_GREEN
                        } else {
                            TEXT_MUTED
                        },
                        "●",
                    );
                    if ui.button("OneDrive").clicked() {
                        self.tab = Tab::Account;
                    }
                    let old = self.auto.clone();
                    let label = self.tr("Sincro automática", "Auto-sync");
                    if ui.checkbox(&mut self.auto.enabled, label).changed() {
                        self.save_preferences(old);
                    }
                    if self.refreshing || self.active_sync_id.is_some() {
                        ui.spinner();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                connected && !self.refreshing,
                                egui::Button::new(
                                    RichText::new(self.tr("Sincronizar todo", "Sync all"))
                                        .color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(0, 113, 232)),
                            )
                            .clicked()
                        {
                            self.open_batch_confirm(false);
                        }
                        if ui
                            .add_enabled(connected && !self.refreshing, egui::Button::new("⟳ ★"))
                            .on_hover_text(self.tr("Sincronizar favoritos", "Sync favorites"))
                            .clicked()
                        {
                            self.open_batch_confirm(true);
                        }
                        if ui
                            .add_enabled(
                                !self.refreshing,
                                egui::Button::new(self.tr("↻ Actualizar", "↻ Refresh")),
                            )
                            .clicked()
                        {
                            self.pending_auto = self.auto.enabled && self.auto.refresh;
                            self.trigger_refresh(false);
                        }
                        let msg = if !connected && !self.refreshing && self.status_line.is_empty() {
                            self.tr("Conectar desde Ajustes", "Connect in Settings")
                        } else {
                            &self.status_line
                        };
                        ui.add(egui::Label::new(RichText::new(msg).color(TEXT_MUTED)).truncate())
                            .on_hover_text(msg);
                    });
                });
            });
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(202.)
            .frame(egui::Frame::none().fill(SIDEBAR_BG).inner_margin(14.))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        if let Some(tex) = &self.app_icon_tex {
                            ui.image((tex.id(), Vec2::splat(104.)));
                        }
                    });
                    let mut systems = vec![("◉", FilterMode::Steam)];
                    let detected: std::collections::BTreeSet<_> = self
                        .games
                        .iter()
                        .filter(|g| !g.is_hidden)
                        .filter_map(|g| platform(&g.game_id))
                        .collect();
                    systems.extend(
                        detected
                            .into_iter()
                            .map(|name| ("◇", FilterMode::Emulator(name))),
                    );
                    systems.push(("◇", FilterMode::Other));
                    for (section, items) in [
                        (
                            self.tr("Biblioteca", "Library"),
                            &[
                                ("▦", FilterMode::All),
                                ("★", FilterMode::Favorites),
                                ("↕", FilterMode::Pending),
                                ("!", FilterMode::Review),
                                ("?", FilterMode::NoPath),
                            ][..],
                        ),
                        (self.tr("Plataformas", "Platforms"), systems.as_slice()),
                    ] {
                        heading(ui, section);
                        for &(icon, f) in items {
                            if nav(
                                ui,
                                icon,
                                self.title(f),
                                self.tab == Tab::Games && self.filter == f,
                            ) {
                                self.filter = f;
                                self.tab = Tab::Games;
                            }
                        }
                    }
                    heading(ui, self.tr("Gestión", "Manage"));
                    for (icon, title, t) in [
                        ("☁", "OneDrive", Tab::Cloud),
                        ("◷", self.tr("Actividad", "Activity"), Tab::Activity),
                        ("▤", self.tr("Carpetas", "Folders"), Tab::Folders),
                        ("⚙", self.tr("Ajustes", "Settings"), Tab::Account),
                    ] {
                        if nav(ui, icon, title, self.tab == t) {
                            self.tab = t;
                            if t == Tab::Cloud && connected {
                                self.trigger_refresh(true);
                            }
                            if t == Tab::Account && connected {
                                self.trigger_list_cloud_configs();
                            }
                            if t == Tab::Activity {
                                if let Ok(p) = AppPaths::discover() {
                                    self.activity = savesync_core::activity::recent(&p);
                                    self.activity_limit = 20;
                                }
                            }
                        }
                    }
                    ui.separator();
                    if nav(ui, "+", self.tr("Añadir juego", "Add game"), false) {
                        self.add_dialog = Some(AddCustomDialog {
                            name: String::new(),
                            cloud_id: String::new(),
                            save_path: String::new(),
                        });
                    }
                });
            });
        if self.tab != Tab::Games {
            return;
        }
        egui::TopBottomPanel::top("controls")
            .frame(
                egui::Frame::none()
                    .fill(BG_DARK)
                    .inner_margin(egui::Margin::symmetric(22., 14.)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let hint = self.tr("Buscar en la biblioteca…", "Search library…");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text(hint)
                            .desired_width(275.)
                            .margin(9.),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add({
                                let button =
                                    egui::Button::new(self.tr("◧  Detalles", "◧  Details"));
                                if self.details {
                                    button
                                        .fill(ui.visuals().widgets.hovered.weak_bg_fill)
                                        .stroke(Stroke::NONE)
                                } else {
                                    button
                                }
                            })
                            .clicked()
                        {
                            self.details = !self.details;
                        }
                        ui.menu_button(self.tr("Ordenar ↕", "Sort ↕"), |ui| {
                            for (m, label) in [
                                (SortMode::Smart, self.tr("Inteligente", "Smart")),
                                (SortMode::Recent, self.tr("Recientes", "Recent")),
                                (SortMode::Alpha, "A – Z"),
                            ] {
                                if ui.selectable_value(&mut self.sort, m, label).clicked() {
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                });
            });
        if self.details {
            let indices = self.visible_indices();
            if !indices
                .iter()
                .any(|i| Some(&self.games[*i].game_id) == self.selected.as_ref())
            {
                self.selected = indices.first().map(|i| self.games[*i].game_id.clone());
            }
            egui::SidePanel::right("info")
                .default_width(280.)
                .width_range(245.0..=340.)
                .frame(egui::Frame::none().fill(SIDEBAR_BG).inner_margin(16.))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if let Some(rec) = self
                            .games
                            .iter()
                            .find(|g| !g.is_hidden && Some(&g.game_id) == self.selected.as_ref())
                            .cloned()
                        {
                            ui.heading(&rec.name);
                            if rec.game_id.starts_with("emu_") {
                                if let Some(list) = &rec.alt_name {
                                    ui.weak(self.tr("Contenido de la tarjeta", "Card contents"));
                                    for title in list.lines() {
                                        ui.label(title);
                                    }
                                    ui.separator();
                                }
                            }

                            if savesync_core::eden::is_game(&rec.game_id) {
                                ui.weak(format!("Eden · {}", &rec.game_id[5..]));
                                if rec.save_path.is_none() {
                                    ui.label(self.tr(
                                        "Elegí la carpeta del juego en tu perfil de Eden.",
                                        "Choose the game folder in your Eden profile.",
                                    ));
                                }
                            }
                            if let Some(tex) = self.cover_texture(ui.ctx(), &rec.game_id) {
                                ui.vertical_centered(|ui| {
                                    ui.add(egui::Image::new((tex, vec2(108., 162.))).rounding(9.));
                                });
                            }
                            let (txt, col) = self.state(&rec);
                            ui.colored_label(col, txt);
                            if let Some(l) = &rec.local {
                                ui.label(format!(
                                    "PC   {} · {}",
                                    fmt_bytes(l.total_bytes),
                                    fmt_age(l.latest_mtime_ms, self.es())
                                ));
                            }
                            if let Some(r) = &rec.remote {
                                ui.label(format!(
                                    "{}   {} · {}",
                                    r.device_name,
                                    fmt_bytes(r.total_bytes),
                                    fmt_age(r.uploaded_at_ms, self.es())
                                ));
                            }
                            if let Some(sp) = &rec.save_path {
                                ui.add(egui::Label::new(RichText::new(sp).small().weak()).wrap());
                            }
                            ui.separator();
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                            self.menu(ui, &rec);
                        } else {
                            ui.label(self.tr("Seleccioná un juego", "Select a game"));
                        }
                    });
                });
        }
    }
    fn title(&self, f: FilterMode) -> &'static str {
        match f {
            FilterMode::All => self.tr("Todos", "All"),
            FilterMode::Favorites => self.tr("Favoritos", "Favorites"),
            FilterMode::Review => self.tr("Revisar", "Review"),
            FilterMode::Pending => self.tr("Pendientes", "Pending"),
            FilterMode::NoPath => self.tr("Sin ruta", "No folder"),
            FilterMode::Steam => "Steam",
            FilterMode::Emulator(name) => name,
            FilterMode::Other => self.tr("Otros juegos", "Other games"),
        }
    }
    fn state(&self, rec: &GameRecord) -> (&'static str, Color32) {
        if self.active_sync_id.as_ref() == Some(&rec.game_id) {
            return (self.tr("Sincronizando…", "Syncing…"), ACCENT);
        }
        if self.is_queued(&rec.game_id) {
            return (self.tr("En cola", "Queued"), ACCENT);
        }
        if self.running_games.contains_key(&rec.game_id) {
            return (self.tr("▶ En ejecución", "▶ Running"), Color32::LIGHT_GREEN);
        }
        match rec.planned_direction {
            SyncDirection::UpToDate => (
                self.tr("✓ Al día", "✓ Up to date"),
                Color32::from_rgb(74, 222, 128),
            ),
            SyncDirection::Upload => (self.tr("↑ Subir", "↑ Upload"), ACCENT),
            SyncDirection::Download => (
                self.tr("↓ Descargar", "↓ Download"),
                Color32::from_rgb(192, 155, 255),
            ),
            SyncDirection::Conflict => (
                self.tr("! Ambas cambiaron", "! Both changed"),
                Color32::from_rgb(251, 146, 60),
            ),
            SyncDirection::Unverified => (
                self.tr("? Sin verificar", "? Unverified"),
                Color32::from_rgb(250, 204, 21),
            ),
            SyncDirection::NoSaveFound => (
                if rec.save_path.is_some() {
                    self.tr("Sin partida", "No save")
                } else {
                    self.tr("Sin ruta", "No folder")
                },
                TEXT_MUTED,
            ),
        }
    }
    fn menu(&mut self, ui: &mut egui::Ui, rec: &GameRecord) {
        if rec.game_id.starts_with("emu_") && rec.save_path.is_none() {
            for path in &rec.candidate_paths {
                if ui.button(path).clicked() {
                    self.trigger_set_path(rec.game_id.clone(), PathBuf::from(path));
                    ui.close_menu();
                }
            }
        }
        if savesync_core::eden::is_game(&rec.game_id) && rec.save_path.is_none() {
            for path in &rec.candidate_paths {
                let dir = PathBuf::from(path);
                let account = dir
                    .parent()
                    .and_then(|p| p.file_name())
                    .unwrap_or_default()
                    .to_string_lossy();
                if ui
                    .button(format!(
                        "{} …{}",
                        self.tr("Perfil", "Profile"),
                        account.get(24..).unwrap_or(&account)
                    ))
                    .on_hover_text(path)
                    .clicked()
                {
                    self.trigger_set_path(rec.game_id.clone(), dir);
                    ui.close_menu();
                }
            }
        }
        let is_syncing = self.active_sync_id.as_ref() == Some(&rec.game_id);
        let is_queued = self.is_queued(&rec.game_id);
        let is_cover_loading = self.refreshing_cover_ids.contains(&rec.game_id);
        let es = self.es();
        let connected = self.auth.as_ref().is_some_and(|a| a.connected);
        if ui
            .add_enabled(
                connected
                    && !is_syncing
                    && !is_queued
                    && rec.save_path.is_some()
                    && matches!(
                        rec.planned_direction,
                        SyncDirection::Download | SyncDirection::Upload
                    ),
                egui::Button::new(self.tr("⟳ Sincronizar", "⟳ Sync")),
            )
            .clicked()
        {
            ui.close_menu();
            self.guarded_enqueue_sync_job(rec.clone(), SyncJobKind::Sync(SyncMode::Auto));
        }
        if ui
            .button(if rec.is_favorite {
                self.tr("★ Quitar de favoritos", "★ Unfavorite")
            } else {
                self.tr("☆ Añadir a favoritos", "☆ Favorite")
            })
            .clicked()
        {
            self.trigger_toggle_favorite(rec.game_id.clone());
            ui.close_menu();
        }
        let this_busy = is_syncing || is_queued;
        let mut excluded = self.auto.excluded.contains(&rec.game_id);
        if ui
            .checkbox(
                &mut excluded,
                self.tr(
                    "Excluir de sincronización automática",
                    "Exclude from auto-sync",
                ),
            )
            .changed()
        {
            let old = self.auto.clone();
            if excluded {
                self.auto.excluded.insert(rec.game_id.clone());
            } else {
                self.auto.excluded.remove(&rec.game_id);
            }
            self.save_preferences(old);
        }
        if ui
            .add_enabled(
                !this_busy && connected && rec.local.is_some(),
                egui::Button::new(self.tr("↑ Forzar subida", "↑ Force Upload")),
            )
            .clicked()
        {
            ui.close_menu();
            self.enqueue_sync_job(rec.clone(), SyncJobKind::Sync(SyncMode::ForceUpload));
        }
        if ui
            .add_enabled(
                !this_busy && connected && rec.remote.is_some() && rec.save_path.is_some(),
                egui::Button::new(self.tr("↓ Forzar descarga", "↓ Force Download")),
            )
            .clicked()
        {
            ui.close_menu();
            self.guarded_enqueue_sync_job(rec.clone(), SyncJobKind::Sync(SyncMode::ForceDownload));
        }
        if let Some(ref b) = rec.backup {
            let lbl = format!(
                "{} ({})",
                self.tr("↺ Restaurar backup", "↺ Restore Backup"),
                fmt_age(b.created_at_ms, es)
            );
            if ui
                .add_enabled(
                    !this_busy && rec.save_path.is_some(),
                    egui::Button::new(lbl),
                )
                .clicked()
            {
                ui.close_menu();
                self.guarded_enqueue_sync_job(rec.clone(), SyncJobKind::Restore);
            }
            if ui
                .button(self.tr("🗑 Borrar backup", "🗑 Delete Backup"))
                .clicked()
            {
                ui.close_menu();
                self.trigger_delete_backup(rec.game_id.clone());
            }
        }
        ui.separator();
        if let Some(ref sp) = rec.save_path {
            if ui
                .add_enabled(
                    !this_busy && !savesync_core::emulators::single(&rec.game_id),
                    egui::Button::new(self.tr("Archivos a sincronizar…", "Files to sync…")),
                )
                .clicked()
            {
                ui.close_menu();
                let tx = self.tx.clone();
                let dir = PathBuf::from(sp);
                let id = rec.game_id.clone();
                let name = rec.name.clone();
                thread::spawn(move || {
                    let result = AppPaths::discover()
                        .and_then(|paths| savesync_core::sync::file_choices(&paths, &id, &dir));
                    let event = match result {
                        Ok((mut files, selected)) => {
                            let all = selected.is_none();
                            let selected = selected.unwrap_or_else(|| files.clone());
                            files.extend(selected.iter().cloned());
                            WorkerEvent::Files(FileDialogState {
                                id,
                                name,
                                dir,
                                files,
                                selected,
                                all,
                            })
                        }
                        Err(e) => WorkerEvent::Error(e.to_string()),
                    };
                    let _ = tx.send(event);
                });
            }
            if ui
                .button(self.tr("📂 Abrir carpeta de partidas", "📂 Open Save Folder"))
                .clicked()
            {
                ui.close_menu();
                let _ = open::that(sp);
            }
        }
        if rec.backup.is_some() {
            if let Some(ref auth) = self.auth {
                let bdir = PathBuf::from(&auth.backups_dir).join(&rec.game_id);
                if ui
                    .button(self.tr("📦 Abrir carpeta de backup", "📦 Open Backup Folder"))
                    .clicked()
                {
                    ui.close_menu();
                    let _ = open::that(bdir);
                }
            }
        }
        if ui
            .button(self.tr("📁 Elegir carpeta manual…", "📁 Choose Folder Manually…"))
            .clicked()
        {
            ui.close_menu();
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                self.trigger_set_path(rec.game_id.clone(), folder);
            }
        }
        if rec.manual_path.is_some()
            && (rec.source == SaveSourceKind::ManualOverride
                || rec.source == SaveSourceKind::Emulator)
        {
            if ui
                .button(self.tr("↺ Usar ruta automática", "↺ Use Auto Path"))
                .clicked()
            {
                ui.close_menu();
                self.trigger_clear_path(rec.game_id.clone());
            }
        }
        ui.separator();
        if ui
            .button(self.tr("✏ Cambiar nombre…", "✏ Rename…"))
            .clicked()
        {
            ui.close_menu();
            self.rename_dialog = Some(RenameDialog {
                game_id: rec.game_id.clone(),
                name: rec.name.clone(),
                has_custom_name: rec.has_custom_name,
            });
        }
        if ui
            .add_enabled(
                !is_cover_loading,
                egui::Button::new(self.tr("🖼 Cambiar portada…", "🖼 Change cover…")),
            )
            .clicked()
        {
            ui.close_menu();
            self.picker = Some(art::Picker::new(rec));
        }
        if ui
            .button(self.tr("👁 Ocultar juego", "👁 Hide Game"))
            .clicked()
        {
            ui.close_menu();
            self.trigger_set_hidden(rec.game_id.clone(), true);
        }
        if rec.source == SaveSourceKind::CustomGame {
            if ui
                .button(self.tr("✕ Quitar juego añadido", "✕ Remove Custom Game"))
                .clicked()
            {
                ui.close_menu();
                self.trigger_remove_custom(rec.game_id.clone());
            }
        }
    }
    fn visible_indices(&self) -> Vec<usize> {
        let needle = self.search.trim().to_lowercase();
        let mut games: Vec<_> = self
            .games
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                !g.is_hidden && (needle.is_empty() || g.name.to_lowercase().contains(&needle))
            })
            .filter(|(_, g)| match self.filter {
                FilterMode::All => true,
                FilterMode::Favorites => g.is_favorite,
                FilterMode::NoPath => g.save_path.is_none(),
                FilterMode::Review => matches!(
                    g.planned_direction,
                    SyncDirection::Conflict | SyncDirection::Unverified
                ),
                FilterMode::Pending => matches!(
                    g.planned_direction,
                    SyncDirection::Upload | SyncDirection::Download
                ),
                FilterMode::Steam => g.steam_app_id.is_some() && g.shortcut_app_id.is_none(),
                FilterMode::Emulator(name) => platform(&g.game_id) == Some(name),
                FilterMode::Other => {
                    !g.game_id.starts_with("emu_")
                        && !savesync_core::eden::is_game(&g.game_id)
                        && (g.steam_app_id.is_none() || g.shortcut_app_id.is_some())
                }
            })
            .map(|(i, _)| i)
            .collect();
        match self.sort {
            SortMode::Smart => {}
            SortMode::Alpha => games.sort_by_cached_key(|i| self.games[*i].name.to_lowercase()),
            SortMode::Recent => games.sort_by(|a, b| {
                let (a, b) = (&self.games[*a], &self.games[*b]);
                let am = a
                    .local
                    .as_ref()
                    .map_or(0, |l| l.latest_mtime_ms)
                    .max(a.remote.as_ref().map_or(0, |r| r.latest_mtime_ms));
                let bm = b
                    .local
                    .as_ref()
                    .map_or(0, |l| l.latest_mtime_ms)
                    .max(b.remote.as_ref().map_or(0, |r| r.latest_mtime_ms));
                bm.cmp(&am)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
        }

        games
    }
    pub(super) fn draw_games_tab(&mut self, ui: &mut egui::Ui) {
        let games = self.visible_indices();
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.title(self.filter)).size(28.).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Slider::new(&mut self.tile, 135.0..=260.).show_value(false));
            });
        });
        ui.weak(format!(
            "{} {}   ·   {}",
            games.len(),
            self.tr("elementos", "items"),
            match self.sort {
                SortMode::Alpha => "A – Z",
                SortMode::Recent => self.tr("Recientes", "Recent"),
                _ => self.tr("Inteligente", "Smart"),
            }
        ));
        ui.add_space(12.);
        if !self.refreshing && !self.auth.as_ref().is_some_and(|a| a.connected) {
            if ui
                .link(self.tr(
                    "Conectar OneDrive para sincronizar  →",
                    "Connect OneDrive to sync  →",
                ))
                .clicked()
            {
                self.tab = Tab::Account;
            }
        }
        if games.is_empty() {
            if self.refreshing {
                ui.spinner();
            } else {
                ui.label(self.tr(
                    "Sin resultados. Podés añadir juegos o revisar Carpetas.",
                    "No results. Add games or check Folders.",
                ));
            }
            return;
        }
        // Reserve a separate gutter so the scrollbar never floats over a cover.
        ui.spacing_mut().scroll = egui::style::ScrollStyle {
            bar_width: 7.,
            bar_inner_margin: 8.,
            bar_outer_margin: 1.,
            ..egui::style::ScrollStyle::solid()
        };
        let available = ui.available_width() - 16.;
        let gap = 18.;
        let columns = (((available + gap) / (self.tile + gap)).round() as usize).max(1);
        let width = ((available + gap) / columns as f32 - gap).min(285.);
        let height = width * 1.5 + 72.;
        egui::ScrollArea::vertical()
            .id_salt((self.title(self.filter), &self.search))
            .show_rows(ui, height, games.len().div_ceil(columns), |ui, range| {
                let rows = &games[range.start * columns..(range.end * columns).min(games.len())];
                self.on_screen = rows
                    .iter()
                    .map(|i| self.games[*i].game_id.clone())
                    .collect();
                for row in rows.chunks(columns) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for i in row {
                            let game = self.games[*i].clone();
                            self.card(ui, &game, width, height);
                        }
                    });
                }
            });
    }
    fn card(&mut self, ui: &mut egui::Ui, g: &GameRecord, w: f32, h: f32) {
        let (rect, r) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let cover = Rect::from_min_size(rect.min + vec2(3., 3.), vec2(w - 6., (w - 6.) * 1.5));
        let p = ui.painter();
        if let Some(texture) = self.cover_texture(ui.ctx(), &g.game_id) {
            egui::Image::new((texture, cover.size()))
                .rounding(12.)
                .paint_at(ui, cover);
        } else {
            landscape(p, cover, &g.name);
            p.text(
                cover.center_bottom() - vec2(0., w * 0.105),
                Align2::CENTER_CENTER,
                if let Some(name) = platform(&g.game_id) {
                    name
                } else if g.steam_app_id.is_some() && g.shortcut_app_id.is_none() {
                    "S T E A M"
                } else {
                    self.tr("O T R O S", "O T H E R")
                },
                FontId::proportional(10.),
                Color32::from_gray(208),
            );
        }
        if self.selected.as_ref() == Some(&g.game_id) || r.hovered() {
            p.rect_stroke(
                cover.expand(3.),
                14.,
                Stroke::new(2.0_f32, if r.hovered() { Color32::WHITE } else { ACCENT }),
            );
        }
        let star = cover.right_top() + vec2(-24., 24.);
        p.circle_filled(star, 16., Color32::from_black_alpha(150));
        p.text(
            star,
            Align2::CENTER_CENTER,
            if g.is_favorite { "★" } else { "☆" },
            FontId::proportional(17.),
            if g.is_favorite {
                Color32::GOLD
            } else {
                Color32::WHITE
            },
        );
        let label = cover.left_bottom() + vec2(0., 9.);
        let clipped = p.with_clip_rect(p.clip_rect().intersect(rect));
        let mut job = egui::text::LayoutJob::simple_singleline(
            g.name.clone(),
            FontId::proportional(15.),
            Color32::WHITE,
        );
        job.wrap.max_width = w - 6.;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        clipped.galley(label, p.layout_job(job), Color32::WHITE);
        let (txt, col) = self.state(g);
        let size = p
            .layout_no_wrap(txt.to_owned(), FontId::proportional(13.), col)
            .size();
        let action = Rect::from_center_size(
            pos2(cover.center().x, label.y + 33.),
            vec2((size.x + 22.).min(w - 6.), 26.),
        );
        let enabled = self.auth.as_ref().is_some_and(|a| a.connected)
            && g.save_path.is_some()
            && matches!(
                g.planned_direction,
                SyncDirection::Upload | SyncDirection::Download
            )
            && !self.running_games.contains_key(&g.game_id)
            && self.active_sync_id.as_ref() != Some(&g.game_id)
            && !self.is_queued(&g.game_id);
        let review = !enabled
            && (g.save_path.is_none()
                || matches!(
                    g.planned_direction,
                    SyncDirection::Conflict | SyncDirection::Unverified
                ));
        let hover = (enabled || review)
            && r.hovered()
            && ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|pos| action.contains(pos));
        if enabled || review {
            clipped.rect_filled(
                action,
                7.,
                col.gamma_multiply(if hover { 0.42 } else { 0.16 }),
            );
            clipped.rect_stroke(
                action,
                7.,
                Stroke::new(1.0_f32, col.gamma_multiply(if hover { 1. } else { 0.55 })),
            );
            if hover {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        clipped.text(
            action.center(),
            Align2::CENTER_CENTER,
            txt,
            FontId::proportional(13.),
            if hover { Color32::WHITE } else { col },
        );
        let on_star = r
            .interact_pointer_pos()
            .is_some_and(|pos| pos.distance(star) < 18.);
        if r.clicked() && on_star {
            self.trigger_toggle_favorite(g.game_id.clone());
        } else if r.clicked() || r.secondary_clicked() {
            self.selected = Some(g.game_id.clone());
        }
        if r.clicked() && hover && review {
            self.details = true;
        }
        if r.clicked() && !r.double_clicked() && hover && enabled {
            self.guarded_enqueue_sync_job(g.clone(), SyncJobKind::Sync(SyncMode::Auto));
        }
        r.context_menu(|ui| {
            if ui.button(self.tr("Ver detalles", "Show details")).clicked() {
                self.selected = Some(g.game_id.clone());
                self.details = true;
                ui.close_menu();
            }
            self.menu(ui, g);
        });
        r.on_hover_text(format!(
            "{}\n{}\n{}",
            g.name,
            g.save_path.as_deref().unwrap_or("—"),
            self.tr("Clic derecho para opciones", "Right-click for options")
        ));
    }
}
fn heading(ui: &mut egui::Ui, label: &str) {
    ui.add_space(14.);
    ui.label(RichText::new(label).color(TEXT_MUTED).size(12.).strong());
}
fn nav(ui: &mut egui::Ui, icon: &str, label: &str, active: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    if active || r.hovered() {
        ui.painter()
            .rect_filled(rect, 8., Color32::from_gray(if active { 59 } else { 47 }));
    }
    ui.painter().text(
        rect.left_center() + vec2(17., 0.),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(16.),
        ACCENT,
    );
    ui.painter().text(
        rect.left_center() + vec2(38., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        Color32::WHITE,
    );
    r.clicked()
}
fn landscape(p: &egui::Painter, r: Rect, name: &str) {
    let seed = name
        .bytes()
        .fold(0usize, |s, c| s.wrapping_mul(31).wrapping_add(c as usize));
    let (top, sky) = [
        ([36, 43, 88], [247, 164, 127]),
        ([62, 24, 75], [226, 67, 130]),
        ([20, 69, 76], [129, 207, 190]),
        ([60, 47, 107], [182, 141, 220]),
        ([138, 57, 41], [255, 197, 105]),
    ][seed % 5];
    let at = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    p.rect_filled(r, 12., Color32::from_rgb(top[0], top[1], top[2]));
    for i in 0..100 {
        let t = i as f32 / 100.;
        let c = |j: usize| egui::lerp(top[j] as f32..=sky[j] as f32, t) as u8;
        p.rect_filled(
            Rect::from_min_max(
                at(0., 0.08 + t * 0.66),
                at(1., 0.08 + t * 0.66) + vec2(0., r.height() * 0.0066 + 1.),
            ),
            0.,
            Color32::from_rgb(c(0), c(1), c(2)),
        );
    }
    for i in 0..22 {
        p.circle_filled(
            at(
                ((seed % 83 + i * 37) % 90 + 5) as f32 / 100.,
                ((i * 73) % 36 + 4) as f32 / 100.,
            ),
            0.9,
            Color32::from_white_alpha(105),
        );
    }
    p.circle_filled(
        at(0.24 + (seed % 5) as f32 * 0.13, 0.51),
        r.width() * 0.165,
        Color32::from_rgb(250, 232, 191),
    );
    for layer in 0..4 {
        let base = 0.69 + layer as f32 * 0.065;
        let y = |i: usize| {
            base - (((seed % 31 + i * 13 + layer * 7) % 17) as f32 * 0.004
                + (i as f32 * 0.84 + layer as f32 * 1.5 + seed as u8 as f32).sin() * 0.05)
        };
        let color = [
            Color32::from_black_alpha(60),
            Color32::from_black_alpha(90),
            Color32::from_rgb(36, 32, 52),
            Color32::from_rgb(14, 15, 30),
        ][layer];
        for i in 0..12 {
            let x = i as f32 / 12.;
            let next = (i + 1) as f32 / 12.;
            p.add(egui::Shape::convex_polygon(
                vec![at(x, y(i)), at(next, y(i + 1)), at(next, 0.92), at(x, 0.92)],
                color,
                Stroke::NONE,
            ));
        }
    }
    p.rect_filled(
        Rect::from_min_max(at(0., 0.84), r.max),
        Rounding {
            nw: 0.,
            ne: 0.,
            sw: 12.,
            se: 12.,
        },
        Color32::from_rgb(14, 15, 30),
    );
    let mut title = name.to_uppercase();
    if title.chars().count() > 32 {
        title = title.chars().take(30).collect::<String>() + "…";
    }
    let galley = p.layout(
        title,
        FontId::proportional(r.width() * 0.083),
        Color32::WHITE,
        r.width() * 0.85,
    );
    p.galley(at(0.5, 0.27) - galley.size() * 0.5, galley, Color32::WHITE);
}
