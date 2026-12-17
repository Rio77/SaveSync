use super::*;
pub(super) fn language() -> Option<Lang> {
    let p = AppPaths::discover().ok()?;
    serde_json::from_slice(&fs::read(p.data_dir.join("language.json")).ok()?).ok()
}
pub(super) struct Picker {
    id: String,
    query: String,
    appid: Option<u32>,
    pending: Option<Receiver<Vec<PathBuf>>>,
    images: Vec<(PathBuf, egui::TextureHandle)>,
    error: String,
    grid_key: String,
}
impl Picker {
    pub(super) fn new(g: &GameRecord) -> Self {
        let mut picker = Self {
            id: g.game_id.clone(),
            query: g.name.clone(),
            appid: g.steam_app_id,
            pending: None,
            images: vec![],
            error: String::new(),
            grid_key: String::new(),
        };
        if !g.name.starts_with("Eden · ") {
            picker.search();
        }
        picker
    }
    fn search(&mut self) {
        let q = self.query.trim().to_owned();
        if q.is_empty() {
            return;
        }
        let appid = self.appid;
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.images.clear();
        thread::spawn(move || {
            let result = AppPaths::discover()
                .map(|p| savesync_core::covers::options(&p, &q, appid))
                .unwrap_or_default();
            let _ = tx.send(result);
        });
    }
}
fn thumbnail(file: &PathBuf) -> Option<egui::ColorImage> {
    if fs::metadata(file).ok()?.len() > 4194304 {
        return None;
    }
    let mut reader = image::ImageReader::open(file)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?.thumbnail(210, 315).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        &img,
    ))
}
impl SaveSyncApp {
    pub(super) fn language_setting(&mut self, ui: &mut egui::Ui) {
        let old = self.preference;
        let auto = self.tr("Automático", "Automatic");
        ui.horizontal(|ui| {
            ui.label(self.tr("Idioma", "Language"));
            egui::ComboBox::from_id_salt("language")
                .selected_text(match old {
                    None => auto,
                    Some(Lang::Es) => "Español",
                    Some(Lang::En) => "English",
                })
                .show_ui(ui, |ui| {
                    for (v, name) in [
                        (None, auto),
                        (Some(Lang::Es), "Español"),
                        (Some(Lang::En), "English"),
                    ] {
                        ui.selectable_value(&mut self.preference, v, name);
                    }
                });
        });
        if old != self.preference {
            self.lang = self.preference.unwrap_or_else(detect_lang);
            send(Request::Language(self.lang));
            if let Ok(p) = AppPaths::discover() {
                let _ = savesync_core::config::write_atomic(
                    &p.data_dir.join("language.json"),
                    &serde_json::to_vec(&self.preference).unwrap(),
                );
            }
        }
    }
    pub(super) fn draw_picker(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.picker.take() else {
            return;
        };
        if let Some(rx) = &p.pending {
            if let Ok(files) = rx.try_recv() {
                p.pending = None;
                for file in files {
                    if let Some(img) = thumbnail(&file) {
                        p.images.push((
                            file,
                            ctx.load_texture("preview", img, egui::TextureOptions::LINEAR),
                        ));
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
        }
        let mut open = true;
        let mut pick = None;
        egui::Window::new(self.tr("Cambiar portada", "Change cover"))
            .open(&mut open)
            .collapsible(false)
            .default_width(600.)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut p.query);
                    if ui
                        .add_enabled(
                            p.pending.is_none(),
                            egui::Button::new(self.tr("Buscar", "Search")),
                        )
                        .clicked()
                    {
                        p.search();
                    }
                    if ui
                        .button(self.tr("Imagen local…", "Local image…"))
                        .clicked()
                    {
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter("PNG, JPEG, WebP", &["jpg", "jpeg", "png", "webp"])
                            .pick_file()
                        {
                            if thumbnail(&file).is_some() {
                                pick = Some(file);
                            } else {
                                p.error = self
                                    .tr(
                                        "Imagen no válida o mayor de 4 MiB",
                                        "Invalid image or larger than 4 MiB",
                                    )
                                    .into();
                            }
                        }
                    }
                });
                ui.weak("SteamGridDB · Steam · Lutris     /     PNG, JPEG, WebP · 4 MiB");
                ui.collapsing(
                    self.tr("SteamGridDB · clave personal", "SteamGridDB · personal key"),
                    |ui| {
                        ui.hyperlink_to(
                            self.tr("Obtener clave", "Get API key"),
                            "https://www.steamgriddb.com/profile/preferences/api",
                        );
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut p.grid_key).password(true));
                            let save = ui
                                .add_enabled(
                                    !p.grid_key.trim().is_empty(),
                                    egui::Button::new(self.tr("Guardar", "Save")),
                                )
                                .clicked();
                            let remove = ui.button(self.tr("Quitar", "Remove")).clicked();
                            if save || remove {
                                match AppPaths::discover().and_then(|paths| {
                                    savesync_core::covers::save_grid_key(
                                        &paths,
                                        if remove { "" } else { &p.grid_key },
                                    )
                                }) {
                                    Ok(()) => {
                                        p.grid_key.clear();
                                        p.error.clear();
                                        p.search();
                                    }
                                    Err(e) => p.error = e.to_string(),
                                }
                            }
                        });
                    },
                );
                if !p.error.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &p.error);
                }
                if p.pending.is_some() {
                    ui.spinner();
                } else if p.images.is_empty() {
                    ui.label(self.tr(
                        "Sin resultados. Probá con otro nombre.",
                        "No results. Try another name.",
                    ));
                }
                egui::ScrollArea::vertical()
                    .max_height(430.)
                    .show(ui, |ui| {
                        for row in p.images.chunks(4) {
                            ui.horizontal(|ui| {
                                for (path, img) in row {
                                    if ui
                                        .add(egui::ImageButton::new((
                                            img.id(),
                                            Vec2::new(126., 189.),
                                        )))
                                        .clicked()
                                    {
                                        pick = Some(path.clone());
                                    }
                                }
                            });
                        }
                    });
            });
        if let Some(file) = pick {
            self.cover_textures.remove(&p.id);
            send(Request::Choose(p.id, file));
        } else if open {
            self.picker = Some(p);
        }
    }
}
