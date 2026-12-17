use super::*;
use std::{
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
};

// Private inherited pipes. Only the resident process owns the queue and writes save data.
#[derive(Serialize, Deserialize)]
pub(super) enum Request {
    ListCloudConfigs(),
    BackupConfig(),
    RestoreConfig(Option<String>, bool),
    DeleteBackup(String),
    DeleteCloud(String),
    SetPath(String, PathBuf),
    ClearPath(String),
    RemoveCustom(String),
    ToggleFavorite(String),
    SetHidden(String, bool),
    RenameGame(String, String, bool),
    SetBackupsDir(PathBuf),
    ClearBackupsDir(),
    AddCustom(CustomGameEntry),
    AddGameRoot(PathBuf),
    RemoveGameRoot(String),
    RefreshCover(String),
    Auth(),
    Disconnect(),

    Job(String, SyncJobKind),
    Batch(Vec<String>),
    Refresh(bool, bool),
    Settings(Preferences),
    Cancel,
    Language(Lang),
    Choose(String,PathBuf),
    Selection(String, PathBuf, Option<savesync_core::snapshot::Selection>),
}
#[derive(Serialize, Deserialize)]
struct View {
    lang: Lang,
    auto: Preferences,
    refreshing: bool,
    active_sync_id: Option<String>,
    sync_queue: VecDeque<SyncJob>,
    status_line: String,
    auth: Option<AuthState>,
    games: Vec<GameRecord>,
    cloud: Option<CloudStorageInfo>,
    opened_auth_url: Option<String>,
    cloud_configs: Option<CloudConfigOverview>,
    config_busy: bool,
    running_games: HashMap<String, String>,
    cover_paths: HashMap<String, PathBuf>,
    refreshing_cover_ids: HashSet<String>,

    auth_busy: bool,
    focus: bool,
}
impl View {
    fn capture(a: &SaveSyncApp) -> Self {
        Self {
            lang: a.lang.clone(),
            auto: a.auto.clone(),
            refreshing: a.refreshing.clone(),
            active_sync_id: a.active_sync_id.clone(),
            sync_queue: a.sync_queue.clone(),
            status_line: a.status_line.clone(),
            auth: a.auth.clone(),
            games: a.games.clone(),
            cloud: a.cloud.clone(),
            opened_auth_url: a.opened_auth_url.clone(),
            cloud_configs: a.cloud_configs.clone(),
            config_busy: a.config_busy.clone(),
            running_games: a.running_games.clone(),
            cover_paths: a.cover_paths.clone(),
            refreshing_cover_ids: a.refreshing_cover_ids.clone(),
            auth_busy: a.auth_cancel.is_some(),
            focus: a.focus,
        }
    }
    fn apply(self, a: &mut SaveSyncApp, ctx: &egui::Context) {
        if self.focus {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if a.active_sync_id.is_some()
            && a.active_sync_id != self.active_sync_id
            && a.activity_limit > 0
        {
            if let Ok(paths) = AppPaths::discover() {
                a.activity = savesync_core::activity::recent(&paths);
            }
        }
        a.cover_textures.retain(|id, _| {
            self.cover_paths.get(id) == a.cover_paths.get(id)
                && !a.refreshing_cover_ids.contains(id)
        });
        a.auth_cancel = self.auth_busy.then(|| Arc::new(AtomicBool::new(false)));
        a.lang = self.lang;
        a.auto = self.auto;
        a.refreshing = self.refreshing;
        a.active_sync_id = self.active_sync_id;
        a.sync_queue = self.sync_queue;
        a.status_line = self.status_line;
        a.auth = self.auth;
        a.games = self.games;
        a.cloud = self.cloud;
        a.opened_auth_url = self.opened_auth_url;
        a.cloud_configs = self.cloud_configs;
        a.config_busy = self.config_busy;
        a.running_games = self.running_games;
        a.cover_paths = self.cover_paths;
        a.refreshing_cover_ids = self.refreshing_cover_ids;
    }
}
impl SaveSyncApp {
    fn handle(&mut self, cmd: Request) {
        self.dirty = true;
        match cmd {
            Request::ListCloudConfigs() => self.trigger_list_cloud_configs(),
            Request::BackupConfig() => self.trigger_backup_config(),
            Request::RestoreConfig(profile_id, shared_only) => {
                self.trigger_restore_config(profile_id, shared_only)
            }
            Request::DeleteBackup(game_id) => self.trigger_delete_backup(game_id),
            Request::DeleteCloud(game_id) => self.trigger_delete_cloud(game_id),
            Request::SetPath(game_id, dir) => self.trigger_set_path(game_id, dir),
            Request::ClearPath(game_id) => self.trigger_clear_path(game_id),
            Request::RemoveCustom(game_id) => self.trigger_remove_custom(game_id),
            Request::ToggleFavorite(game_id) => self.trigger_toggle_favorite(game_id),
            Request::SetHidden(game_id, hidden) => self.trigger_set_hidden(game_id, hidden),
            Request::RenameGame(game_id, new_name, refresh_cover) => {
                self.trigger_rename_game(game_id, new_name, refresh_cover)
            }
            Request::SetBackupsDir(dir) => self.trigger_set_backups_dir(dir),
            Request::ClearBackupsDir() => self.trigger_clear_backups_dir(),
            Request::AddCustom(entry) => self.trigger_add_custom(entry),
            Request::AddGameRoot(dir) => self.trigger_add_game_root(dir),
            Request::RemoveGameRoot(dir) => self.trigger_remove_game_root(dir),
            Request::RefreshCover(id) => {
                if let Some(rec) = self.games.iter().find(|g| g.game_id == id).cloned() {
                    self.trigger_refresh_cover(rec)
                }
            }
            Request::Auth() => self.trigger_auth(),
            Request::Disconnect() => self.trigger_disconnect(),

            Request::Job(id, k) => {
                if let Some(g) = self.games.iter().find(|g| g.game_id == id).cloned() {
                    self.enqueue_sync_job(g, k)
                }
            }
            Request::Batch(ids) => self.enqueue_batch_sync(
                ids.iter()
                    .filter_map(|id| self.games.iter().find(|g| &g.game_id == id).cloned())
                    .collect(),
            ),
            Request::Refresh(cloud, auto) => {
                self.pending_auto |= auto;
                self.trigger_refresh(cloud)
            }
            Request::Settings(p) => {
                let old = std::mem::replace(&mut self.auto, p);
                self.save_preferences(old)
            }
            Request::Choose(id,file)=>match AppPaths::discover().and_then(|p|savesync_core::covers::choose(&p,&id,&file)){
 Ok(path)=>{self.cover_paths.insert(id,path);self.status_line=self.tr("Portada actualizada","Cover updated").into();},
 Err(e)=>self.status_line=e.to_string(),
 },
 Request::Language(lang) => self.lang = lang,
            Request::Cancel => {
                if let Some(flag) = &self.auth_cancel {
                    flag.store(true, Ordering::Relaxed)
                }
            }
            Request::Selection(id, dir, selection) => {
                let message = self.tr("Selección guardada", "Selection saved").to_owned();
                self.spawn_action(true, move |paths| {
                    savesync_core::sync::set_selection(paths, &id, &dir, selection)
                        .map_err(|e| e.to_string())?;
                    Ok(message)
                });
            }
        }
    }
}
fn write_frame(mut out: impl Write, v: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(v)?;
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(&bytes)?;
    out.flush()
}
fn read_frame<T: serde::de::DeserializeOwned>(mut input: impl Read) -> Option<T> {
    let mut header = [0; 4];
    input.read_exact(&mut header).ok()?;
    let n = u32::from_le_bytes(header) as usize;
    if n > 32 * 1024 * 1024 {
        return None;
    }
    let mut bytes = vec![0; n];
    input.read_exact(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}
pub(super) fn send(cmd: Request) {
    if write_frame(io::stdout().lock(), &cmd).is_err() {
        // Lost the owner. Never apply queued commands locally.
        std::process::exit(1);
    }
}
struct Session {
    child: Child,
    rx: Receiver<Request>,
    tx: mpsc::SyncSender<View>,
}
impl Session {
    fn open() -> io::Result<Self> {
        let mut child = Command::new(env::current_exe()?)
            .arg("--ui")
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdout.take().unwrap();
        let mut output = child.stdin.take().unwrap();
        let owner = thread::current();
        let (commands, rx) = mpsc::sync_channel(64);
        thread::spawn(move || {
            while let Some(cmd) = read_frame(&mut input) {
                if commands.send(cmd).is_err() {
                    break;
                }
                owner.unpark();
            }
            drop(commands);
            owner.unpark();
        });
        let (tx, views) = mpsc::sync_channel::<View>(1);
        let owner = thread::current();
        thread::spawn(move || {
            for v in views {
                owner.unpark();
                if write_frame(&mut output, &v).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, rx, tx })
    }
}
struct Window(SaveSyncApp, Receiver<View>, Option<Instant>);
impl Drop for Window {
    fn drop(&mut self) {
        if let (Ok(paths), Ok(data)) = (
            AppPaths::discover(),
            serde_json::to_vec(&(self.0.tile, self.0.details)),
        ) {
            let _ =
                savesync_core::config::write_atomic(&paths.data_dir.join("library.json"), &data);
        }
    }
}
impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        loop {
            match self.1.try_recv() {
                Ok(v) => v.apply(&mut self.0, ctx),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }
        // Recover a missed process event when the user returns to an open library.
        if !ctx.input(|i| i.focused) {
            self.2.get_or_insert_with(Instant::now);
        } else if self.2.take().is_some_and(|t|t.elapsed()>=Duration::from_secs(30))
            && self.0.auto.enabled && self.0.auto.refresh && !self.0.refreshing && self.0.active_sync_id.is_none()
            && self.0.running_games.is_empty() {
            send(Request::Refresh(false,true));
        }
        self.0.draw(ctx);
    }
}
fn window() -> eframe::Result<()> {
    let Some(first) = read_frame::<View>(io::stdin()) else {
        return Ok(());
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1280., 820.])
        .with_min_inner_size([900., 600.]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    eframe::run_native(
        "SaveSync",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let mut app = SaveSyncApp::new(true);
            if let Ok(data) = fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
                let mut fonts = egui::FontDefinitions::default();
                fonts
                    .font_data
                    .insert("Segoe".into(), egui::FontData::from_owned(data));
                fonts
                    .families
                    .get_mut(&egui::FontFamily::Proportional)
                    .unwrap()
                    .insert(0, "Segoe".into());
                if let Ok(symbols) = fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
                    fonts
                        .font_data
                        .insert("Symbols".into(), egui::FontData::from_owned(symbols));
                    fonts
                        .families
                        .get_mut(&egui::FontFamily::Proportional)
                        .unwrap()
                        .push("Symbols".into());
                }
                ctx.set_fonts(fonts);
            }
            apply_modern_theme(&ctx);
            first.apply(&mut app, &ctx);
            if let Ok(paths) = AppPaths::discover() {
                if let Ok(bytes) = fs::read(paths.data_dir.join("library.json")) {
                    if let Ok((size, details)) = serde_json::from_slice::<(f32, bool)>(&bytes) {
                        app.tile = size.clamp(135., 260.);
                        app.details = details;
                    }
                }
            }
            app.app_icon_tex = load_app_icon_rgba().map(|(size, rgba)| {
                ctx.load_texture(
                    "icon",
                    egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
                    egui::TextureOptions::LINEAR,
                )
            });
            let (tx, rx) = mpsc::sync_channel(2);
            thread::spawn(move || {
                while let Some(v) = read_frame(io::stdin()) {
                    if tx.send(v).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                drop(tx);
                ctx.request_repaint();
            });
            Ok(Box::new(Window(app, rx,None)))
        }),
    )
}
pub(super) fn run() -> eframe::Result<()> {
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--ui")) {
        return window();
    }
    if !tray::single() {
        return Ok(());
    }
    let mut a = SaveSyncApp::new(false);
    let mut session: Option<Session> = None;
    loop {
        if let Some(s) = &mut session {
            while let Ok(cmd) = s.rx.try_recv() {
                a.handle(cmd)
            }
            if let Ok(Some(status)) = s.child.try_wait() {
                if !status.success() {
                    tray::notify(a.tr(
                        "Se cerró la interfaz de SaveSync",
                        "SaveSync window stopped unexpectedly",
                    ));
                }
                while let Ok(cmd) = s.rx.recv() {
                    a.handle(cmd)
                }
                session = None;
                a.hidden = true;
                a.quitting = !(a.tray.available && (a.auto.tray || !status.success()));
                a.cancel_covers.store(true, Ordering::Relaxed);
            }
        }
        let delay = a.tick();
        if a.quitting {
            drop(session.take());
            a.poll_worker();
            if a.active_sync_id.is_none() && a.actions == 0 && !a.config_busy {
                return Ok(());
            }
            thread::park_timeout(Duration::from_millis(100));
            continue;
        }
        if !a.hidden && session.is_none() {
            match Session::open() {
                Ok(s) => {
                    session = Some(s);
                    a.dirty = true
                }
                Err(e) => {
                    tray::notify(&e.to_string());
                    a.quitting = true;
                    continue;
                }
            }
        }
        if let Some(s) = &session {
            if a.dirty {
                match s.tx.try_send(View::capture(&a)) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => {
                        thread::park_timeout(Duration::from_millis(100));
                        continue;
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        thread::park_timeout(Duration::from_millis(100));
                        continue;
                    }
                }
                a.dirty = false;
                a.focus = false;
            }
        }
        if a.actions > 0 {
            thread::park_timeout(Duration::from_millis(100))
        } else if let Some(t) = delay {
            thread::park_timeout(t)
        } else if session.is_some() {
            thread::park_timeout(Duration::from_secs(1))
        } else {
            thread::park()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_are_independent() {
        let mut buf = Vec::new();
        for name in ["Juego con ñ", "第二"] {
            write_frame(&mut buf, &Request::ToggleFavorite(name.into())).unwrap();
        }
        let mut input = buf.as_slice();
        for name in ["Juego con ñ", "第二"] {
            assert!(
                matches!(read_frame(&mut input),Some(Request::ToggleFavorite(value)) if value==name)
            );
        }
        assert!(input.is_empty());
    }
    #[test]
    fn reject_bad_frames() {
        for bytes in [vec![255; 4], vec![10, 0, 0, 0, 1], vec![1, 0, 0, 0, 42]] {
            assert!(read_frame::<Request>(&bytes[..]).is_none());
        }
    }
}
