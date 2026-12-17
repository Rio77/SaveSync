#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tray;
use savesync_core::automatic::Preferences;
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, Vec2};
use savesync_core::backup::delete_backup;
use savesync_core::config::AppPaths;
use savesync_core::covers::{build_http_client, ensure_cover_cached, refresh_single_cover};
use savesync_core::discovery::scan_games;
use savesync_core::manifest::SaveManifest;
use savesync_core::model::{
    sanitize_custom_game_id, validate_game_id, AuthState, CloudConfigOverview, CloudStorageInfo,
    ConfigRestoreOutcome, CustomGameEntry, DeviceConfigBackup, GameRecord, SaveSourceKind,
    SyncDirection, SyncMode, SyncOutcome,
};
use savesync_core::onedrive::OneDriveClient;
use savesync_core::running::detect_running_games_now;
use savesync_core::steam::SteamEnvironment;
use savesync_core::sync::{decide_sync, restore_game_backup, sync_single_game};
use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
    Arc,
};
use std::thread;
use std::time::{Duration, Instant};

const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icon_256.png");

fn load_app_icon_rgba() -> Option<([usize; 2], Vec<u8>)> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?;
    let rgba = img.to_rgba8();
    let w = rgba.width() as usize;
    let h = rgba.height() as usize;
    Some(([w, h], rgba.into_raw()))
}

fn load_window_icon() -> Option<egui::IconData> {
    let ([w, h], rgba) = load_app_icon_rgba()?;
    Some(egui::IconData {
        rgba,
        width: w as u32,
        height: h as u32,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Games,
    Cloud,
    Folders,
    Account,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FilterMode {
    All,
    Pending,
    NoPath,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortMode {
    Smart,
    Alpha,
    Recent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Es,
    En,
}

fn detect_lang() -> Lang {
    for var in ["LC_ALL", "LANG", "LANGUAGE"] {
        if let Ok(v) = env::var(var) {
            if v.to_ascii_lowercase().starts_with("es") {
                return Lang::Es;
            }
        }
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let lang_id = unsafe { GetUserDefaultUILanguage() } & 0x03ff;
        if lang_id == 0x0a {
            return Lang::Es;
        }
    }
    Lang::En
}

#[derive(Clone)]
enum SyncJobKind {
    Automatic(bool),
    Sync(SyncMode),
    Restore,
}

#[derive(Clone)]
struct SyncJob {
    game: GameRecord,
    kind: SyncJobKind,
}

struct FileDialogState {
    id: String,
    name: String,
    dir: PathBuf,
    files: savesync_core::snapshot::Selection,
    selected: savesync_core::snapshot::Selection,
    all: bool,
}

enum WorkerEvent {
    Files(FileDialogState),
    Refreshed {
        auth: AuthState,
        games: Vec<GameRecord>,
        cloud: Option<CloudStorageInfo>,
    },
    SyncJobDone {
        game_id: String,
        res: Result<SyncOutcome, String>,
    },
    AuthFinished(Result<bool, String>),
    ActionDone {
        refresh_after: bool,
        res: Result<String, String>,
    },
    CoverReady {
        game_id: String,
        path: Option<PathBuf>,
    },
    SingleCoverDone {
        game_id: String,
        name: String,
        path: Option<PathBuf>,
    },
    CoversDone,
    RunningGames(HashMap<String, String>),
    CloudConfigsLoaded(Result<CloudConfigOverview, String>),
    ConfigBackedUp(Result<DeviceConfigBackup, String>),
    ConfigRestored(Result<ConfigRestoreOutcome, String>),
    Error(String),
}

struct AddCustomDialog {
    name: String,
    cloud_id: String,
    save_path: String,
}

struct RenameDialog {
    game_id: String,
    name: String,
    has_custom_name: bool,
}

struct DeleteCloudConfirm {
    game_id: String,
    game_name: String,
}

struct SyncConfirmModal {
    favorites_only: bool,
    games: Vec<GameRecord>,
    upload: usize,
    download: usize,
    up_to_date: usize,
    skipped_running: Vec<String>,
}

struct RunningWarnModal {
    job: SyncJob,
    exe_name: String,
}

struct ConfigRestoreConfirm {
    profile_id: Option<String>,
    shared_only: bool,
    label: String,
    os_mismatch: bool,
}

struct SaveSyncApp {
    activity_limit: usize,
    activity: Vec<savesync_core::activity::Entry>,
    auto:Preferences, tray:tray::Tray, paused:Arc<AtomicBool>, hidden:bool, quitting:bool,
    pending_auto:bool, closed:HashMap<String,Instant>, automated:bool,
    lang: Lang,
    tab: Tab,
    filter: FilterMode,
    sort: SortMode,
    refreshing: bool,
    active_sync_id: Option<String>,
    sync_queue: VecDeque<SyncJob>,
    status_line: String,
    search: String,
    manifest: Arc<SaveManifest>,
    auth: Option<AuthState>,
    games: Vec<GameRecord>,
    cloud: Option<CloudStorageInfo>,
    auth_cancel: Option<Arc<AtomicBool>>,
    opened_auth_url: Option<String>,
    add_dialog: Option<AddCustomDialog>,
    files_dialog: Option<FileDialogState>,
    rename_dialog: Option<RenameDialog>,
    delete_confirm: Option<DeleteCloudConfirm>,
    sync_confirm: Option<SyncConfirmModal>,
    running_warn: Option<RunningWarnModal>,
    config_restore_confirm: Option<ConfigRestoreConfirm>,
    cloud_configs: Option<CloudConfigOverview>,
    config_busy: bool,
    running_games: HashMap<String, String>,
    last_proc_scan: Instant,
    proc_scan_in_flight: bool,
    cover_paths: HashMap<String, PathBuf>,
    cover_textures: HashMap<String, egui::TextureHandle>,
    app_icon_tex: Option<egui::TextureHandle>,
    refreshing_cover_ids: HashSet<String>,
    fetching_covers: bool,
    cancel_covers: Arc<AtomicBool>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

const BG_DARK: Color32 = Color32::from_rgb(11, 15, 23);
const SIDEBAR_BG: Color32 = Color32::from_rgb(14, 20, 32);
const CARD_BG: Color32 = Color32::from_rgb(19, 26, 38);
const CARD_BORDER: Color32 = Color32::from_rgb(36, 48, 68);
const ACCENT: Color32 = Color32::from_rgb(56, 189, 248);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);

impl SaveSyncApp {
    fn new() -> Self {
        let app_icon_tex = None;
        let (tx, rx) = mpsc::channel();
        let manifest = Arc::new(SaveManifest::load_default());
        let auto=AppPaths::discover().and_then(|p|Preferences::load(&p)).unwrap_or_default();
        let tray=tray::start();
        let hidden=auto.minimized&&tray.available;
        let mut app = Self {
            activity_limit:0,
            activity:Vec::new(),
            pending_auto:auto.enabled&&auto.startup,auto,tray,paused:Arc::new(AtomicBool::new(false)),hidden,quitting:false,closed:HashMap::new(),automated:false,
            lang: detect_lang(),
            tab: Tab::Games,
            filter: FilterMode::All,
            sort: SortMode::Smart,
            refreshing: false,
            active_sync_id: None,
            sync_queue: VecDeque::new(),
            status_line: String::new(),
            search: String::new(),
            manifest,
            auth: None,
            games: Vec::new(),
            cloud: None,
            auth_cancel: None,
            opened_auth_url: None,
            add_dialog: None,
            files_dialog: None,
            rename_dialog: None,
            delete_confirm: None,
            sync_confirm: None,
            running_warn: None,
            config_restore_confirm: None,
            cloud_configs: None,
            config_busy: false,
            running_games: HashMap::new(),
            last_proc_scan: Instant::now() - TRAY_INTERVAL,
            proc_scan_in_flight: false,
            cover_paths: HashMap::new(),
            cover_textures: HashMap::new(),
            app_icon_tex,
            refreshing_cover_ids: HashSet::new(),
            fetching_covers: false,
            cancel_covers: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
        };
        app.trigger_refresh(false);
        app
    }

    fn es(&self) -> bool {
        self.lang == Lang::Es
    }

    fn tr<'a>(&self, es_text: &'a str, en_text: &'a str) -> &'a str {
        if self.es() {
            es_text
        } else {
            en_text
        }
    }

    fn is_queued(&self, game_id: &str) -> bool {
        self.sync_queue.iter().any(|j| j.game.game_id == game_id)
    }

    fn sort_games_smart(&mut self) {
        let dir_rank = |d: SyncDirection| -> u8 {
            match d {
                SyncDirection::Upload | SyncDirection::Download => 0,
                SyncDirection::UpToDate => 1,
                SyncDirection::Unverified | SyncDirection::Conflict => 0,
                SyncDirection::NoSaveFound => 2,
            }
        };
        self.games.sort_by(|a, b| {
            a.is_hidden
                .cmp(&b.is_hidden)
                .then_with(|| b.is_favorite.cmp(&a.is_favorite))
                .then_with(|| dir_rank(a.planned_direction).cmp(&dir_rank(b.planned_direction)))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }

    fn trigger_refresh(&mut self, fetch_cloud: bool) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.status_line = self
            .tr("Escaneando juegos y OneDrive...", "Scanning games & OneDrive...")
            .to_owned();
        let tx = self.tx.clone();
        let background=self.hidden;
        let compare=self.pending_auto;
        let manifest = Arc::clone(&self.manifest);
        thread::spawn(move || {
            let res = (|| -> Result<WorkerEvent, String> {
                let paths = AppPaths::discover().map_err(|e| e.to_string())?;
                let drive = OneDriveClient::new(&paths).map_err(|e| e.to_string())?;
                let auth = AuthState {
                    connected: drive.connected(),
                    rclone_available: drive.rclone_available(),
                    auth_in_progress: paths.auth_url_path.is_file(),
                    auth_url: fs::read_to_string(&paths.auth_url_path).ok(),
                    auth_error: fs::read_to_string(&paths.auth_error_path).ok(),
                    device_name: paths.device_name(),
                    backups_dir: paths.backups_dir.to_string_lossy().to_string(),
                    custom_backups_dir: paths.custom_backups_dir().unwrap_or(None),
                    game_roots: paths.game_roots().unwrap_or_default(),
                    favorites: paths.favorites().unwrap_or_default(),
                    hidden_games: paths.hidden_games().unwrap_or_default(),
                };
                let steam = SteamEnvironment::discover();
                let games = if background{savesync_core::discovery::background_games(&paths,&manifest,&steam,&drive,compare)}else{scan_games(&paths, &manifest, &steam, &drive)}
                    .map_err(|e| e.to_string())?;
                let cloud = if fetch_cloud && drive.connected() {
                    drive.cloud_storage_info().ok()
                } else {
                    None
                };
                Ok(WorkerEvent::Refreshed { auth, games, cloud })
            })();
            match res {
                Ok(ev) => {
                    let _ = tx.send(ev);
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::Error(e));
                }
            }
        });
    }

    fn enqueue_sync_job(&mut self, game: GameRecord, kind: SyncJobKind) {
        if self.active_sync_id.as_deref() == Some(&game.game_id) || self.is_queued(&game.game_id) {
            return;
        }
        self.sync_queue.push_back(SyncJob { game, kind });
        if self.active_sync_id.is_some() {
            self.status_line = format!(
                "{} ({})",
                self.tr("En cola de sincronización", "Queued for sync"),
                self.sync_queue.len()
            );
        }
        self.start_next_sync_if_idle();
    }

    fn guarded_enqueue_sync_job(&mut self, game: GameRecord, kind: SyncJobKind) {
        let overwrites_local = match &kind {
            SyncJobKind::Automatic(_) | SyncJobKind::Restore | SyncJobKind::Sync(SyncMode::ForceDownload) => true,
            SyncJobKind::Sync(SyncMode::Auto) => game.planned_direction == SyncDirection::Download,
            SyncJobKind::Sync(SyncMode::ForceUpload) => false,
        };
        if overwrites_local {
            let fresh = detect_running_games_now(std::slice::from_ref(&game));
            if let Some(exe_name) = fresh
                .get(&game.game_id)
                .cloned()
                .or_else(|| self.running_games.get(&game.game_id).cloned())
            {
                self.running_games.insert(game.game_id.clone(), exe_name.clone());
                self.running_warn = Some(RunningWarnModal {
                    job: SyncJob { game, kind },
                    exe_name,
                });
                return;
            }
        }
        self.enqueue_sync_job(game, kind);
    }

    fn save_preferences(&mut self,old:Preferences){
        let result=AppPaths::discover().and_then(|paths|{
            if self.auto.login!=old.login{tray::login(self.auto.login)?;}
            self.auto.save(&paths)
        });
        if let Err(e)=result{
            if self.auto.login!=old.login{let _=tray::login(old.login);}
            self.status_line=e.to_string();self.auto=old;
        }
    }

    fn auto_queue(&mut self,game:GameRecord,exit:bool){
        if self.paused.load(Ordering::Relaxed)||!self.auto.eligible(&game)||self.running_games.contains_key(&game.game_id)||self.is_queued(&game.game_id)||self.active_sync_id.as_ref()==Some(&game.game_id){return}
        if !exit&&!savesync_core::automatic::allowed(game.planned_direction,false){
            if self.auto.notify&&game.remote.is_some()&&matches!(game.planned_direction,SyncDirection::Conflict|SyncDirection::Unverified){tray::notify(&format!("{} · {}",game.name,self.tr("Revisar ambas copias","Review both copies")));}
            return
        }
        self.sync_queue.push_back(SyncJob{game,kind:SyncJobKind::Automatic(exit)});
        self.start_next_sync_if_idle();
    }

    fn background(&mut self, ctx: Option<&egui::Context>) {
        use egui::ViewportCommand as V;
        while let Ok(action) = self.tray.rx.try_recv() {
            match action {
                1 => {
                    if self.hidden {
                        self.hidden = false;
                        self.trigger_refresh(false);
                    }
                    if let Some(ctx) = ctx {
                        ctx.send_viewport_cmd(V::Minimized(false));
                        ctx.send_viewport_cmd(V::Focus);
                    }
                }
                2 => {
                    if !self.refreshing {
                        self.pending_auto = self.auto.enabled;
                        self.trigger_refresh(false);
                    }
                }
                3 => {
                    let paused = !self.paused.fetch_xor(true, Ordering::Relaxed);
                    if paused {
                        self.closed.clear();
                        self.sync_queue
                            .retain(|j| !matches!(j.kind, SyncJobKind::Automatic(_)));
                    }
                    tray::notify(if paused {
                        self.tr("En pausa", "Paused")
                    } else {
                        self.tr("Reanudado", "Resumed")
                    });
                }
                4 => {
                    self.quitting = true;
                    if let Some(ctx) = ctx {
                        ctx.send_viewport_cmd(V::Close);
                    }
                    return;
                }
                _ => {}
            }
        }
        // Let eframe destroy its window and OpenGL context on close.
        if self.tray.available
            && self.auto.tray
            && ctx.is_some_and(|c| c.input(|i| i.viewport().close_requested()))
        {
            self.hidden = true;
        }

        let watch = self.auto.enabled && self.auto.exit && !self.paused.load(Ordering::Relaxed);
        tray::WATCH.store(watch, Ordering::Relaxed);
        if !watch {
            self.closed.clear();
        }
        let ready: Vec<_> = self
            .closed
            .iter()
            .filter(|(_, at)| at.elapsed() >= Duration::from_secs(5))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ready {
            self.closed.remove(&id);
            if let Some(game) = self.games.iter().find(|g| g.game_id == id).cloned() {
                self.auto_queue(game, true);
            }
        }
        if !self.closed.is_empty() {
            if let Some(ctx) = ctx {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
    }

    fn trigger_scan_running(&mut self) {
        if self.proc_scan_in_flight || self.games.is_empty() {
            return;
        }
        tray::DIRTY.store(false,Ordering::Relaxed);
        self.proc_scan_in_flight = true;
        self.last_proc_scan = Instant::now();
        let games = self.games.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let map = detect_running_games_now(&games);
            let _ = tx.send(WorkerEvent::RunningGames(map));
        });
    }

    fn trigger_list_cloud_configs(&mut self) {
        if self.config_busy {
            return;
        }
        self.config_busy = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = (|| -> Result<CloudConfigOverview, String> {
                let paths = AppPaths::discover().map_err(|e| e.to_string())?;
                let drive = OneDriveClient::new(&paths).map_err(|e| e.to_string())?;
                drive.list_cloud_configs().map_err(|e| e.to_string())
            })();
            let _ = tx.send(WorkerEvent::CloudConfigsLoaded(res));
        });
    }

    fn trigger_backup_config(&mut self) {
        if self.config_busy {
            return;
        }
        self.config_busy = true;
        self.status_line = self
            .tr("Respaldando configuración en OneDrive...", "Backing up configuration to OneDrive...")
            .to_owned();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = (|| -> Result<DeviceConfigBackup, String> {
                let paths = AppPaths::discover().map_err(|e| e.to_string())?;
                let drive = OneDriveClient::new(&paths).map_err(|e| e.to_string())?;
                drive.backup_config_to_cloud().map_err(|e| e.to_string())
            })();
            let _ = tx.send(WorkerEvent::ConfigBackedUp(res));
        });
    }

    fn trigger_restore_config(&mut self, profile_id: Option<String>, shared_only: bool) {
        if self.config_busy {
            return;
        }
        self.config_busy = true;
        self.status_line = self
            .tr("Restaurando configuración desde OneDrive...", "Restoring configuration from OneDrive...")
            .to_owned();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = (|| -> Result<ConfigRestoreOutcome, String> {
                let paths = AppPaths::discover().map_err(|e| e.to_string())?;
                let drive = OneDriveClient::new(&paths).map_err(|e| e.to_string())?;
                drive
                    .restore_config_from_cloud(profile_id.as_deref(), shared_only)
                    .map_err(|e| e.to_string())
            })();
            let _ = tx.send(WorkerEvent::ConfigRestored(res));
        });
    }

    fn enqueue_batch_sync(&mut self, games: Vec<GameRecord>) {
        let mut added = 0usize;
        for g in games {
            if g.is_hidden || g.save_path.is_none() || (g.local.is_none() && g.remote.is_none()) {
                continue;
            }
            if self.active_sync_id.as_deref() == Some(&g.game_id) || self.is_queued(&g.game_id) {
                continue;
            }
            self.sync_queue.push_back(SyncJob {
                game: g,
                kind: SyncJobKind::Sync(SyncMode::Auto),
            });
            added += 1;
        }
        if added > 0 && self.active_sync_id.is_some() {
            self.status_line = format!(
                "{}: {added}",
                self.tr("Añadidos a la cola", "Added to sync queue")
            );
        }
        self.start_next_sync_if_idle();
    }

    fn start_next_sync_if_idle(&mut self) {
        if self.active_sync_id.is_some() {
            return;
        }
        let Some(job) = self.sync_queue.pop_front() else {
            return;
        };
        let game_id = job.game.game_id.clone();
        self.active_sync_id = Some(game_id.clone());
        self.automated=matches!(job.kind,SyncJobKind::Automatic(_));
        let paused=self.paused.clone();
        self.status_line = match &job.kind {
            SyncJobKind::Automatic(_) | SyncJobKind::Sync(_) => format!("{} {}...", self.tr("Sincronizando", "Syncing"), job.game.name),
            SyncJobKind::Restore => format!("{} {}...", self.tr("Restaurando", "Restoring"), job.game.name),
        };
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = (|| -> Result<SyncOutcome, String> {
                let paths = AppPaths::discover().map_err(|e| e.to_string())?;
                let name=job.game.name.clone();
                savesync_core::activity::track(&paths,&game_id,&name,matches!(job.kind,SyncJobKind::Automatic(_)),matches!(job.kind,SyncJobKind::Restore),||match job.kind {
                    SyncJobKind::Automatic(exit)=>{
                        let drive=OneDriveClient::new(&paths).map_err(|e|e.to_string())?;
                        savesync_core::sync::unattended(&paths,&drive,&job.game,exit,||
                            !tray::SUSPENDED.load(Ordering::Relaxed)&&!paused.load(Ordering::Relaxed)&&detect_running_games_now(std::slice::from_ref(&job.game)).is_empty()
                        ).map_err(|e|e.to_string())
                    }
                    SyncJobKind::Sync(mode) => {
                        let drive = OneDriveClient::new(&paths).map_err(|e| e.to_string())?;
                        let mut rec = job.game;
                        rec.remote = drive.get_remote_manifest(&rec.game_id).map_err(|e| e.to_string())?;
                        sync_single_game(&paths, &drive, &rec, mode).map_err(|e| e.to_string())
                    }
                    SyncJobKind::Restore => {
                        restore_game_backup(&paths, &job.game).map_err(|e| e.to_string())
                    }
                })
            })();
            let _ = tx.send(WorkerEvent::SyncJobDone { game_id, res });
        });
    }

    fn spawn_action<F>(&mut self, refresh_after: bool, f: F)
    where
        F: FnOnce(&AppPaths) -> Result<String, String> + Send + 'static,
    {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = AppPaths::discover()
                .map_err(|e| e.to_string())
                .and_then(|paths| f(&paths));
            let _ = tx.send(WorkerEvent::ActionDone { refresh_after, res });
        });
    }

    fn trigger_delete_backup(&mut self, game_id: String) {
        if let Some(rec) = self.games.iter_mut().find(|g| g.game_id == game_id) {
            rec.backup = None;
        }
        self.spawn_action(false, move |paths| {
            delete_backup(paths, &game_id).map_err(|e| e.to_string())?;
            Ok("Backup eliminado".to_owned())
        });
    }

    fn trigger_delete_cloud(&mut self, game_id: String) {
        if let Some(rec) = self.games.iter_mut().find(|g| g.game_id == game_id) {
            rec.remote = None;
            rec.planned_direction = decide_sync(rec.local.as_ref(), None, SyncMode::Auto);
        }
        if let Some(ref mut c) = self.cloud {
            c.games.retain(|g| g.game_id != game_id);
            c.savesync_used_bytes = c.games.iter().map(|g| g.compressed_bytes).sum();
        }
        self.spawn_action(false, move |paths| {
            let drive = OneDriveClient::new(paths).map_err(|e| e.to_string())?;
            drive.delete_cloud_game(&game_id).map_err(|e| e.to_string())?;
            Ok("Partida eliminada de OneDrive".to_owned())
        });
    }

    fn trigger_set_path(&mut self, game_id: String, dir: PathBuf) {
        self.spawn_action(true, move |paths| {
            paths
                .set_manual_path(&game_id, &dir)
                .map_err(|e| e.to_string())?;
            Ok("Carpeta de guardado actualizada".to_owned())
        });
    }

    fn trigger_clear_path(&mut self, game_id: String) {
        self.spawn_action(true, move |paths| {
            paths.clear_manual_path(&game_id).map_err(|e| e.to_string())?;
            Ok("Ruta automática restaurada".to_owned())
        });
    }

    fn trigger_remove_custom(&mut self, game_id: String) {
        self.games.retain(|g| g.game_id != game_id);
        self.spawn_action(false, move |paths| {
            paths.remove_custom_game(&game_id).map_err(|e| e.to_string())?;
            Ok("Juego quitado".to_owned())
        });
    }

    fn trigger_toggle_favorite(&mut self, game_id: String) {
        let mut pinned_now = false;
        if let Some(rec) = self.games.iter_mut().find(|g| g.game_id == game_id) {
            rec.is_favorite = !rec.is_favorite;
            pinned_now = rec.is_favorite;
        }
        if let Some(ref mut auth) = self.auth {
            if pinned_now {
                if !auth.favorites.contains(&game_id) {
                    auth.favorites.push(game_id.clone());
                }
            } else {
                auth.favorites.retain(|id| id != &game_id);
            }
        }
        self.sort_games_smart();
        self.status_line = if pinned_now {
            self.tr("Fijado en favoritos ★", "Pinned to Favorites ★").to_owned()
        } else {
            self.tr("Quitado de favoritos", "Removed from Favorites").to_owned()
        };
        self.spawn_action(false, move |paths| {
            paths.toggle_favorite(&game_id).map_err(|e| e.to_string())?;
            Ok(String::new())
        });
    }

    fn trigger_set_hidden(&mut self, game_id: String, hidden: bool) {
        if let Some(rec) = self.games.iter_mut().find(|g| g.game_id == game_id) {
            rec.is_hidden = hidden;
        }
        self.sort_games_smart();
        self.status_line = if hidden {
            self.tr("Juego ocultado", "Game hidden").to_owned()
        } else {
            self.tr("Juego restaurado a la lista", "Game restored").to_owned()
        };
        self.spawn_action(false, move |paths| {
            paths.set_hidden(&game_id, hidden).map_err(|e| e.to_string())?;
            Ok(String::new())
        });
    }

    fn trigger_rename_game(&mut self, game_id: String, new_name: String, refresh_cover: bool) {
        let trimmed = new_name.trim().to_owned();
        if trimmed.is_empty() {
            // Restore original name via light refresh after clearing config override
            self.spawn_action(true, move |paths| {
                paths.set_custom_name(&game_id, "").map_err(|e| e.to_string())?;
                Ok("Nombre original restaurado".to_owned())
            });
            return;
        }

        let mut updated_rec: Option<GameRecord> = None;
        if let Some(rec) = self.games.iter_mut().find(|g| g.game_id == game_id) {
            rec.name = trimmed.clone();
            rec.alt_name = None;
            rec.has_custom_name = true;
            updated_rec = Some(rec.clone());
        }
        self.sort_games_smart();
        self.status_line = format!("{}: {trimmed}", self.tr("Renombrado", "Renamed"));

        if refresh_cover {
            if let Some(rec) = updated_rec {
                self.refreshing_cover_ids.insert(game_id.clone());
                self.status_line = format!("{} {}...", self.tr("Buscando portada:", "Fetching cover:"), trimmed);
                let tx = self.tx.clone();
                thread::spawn(move || {
                    let found = (|| -> Option<PathBuf> {
                        let paths = AppPaths::discover().ok()?;
                        paths.set_custom_name(&game_id, &trimmed).ok()?;
                        let client = build_http_client().ok()?;
                        let steam = SteamEnvironment::discover();
                        refresh_single_cover(&client, &paths, &steam, &rec)
                    })();
                    let _ = tx.send(WorkerEvent::SingleCoverDone {
                        game_id,
                        name: trimmed,
                        path: found,
                    });
                });
                return;
            }
        }

        self.spawn_action(false, move |paths| {
            paths.set_custom_name(&game_id, &trimmed).map_err(|e| e.to_string())?;
            Ok(String::new())
        });
    }

    fn trigger_set_backups_dir(&mut self, dir: PathBuf) {
        self.spawn_action(true, move |paths| {
            paths.set_backups_dir(&dir).map_err(|e| e.to_string())?;
            Ok("Carpeta de backups actualizada".to_owned())
        });
    }

    fn trigger_clear_backups_dir(&mut self) {
        self.spawn_action(true, move |paths| {
            paths.clear_backups_dir().map_err(|e| e.to_string())?;
            Ok("Carpeta de backups predeterminada restaurada".to_owned())
        });
    }

    fn trigger_add_custom(&mut self, mut entry: CustomGameEntry) {
        let manifest = Arc::clone(&self.manifest);
        self.spawn_action(true, move |paths| {
            if let Some((Some(appid), _)) =
                manifest.lookup_with_steam_id(entry.steam_app_id, &entry.name)
            {
                if entry.steam_app_id.is_none() {
                    entry.steam_app_id = Some(appid);
                }
                if entry.game_id.starts_with("custom_") {
                    entry.game_id = format!("steam_{appid}");
                }
            }
            paths
                .add_or_update_custom_game(entry)
                .map_err(|e| e.to_string())?;
            Ok("Juego añadido".to_owned())
        });
    }

    fn trigger_add_game_root(&mut self, dir: PathBuf) {
        self.spawn_action(true, move |paths| {
            paths.add_game_root(&dir).map_err(|e| e.to_string())?;
            Ok("Carpeta añadida".to_owned())
        });
    }

    fn trigger_remove_game_root(&mut self, dir: String) {
        self.spawn_action(true, move |paths| {
            paths.remove_game_root(&dir).map_err(|e| e.to_string())?;
            Ok("Carpeta quitada".to_owned())
        });
    }

    fn trigger_refresh_cover(&mut self, rec: GameRecord) {
        if self.refreshing_cover_ids.contains(&rec.game_id) {
            return;
        }
        self.refreshing_cover_ids.insert(rec.game_id.clone());
        self.status_line = format!("{} {}...", self.tr("Buscando portada:", "Fetching cover:"), rec.name);
        let tx = self.tx.clone();
        thread::spawn(move || {
            let found = (|| {
                let paths = AppPaths::discover().ok()?;
                let client = build_http_client().ok()?;
                let steam = SteamEnvironment::discover();
                refresh_single_cover(&client, &paths, &steam, &rec)
            })();
            let _ = tx.send(WorkerEvent::SingleCoverDone {
                game_id: rec.game_id,
                name: rec.name,
                path: found,
            });
        });
    }

    fn trigger_fetch_covers(&mut self, games: Vec<GameRecord>) {
        if self.fetching_covers {
            return;
        }
        let missing: Vec<GameRecord> = games
            .into_iter()
            .filter(|g| !g.is_hidden && g.cover_path.is_none() && !self.cover_paths.contains_key(&g.game_id))
            .take(30)
            .collect();
        if missing.is_empty() {
            return;
        }
        self.fetching_covers = true;
        self.cancel_covers = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_covers.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            if let (Ok(paths), Ok(client)) = (AppPaths::discover(), build_http_client()) {
                let steam = SteamEnvironment::discover();
                for rec in missing {
                    if cancel.load(Ordering::Relaxed) {break;}
                    let found = ensure_cover_cached(&client, &paths, &steam, &rec, false);
                    if found.is_some() {
                        let _ = tx.send(WorkerEvent::CoverReady {
                            game_id: rec.game_id,
                            path: found,
                        });
                    }
                }
            }
            let _ = tx.send(WorkerEvent::CoversDone);
        });
    }

    fn trigger_auth(&mut self) {
        if self.auth_cancel.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.auth_cancel = Some(cancel.clone());
        self.opened_auth_url = None;
        self.status_line = self
            .tr(
                "Esperando inicio de sesión de Microsoft OneDrive...",
                "Waiting for Microsoft OneDrive sign-in...",
            )
            .to_owned();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = (|| -> Result<bool, String> {
                let paths = AppPaths::discover().map_err(|e| e.to_string())?;
                let drive = OneDriveClient::new(&paths).map_err(|e| e.to_string())?;
                drive.authorize(Some(&cancel)).map_err(|e| e.to_string())
            })();
            let _ = tx.send(WorkerEvent::AuthFinished(res));
        });
    }

    fn trigger_disconnect(&mut self) {
        self.cloud = None;
        self.cloud_configs = None;
        self.spawn_action(true, |paths| {
            let drive = OneDriveClient::new(paths).map_err(|e| e.to_string())?;
            drive.disconnect().map_err(|e| e.to_string())?;
            Ok("OneDrive desconectado".to_owned())
        });
    }

    fn cover_texture(&mut self, ctx: &egui::Context, game_id: &str) -> Option<egui::TextureId> {
        if let Some(tex) = self.cover_textures.get(game_id) {
            return Some(tex.id());
        }
        let path = self.cover_paths.get(game_id)?.clone();
        let bytes = fs::read(&path).ok()?;
        let img = image::load_from_memory(&bytes).ok()?;
        let thumb = img.thumbnail(96, 136).to_rgba8();
        let size = [thumb.width() as usize, thumb.height() as usize];
        let color_img = egui::ColorImage::from_rgba_unmultiplied(size, thumb.as_raw());
        let handle = ctx.load_texture(format!("cover_{game_id}"), color_img, egui::TextureOptions::LINEAR);
        let id = handle.id();
        self.cover_textures.insert(game_id.to_owned(), handle);
        Some(id)
    }

    fn poll_worker(&mut self) {
        if self.auth_cancel.is_some() {
            if let Ok(paths) = AppPaths::discover() {
                if let Ok(url) = fs::read_to_string(&paths.auth_url_path) {
                    let clean = url.trim().to_owned();
                    if !clean.is_empty() && self.opened_auth_url.as_deref() != Some(&clean) {
                        self.opened_auth_url = Some(clean.clone());
                        let _ = open::that(&clean);
                    }
                }
            }
        }

        let mut need_refresh_cloud = None;
        let mut need_covers_for: Option<Vec<GameRecord>> = None;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                WorkerEvent::Refreshed { auth, games, cloud } => {
                    self.refreshing = false;
                    self.auth = Some(auth);
                    for rec in &games {
                        if let Some(ref cp) = rec.cover_path {
                            let pb = PathBuf::from(cp);
                            if pb.is_file() {
                                self.cover_paths.entry(rec.game_id.clone()).or_insert(pb);
                            }
                        }
                    }
                    if !self.hidden{need_covers_for = Some(games.clone());}
                    self.games = games;
                    if std::mem::take(&mut self.pending_auto)&&self.auth.as_ref().is_some_and(|a|a.connected){
                        for game in self.games.clone(){self.auto_queue(game,false);}
                    }
                    if cloud.is_some() {
                        self.cloud = cloud;
                    }
                    let visible = self.games.iter().filter(|g| !g.is_hidden).count();
                    self.status_line = format!("{}: {visible}", self.tr("Juegos listos", "Games ready"));
                    self.last_proc_scan = Instant::now() - TRAY_INTERVAL;
                }
                WorkerEvent::SyncJobDone { game_id, res } => {
                    if self.activity_limit>0{
                        if let Ok(p)=AppPaths::discover(){self.activity=savesync_core::activity::recent(&p);}
                    }
                    self.active_sync_id = None;
                    if self.automated&&self.auto.notify{
                        match &res{
                            Ok(o) if o.direction!=SyncDirection::UpToDate=>tray::notify(&format!("{} · {}",o.name,o.message)),
                            Err(e) if e!="No save"&&e!="Unchanged"=>tray::notify(e),
                            _=>{}
                        }
                    }
                    if self.automated&&matches!(&res,Err(e) if e=="Unchanged"||e=="No save"){
                        self.status_line.clear();self.start_next_sync_if_idle();continue;
                    }
                    match res {
                        Ok(out) => {
                            if let Some(rec) = self.games.iter_mut().find(|g| g.game_id == game_id) {
                                rec.local = out.local.clone();
                                rec.remote = out.remote.clone();
                                rec.backup = out.backup.clone();
                                rec.planned_direction = out.next_direction;
                            }
                            self.sort_games_smart();
                            self.status_line = format!("{}: {}", out.name, out.message);
                        }
                        Err(e) => self.status_line = e,
                    }
                    self.start_next_sync_if_idle();
                }
                WorkerEvent::AuthFinished(res) => {
                    self.auth_cancel = None;
                    self.opened_auth_url = None;
                    match res {
                        Ok(_) => {
                            self.status_line = self
                                .tr("OneDrive conectado", "OneDrive connected")
                                .to_owned();
                            need_refresh_cloud = Some(true);
                        }
                        Err(e) => self.status_line = e,
                    }
                }
                WorkerEvent::Files(dialog) => self.files_dialog = Some(dialog),
                WorkerEvent::ActionDone { refresh_after, res } => {
                    match res {
                        Ok(msg) => {
                            if !msg.is_empty() {
                                self.status_line = msg;
                            }
                            if refresh_after {
                                need_refresh_cloud = Some(self.tab == Tab::Cloud);
                            }
                        }
                        Err(e) => {
                            self.status_line = e;
                            need_refresh_cloud = Some(false);
                        }
                    }
                }
                WorkerEvent::CoverReady { game_id, path } => {
                    self.cover_textures.remove(&game_id);
                    if let Some(p) = path {
                        self.cover_paths.insert(game_id, p);
                    } else {
                        self.cover_paths.remove(&game_id);
                    }
                }
                WorkerEvent::SingleCoverDone { game_id, name, path } => {
                    self.refreshing_cover_ids.remove(&game_id);
                    self.cover_textures.remove(&game_id);
                    if let Some(p) = path {
                        self.cover_paths.insert(game_id, p);
                        self.status_line = format!("{}: {name}", self.tr("Portada actualizada", "Cover updated"));
                    } else {
                        self.cover_paths.remove(&game_id);
                        self.status_line = format!("{}: {name}", self.tr("Sin portada disponible", "No cover found"));
                    }
                }
                WorkerEvent::CoversDone => {
                    self.fetching_covers = false;
                }
                WorkerEvent::RunningGames(map) => {
                    self.proc_scan_in_flight = false;
                    if self.auto.enabled&&self.auto.exit{
                        for id in self.running_games.keys(){
                            if !map.contains_key(id){self.closed.insert(id.clone(),Instant::now());}
                        }
                        self.closed.retain(|id,_|!map.contains_key(id));
                    }
                    self.running_games = map;
                }
                WorkerEvent::CloudConfigsLoaded(res) => {
                    self.config_busy = false;
                    match res {
                        Ok(ov) => self.cloud_configs = Some(ov),
                        Err(e) => self.status_line = e,
                    }
                }
                WorkerEvent::ConfigBackedUp(res) => {
                    self.config_busy = false;
                    match res {
                        Ok(prof) => {
                            self.status_line = format!(
                                "{} ({})",
                                self.tr("Configuración respaldada", "Config backed up"),
                                prof.device_name
                            );
                            self.trigger_list_cloud_configs();
                        }
                        Err(e) => self.status_line = e,
                    }
                }
                WorkerEvent::ConfigRestored(res) => {
                    self.config_busy = false;
                    match res {
                        Ok(out) => {
                            self.status_line = out.message;
                            need_refresh_cloud = Some(false);
                        }
                        Err(e) => self.status_line = e,
                    }
                }
                WorkerEvent::Error(e) => {
                    self.pending_auto=false;
                    self.refreshing = false;
                    self.status_line = e;
                }
            }
        }
        if let Some(games_list) = need_covers_for {
            self.trigger_fetch_covers(games_list);
        }
        if let Some(cloud) = need_refresh_cloud {
            self.trigger_refresh(cloud);
        }
    }
}

fn fmt_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let v = b as f64;
    if v >= GB {
        format!("{:.2} GB", v / GB)
    } else if v >= MB {
        format!("{:.1} MB", v / MB)
    } else if v >= KB {
        format!("{:.0} KB", v / KB)
    } else {
        format!("{b} B")
    }
}

fn fmt_age(ms: u64, es: bool) -> String {
    if ms == 0 {
        return "—".to_owned();
    }
    let now = savesync_core::config::now_utc_ms();
    let diff_s = now.saturating_sub(ms) / 1000;
    if diff_s < 60 {
        return if es { "ahora".into() } else { "now".into() };
    }
    if diff_s < 3600 {
        return format!("{}m", diff_s / 60);
    }
    if diff_s < 86_400 {
        return format!("{}h", diff_s / 3600);
    }
    format!("{}d", diff_s / 86_400)
}

fn draw_two_tone_quota(ui: &mut egui::Ui, used: u64, savesync: u64, total: u64) {
    let desired = Vec2::new(ui.available_width(), 7.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(4.0), Color32::from_rgb(30, 41, 59));
    if total == 0 {
        return;
    }
    let ss_clamped = savesync.min(used).min(total);
    let used_clamped = used.min(total);
    let used_w = rect.width() * (used_clamped as f32 / total as f32).clamp(0.0, 1.0);
    let ss_w = rect.width() * (ss_clamped as f32 / total as f32).clamp(0.0, 1.0);
    if used_w > 0.5 {
        let r_other = egui::Rect::from_min_size(rect.min, Vec2::new(used_w.max(3.0), rect.height()));
        painter.rect_filled(r_other, Rounding::same(4.0), Color32::from_rgb(71, 85, 105));
    }
    if ss_w > 0.5 {
        let r_ss = egui::Rect::from_min_size(rect.min, Vec2::new(ss_w.max(4.0), rect.height()));
        painter.rect_filled(r_ss, Rounding::same(4.0), ACCENT);
    }
}

fn apply_modern_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = BG_DARK;
    style.visuals.window_fill = Color32::from_rgb(17, 24, 36);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, CARD_BORDER);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(24, 33, 49);
    style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(33, 46, 68);
    style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(41, 58, 84);
    style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(56, 189, 248, 52);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    ctx.set_style(style);
}

const TRAY_INTERVAL: Duration = Duration::from_secs(60);

impl SaveSyncApp {
    fn tick(&mut self, ctx: Option<&egui::Context>) -> Option<Duration> {
        self.background(ctx);
        if self.quitting {
            return None;
        }
        self.poll_worker();
        let watch = tray::WATCH.load(Ordering::Relaxed);
        let interval = if self.hidden {
            TRAY_INTERVAL
        } else {
            Duration::from_secs(3)
        };
        if !self.games.is_empty()
            && !self.proc_scan_in_flight
            && (!self.hidden || watch)
            && (self.last_proc_scan.elapsed() >= interval
                || (watch
                    && self.last_proc_scan.elapsed() >= Duration::from_secs(1)
                    && tray::DIRTY.load(Ordering::Relaxed)))
        {
            self.trigger_scan_running();
        }
        if self.refreshing
            || self.active_sync_id.is_some()
            || self.auth_cancel.is_some()
            || self.fetching_covers
            || self.config_busy
            || !self.refreshing_cover_ids.is_empty()
        {
            Some(Duration::from_millis(if self.hidden { 350 } else { 120 }))
        } else if self.proc_scan_in_flight {
            Some(Duration::from_millis(250))
        } else if !self.closed.is_empty() {
            Some(Duration::from_millis(500))
        } else if !self.games.is_empty() && (!self.hidden || watch) {
            Some(interval.saturating_sub(self.last_proc_scan.elapsed()))
        } else {
            None
        }
    }

    fn draw(&mut self,ctx:&egui::Context){
        if let Some(delay)=self.tick(Some(ctx)){ctx.request_repaint_after(delay);}
        if self.hidden||self.quitting{return;}
        apply_modern_theme(ctx);

        let connected = self.auth.as_ref().is_some_and(|a| a.connected);
        let visible_count = self.games.iter().filter(|g| !g.is_hidden).count();
        let root_count = self.auth.as_ref().map_or(0, |a| a.game_roots.len());

        egui::SidePanel::left("sidebar")
            .exact_width(196.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(SIDEBAR_BG)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(28, 38, 56)))
                    .inner_margin(egui::Margin::symmetric(14.0, 14.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.app_icon_tex {
                        ui.add(egui::Image::new(egui::load::SizedTexture::new(
                            tex.id(),
                            Vec2::splat(34.0),
                        )));
                    }
                    ui.label(RichText::new("SaveSync").size(20.5).strong().color(ACCENT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lang_btn = if self.es() { "ES" } else { "EN" };
                        if ui.small_button(lang_btn).clicked() {
                            self.lang = if self.es() { Lang::En } else { Lang::Es };
                        }
                    });
                });
                ui.horizontal(|ui| {
                    let badge = if connected {
                        RichText::new(self.tr("● OneDrive conectado", "● OneDrive linked"))
                            .size(11.0)
                            .color(Color32::from_rgb(74, 222, 128))
                    } else {
                        RichText::new(self.tr("○ Sin vincular", "○ Not linked"))
                            .size(11.0)
                            .color(Color32::from_rgb(251, 191, 36))
                    };
                    ui.label(badge);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(16.0);

                let nav_items = [
                    (
                        Tab::Games,
                        format!("{} ({visible_count})", self.tr("Juegos", "Games")),
                    ),
                    (Tab::Cloud, self.tr("Nube", "Cloud").to_owned()),
                    (
                        Tab::Folders,
                        if root_count > 0 {
                            format!("{} ({root_count})", self.tr("Carpetas", "Folders"))
                        } else {
                            self.tr("Carpetas", "Folders").to_owned()
                        },
                    ),
                    (Tab::Account, self.tr("Cuenta", "Account").to_owned()),
                ];

                for (t, label) in nav_items {
                    let active = self.tab == t;
                    let fill = if active {
                        Color32::from_rgba_unmultiplied(56, 189, 248, 36)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let txt_color = if active { Color32::WHITE } else { TEXT_MUTED };
                    let btn = egui::Button::new(RichText::new(label).size(13.5).strong().color(txt_color))
                        .fill(fill)
                        .rounding(Rounding::same(7.0))
                        .min_size(Vec2::new(ui.available_width(), 32.0));
                    if ui.add(btn).clicked() {
                        self.tab = t;
                        if t == Tab::Cloud && connected && self.cloud.is_none() {
                            self.trigger_refresh(true);
                        }
                        if t == Tab::Account && connected && self.cloud_configs.is_none() {
                            self.trigger_list_cloud_configs();
                        }
                    }
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.horizontal(|ui| {
                        if self.refreshing
                            || self.active_sync_id.is_some()
                            || self.config_busy
                            || !self.refreshing_cover_ids.is_empty()
                        {
                            ui.spinner();
                        }
                        ui.add(egui::Label::new(
                            RichText::new(&self.status_line).size(11.0).color(TEXT_MUTED),
                        ).wrap()).on_hover_text(&self.status_line);
                    });
                    if let Some(ref info) = self.cloud {
                        if let Some(total) = info.total_bytes.filter(|&t| t > 0) {
                            ui.add_space(6.0);
                            draw_two_tone_quota(ui, info.used_bytes.unwrap_or(0), info.savesync_used_bytes, total);
                            ui.label(
                                RichText::new(format!("SaveSync: {}", fmt_bytes(info.savesync_used_bytes)))
                                    .size(10.5)
                                    .color(TEXT_MUTED),
                            );
                        }
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_DARK).inner_margin(egui::Margin::same(16.0)))
            .show(ctx, |ui| match self.tab {
                Tab::Games => self.draw_games_tab(ui),
                Tab::Cloud => self.draw_cloud_tab(ui),
                Tab::Folders => self.draw_folders_tab(ui),
                Tab::Account => self.draw_account_tab(ui),
            });

        // Add Custom Game Modal
        if let Some(mut dlg) = self.add_dialog.take() {
            let mut keep = true;
            let mut submit = false;
            let title_str = self.tr("Añadir juego", "Add Game").to_owned();
            let name_lbl = self.tr("Nombre del juego:", "Game name:").to_owned();
            let id_lbl = self
                .tr(
                    "ID compartido (opcional, mismo en PC y Deck):",
                    "Shared Cloud ID (optional, same on PC & Deck):",
                )
                .to_owned();
            let folder_lbl = self.tr("Carpeta de partidas (opcional):", "Save folder (optional):").to_owned();
            let browse_lbl = self.tr("Elegir carpeta...", "Browse...").to_owned();
            let save_lbl = self.tr("Guardar", "Save").to_owned();
            let cancel_lbl = self.tr("Cancelar", "Cancel").to_owned();

            egui::Window::new(title_str)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(&name_lbl);
                    ui.text_edit_singleline(&mut dlg.name);
                    ui.add_space(4.0);
                    ui.label(&id_lbl);
                    let hint = sanitize_custom_game_id(&dlg.name);
                    ui.add(egui::TextEdit::singleline(&mut dlg.cloud_id).hint_text(hint));
                    ui.add_space(4.0);
                    ui.label(&folder_lbl);
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut dlg.save_path);
                        if ui.button(&browse_lbl).clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                dlg.save_path = p.to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(self.tr(
                            "Si dejas la carpeta vacía, intentaremos detectarla por nombre o podrás elegirla después.",
                            "If left blank, SaveSync will try auto-detection or you can pick it later.",
                        ))
                        .size(11.0)
                        .color(TEXT_MUTED),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let valid = !dlg.name.trim().is_empty()
                            && (dlg.save_path.trim().is_empty() || PathBuf::from(dlg.save_path.trim()).is_dir());
                        if ui.add_enabled(valid, egui::Button::new(&save_lbl)).clicked() {
                            submit = true;
                            keep = false;
                        }
                        if ui.button(&cancel_lbl).clicked() {
                            keep = false;
                        }
                    });
                });
            if submit {
                let raw_id = if dlg.cloud_id.trim().is_empty() {
                    sanitize_custom_game_id(&dlg.name)
                } else {
                    dlg.cloud_id.trim().to_owned()
                };
                if validate_game_id(&raw_id).is_ok() {
                    self.trigger_add_custom(CustomGameEntry {
                        game_id: raw_id,
                        name: dlg.name.trim().to_owned(),
                        save_path: dlg.save_path.trim().to_owned(),
                        steam_app_id: None,
                    });
                } else {
                    self.status_line = self
                        .tr(
                            "ID inválido (usa letras, números, _ o -)",
                            "Invalid ID (use letters, digits, _ or -)",
                        )
                        .to_owned();
                }
            } else if keep {
                self.add_dialog = Some(dlg);
            }
        }

        // Rename Game Modal
        if let Some(mut dialog) = self.files_dialog.take() {
            let mut open = true;
            let mut apply = false;
            let mut cancel = false;
            egui::Window::new(format!("{} · {}", self.tr("Archivos a sincronizar", "Files to sync"), dialog.name))
                .open(&mut open).default_width(480.0).collapsible(false).show(ctx, |ui| {
                    ui.checkbox(&mut dialog.all, self.tr("Carpeta completa, incluidos archivos nuevos", "Entire folder, including new files"));
                    ui.label(self.tr("En modo manual, solo se sincronizan los archivos marcados. Marcá también las ranuras nuevas. Los demás archivos quedan en este equipo.", "Manual mode syncs only checked files. Select new slots too. Other files stay on this device."));
                    ui.add_enabled_ui(!dialog.all, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button(self.tr("Marcar todos", "Select all")).clicked() { dialog.selected = dialog.files.clone(); }
                            if ui.button(self.tr("Desmarcar todos", "Clear all")).clicked() { dialog.selected.clear(); }
                            ui.label(format!("{} / {}", dialog.selected.len(), dialog.files.len()));
                        });
                        egui::ScrollArea::vertical().max_height(310.0).show(ui, |ui| {
                            for name in &dialog.files {
                                let mut checked = dialog.selected.contains(name);
                                if ui.checkbox(&mut checked, name.as_str()).changed() {
                                    if checked { dialog.selected.insert(name.clone()); } else { dialog.selected.remove(name); }
                                }
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        apply = ui.add_enabled(dialog.all || !dialog.selected.is_empty(), egui::Button::new(self.tr("Guardar", "Save"))).clicked();
                        cancel = ui.button(self.tr("Cancelar", "Cancel")).clicked();
                    });
                });
            if apply {
                let message = self.tr("Selección guardada","Selection saved").to_owned();
                self.spawn_action(true, move |paths| {
                    savesync_core::sync::set_selection(paths,&dialog.id,&dialog.dir,(!dialog.all).then_some(dialog.selected)).map_err(|e|e.to_string())?;
                    Ok(message)
                });
            } else if open && !cancel { self.files_dialog = Some(dialog); }
        }

        if let Some(mut rdlg) = self.rename_dialog.take() {
            let mut keep = true;
            let mut action: Option<(String, bool)> = None;
            let title_str = self.tr("Cambiar nombre del juego", "Rename Game").to_owned();
            let hint_str = self
                .tr(
                    "Usa el título oficial (como en Steam/IGDB) para encontrar la portada correcta.",
                    "Use the official game title (as in Steam/IGDB) to fetch the right cover art.",
                )
                .to_owned();
            let save_cov_lbl = self.tr("Guardar y buscar portada", "Save & Fetch Cover").to_owned();
            let save_lbl = self.tr("Guardar", "Save").to_owned();
            let reset_lbl = self.tr("Restaurar original", "Reset").to_owned();
            let cancel_lbl = self.tr("Cancelar", "Cancel").to_owned();

            egui::Window::new(title_str)
                .collapsible(false)
                .resizable(false)
                .default_width(380.0)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(RichText::new(hint_str).size(11.5).color(TEXT_MUTED));
                    ui.add_space(4.0);
                    ui.text_edit_singleline(&mut rdlg.name);
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        let valid = !rdlg.name.trim().is_empty();
                        if ui
                            .add_enabled(valid, egui::Button::new(RichText::new(save_cov_lbl).color(ACCENT).strong()))
                            .clicked()
                        {
                            action = Some((rdlg.name.clone(), true));
                            keep = false;
                        }
                        if ui.add_enabled(valid, egui::Button::new(save_lbl)).clicked() {
                            action = Some((rdlg.name.clone(), false));
                            keep = false;
                        }
                        if rdlg.has_custom_name && ui.button(reset_lbl).clicked() {
                            action = Some((String::new(), false));
                            keep = false;
                        }
                        if ui.button(cancel_lbl).clicked() {
                            keep = false;
                        }
                    });
                });

            if let Some((new_name, fetch_cov)) = action {
                self.trigger_rename_game(rdlg.game_id, new_name, fetch_cov);
            } else if keep {
                self.rename_dialog = Some(rdlg);
            }
        }

        // Sync All / Sync Favorites Confirmation Modal
        if let Some(sum) = self.sync_confirm.take() {
            let mut keep = true;
            let title = if sum.favorites_only {
                self.tr("Sincronizar favoritos ★", "Sync Favorites ★").to_owned()
            } else {
                self.tr("Confirmar sincronización", "Confirm Sync All").to_owned()
            };
            let desc = format!(
                "{}: ↑ {}   ·   {}: ↓ {}   ·   {}: ✓ {}",
                self.tr("Subir", "Upload"),
                sum.upload,
                self.tr("Descargar (hace backup)", "Download (creates backup)"),
                sum.download,
                self.tr("Sin cambios", "Up to date"),
                sum.up_to_date,
            );
            let ok_lbl = self.tr("Sincronizar ahora", "Sync Now").to_owned();
            let cancel_lbl = self.tr("Cancelar", "Cancel").to_owned();
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(desc);
                    if !sum.skipped_running.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{} {}",
                                self.tr(
                                    "Omitidos por estar en ejecución (evita sobrescribir):",
                                    "Skipped while running (overwrite protection):",
                                ),
                                sum.skipped_running.join(", ")
                            ))
                            .size(11.5)
                            .color(Color32::from_rgb(250, 204, 21)),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new(ok_lbl).color(ACCENT).strong()).clicked() {
                            self.enqueue_batch_sync(sum.games.clone());
                            keep = false;
                        }
                        if ui.button(cancel_lbl).clicked() {
                            keep = false;
                        }
                    });
                });
            if keep {
                self.sync_confirm = Some(sum);
            }
        }

        // Delete Cloud Confirmation Modal
        if let Some(conf) = self.delete_confirm.take() {
            let mut keep = true;
            let title = self
                .tr("¿Eliminar partida de la nube?", "Delete cloud save?")
                .to_owned();
            let desc = format!(
                "{} {}",
                conf.game_name,
                self.tr(
                    "(solo se borrará de OneDrive, tu partida local sigue intacta)",
                    "(only deleted from OneDrive, your local save stays intact)",
                )
            );
            let del_lbl = self.tr("Eliminar de OneDrive", "Delete from OneDrive").to_owned();
            let cancel_lbl = self.tr("Cancelar", "Cancel").to_owned();

            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(desc);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(RichText::new(del_lbl).color(Color32::from_rgb(248, 113, 113)))
                            .clicked()
                        {
                            self.trigger_delete_cloud(conf.game_id.clone());
                            keep = false;
                        }
                        if ui.button(cancel_lbl).clicked() {
                            keep = false;
                        }
                    });
                });
            if keep {
                self.delete_confirm = Some(conf);
            }
        }

        // Running Game Overwrite Warning Modal
        if let Some(warn) = self.running_warn.take() {
            let mut keep = true;
            let title = self
                .tr("Juego en ejecución", "Game Currently Running")
                .to_owned();
            let desc = format!(
                "{} ({})\n\n{}",
                warn.job.game.name,
                warn.exe_name,
                self.tr(
                    "Este juego está abierto en Windows. Sobrescribir su partida local puede hacer que pierda cambios al cerrarse. Se recomienda cerrarlo primero.",
                    "This game is currently running in Windows. Overwriting its local save may cause it to be overwritten when the game closes. Closing it first is recommended.",
                )
            );
            let cont_lbl = self.tr("Continuar de todos modos", "Continue Anyway").to_owned();
            let cancel_lbl = self.tr("Cancelar", "Cancel").to_owned();

            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(desc);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new(cancel_lbl).strong()).clicked() {
                            keep = false;
                        }
                        if ui
                            .button(RichText::new(cont_lbl).color(Color32::from_rgb(250, 204, 21)))
                            .clicked()
                        {
                            self.enqueue_sync_job(warn.job.game.clone(), warn.job.kind.clone());
                            keep = false;
                        }
                    });
                });
            if keep {
                self.running_warn = Some(warn);
            }
        }

        // Cloud Config Restore Confirmation Modal
        if let Some(conf) = self.config_restore_confirm.take() {
            let mut keep = true;
            let title = self
                .tr("¿Restaurar configuración desde OneDrive?", "Restore Config from OneDrive?")
                .to_owned();
            let msg = if conf.shared_only {
                self.tr(
                    "Reemplazará tus favoritos, juegos ocultos y nombres personalizados manteniendo todas tus rutas locales intactas.",
                    "Replaces favorites, hidden games and custom names while keeping all your local paths intact.",
                )
            } else if conf.os_mismatch {
                self.tr(
                    "Este respaldo pertenece a SteamOS. Por seguridad solo restaurará favoritos, juegos ocultos y nombres personalizados (sin tocar tus rutas de Windows).",
                    "This backup comes from SteamOS. For safety only favorites, hidden games and custom names will be restored (keeping your Windows paths).",
                )
            } else {
                self.tr(
                    "Solo se restauran favoritos, juegos ocultos y nombres personalizados. Las rutas y los juegos añadidos se conservan en este dispositivo.",
                    "Only favorites, hidden games and custom names are restored. Paths and custom games stay local.",
                )
            };
            let desc = format!("{}\n\n{msg}", conf.label);
            let ok_lbl = self.tr("Restaurar ahora", "Restore Now").to_owned();
            let cancel_lbl = self.tr("Cancelar", "Cancel").to_owned();

            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(desc);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new(ok_lbl).color(ACCENT).strong()).clicked() {
                            self.trigger_restore_config(conf.profile_id.clone(), conf.shared_only);
                            keep = false;
                        }
                        if ui.button(cancel_lbl).clicked() {
                            keep = false;
                        }
                    });
                });
            if keep {
                self.config_restore_confirm = Some(conf);
            }
        }
    }
}

impl SaveSyncApp {
    fn open_batch_confirm(&mut self, favorites_only: bool) {
        let fresh_running = detect_running_games_now(&self.games);
        if !fresh_running.is_empty() || !self.running_games.is_empty() {
            self.running_games = fresh_running;
        }
        let mut list = Vec::new();
        let mut upload = 0usize;
        let mut download = 0usize;
        let mut up_to_date = 0usize;
        let mut skipped_running = Vec::new();
        for g in &self.games {
            if g.is_hidden || g.save_path.is_none() {
                continue;
            }
            if favorites_only && !g.is_favorite {
                continue;
            }
            match g.planned_direction {
                SyncDirection::Upload => {
                    upload += 1;
                    list.push(g.clone());
                }
                SyncDirection::Download => {
                    if self.running_games.contains_key(&g.game_id) {
                        skipped_running.push(g.name.clone());
                    } else {
                        download += 1;
                        list.push(g.clone());
                    }
                }
                SyncDirection::UpToDate => up_to_date += 1,
                _ => {}
            }
        }
        if favorites_only && !self.games.iter().any(|g| !g.is_hidden && g.is_favorite) {
            self.status_line = self
                .tr("No hay favoritos marcados (usa ☆)", "No favorites pinned yet (click ☆)")
                .to_owned();
            return;
        }
        if upload + download == 0 {
            self.status_line = if !skipped_running.is_empty() {
                format!(
                    "{}: {}",
                    self.tr("Omitido por juego en ejecución", "Skipped while game is running"),
                    skipped_running.join(", ")
                )
            } else {
                self.tr("Todo está ya sincronizado", "Everything is already up to date")
                    .to_owned()
            };
            return;
        }
        self.sync_confirm = Some(SyncConfirmModal {
            favorites_only,
            games: list,
            upload,
            download,
            up_to_date,
            skipped_running,
        });
    }

    fn draw_games_tab(&mut self, ui: &mut egui::Ui) {
        let connected = self.auth.as_ref().is_some_and(|a| a.connected);
        let has_roots = self.auth.as_ref().is_some_and(|a| !a.game_roots.is_empty());

        if !connected || !has_roots {
            egui::Frame::none()
                .fill(Color32::from_rgb(17, 27, 43))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(56, 189, 248, 70)))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(self.tr("Primeros pasos", "Quick Setup"))
                            .size(13.5)
                            .strong()
                            .color(ACCENT),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let s1_lbl = if connected {
                            self.tr("✓ 1. OneDrive conectado", "✓ 1. OneDrive linked")
                        } else {
                            self.tr("1. Conectar OneDrive →", "1. Connect OneDrive →")
                        };
                        if ui.add_enabled(!connected, egui::Button::new(s1_lbl)).clicked() {
                            self.tab = Tab::Account;
                        }

                        let s2_lbl = if has_roots {
                            self.tr("✓ 2. Carpetas añadidas", "✓ 2. Game folders added")
                        } else {
                            self.tr("2. Añadir carpeta de juegos no Steam →", "2. Add non-Steam game folder →")
                        };
                        if ui.button(s2_lbl).clicked() {
                            self.tab = Tab::Folders;
                        }
                    });
                });
            ui.add_space(10.0);
        }

        let fav_count = self.games.iter().filter(|g| !g.is_hidden && g.is_favorite).count();
        ui.horizontal(|ui| {
            let sync_all_lbl = self.tr("⟳ Sincronizar todos", "⟳ Sync All");
            if ui
                .add_enabled(connected && !self.refreshing, egui::Button::new(RichText::new(sync_all_lbl).strong()))
                .clicked()
            {
                self.open_batch_confirm(false);
            }
            let sync_fav_lbl = if fav_count > 0 {
                format!("⟳ Sync ★ ({fav_count})")
            } else {
                "⟳ Sync ★".to_owned()
            };
            if ui
                .add_enabled(connected && !self.refreshing, egui::Button::new(RichText::new(sync_fav_lbl).color(Color32::from_rgb(250, 204, 21)).strong()))
                .clicked()
            {
                self.open_batch_confirm(true);
            }
            if ui
                .add_enabled(!self.refreshing, egui::Button::new(self.tr("↻ Actualizar", "↻ Refresh")))
                .clicked()
            {
                if !self.refreshing {self.pending_auto=self.auto.enabled&&self.auto.refresh;}
                self.trigger_refresh(false);
            }
            if ui.button(self.tr("+ Añadir juego", "+ Add Game")).clicked() {
                self.add_dialog = Some(AddCustomDialog {
                    name: String::new(),
                    cloud_id: String::new(),
                    save_path: String::new(),
                });
            }
            let search_hint = self.tr("Buscar juego...", "Search game...");
            ui.add_sized([180.0, 24.0], egui::TextEdit::singleline(&mut self.search).hint_text(search_hint));
        });
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let visible: Vec<&GameRecord> = self.games.iter().filter(|g| !g.is_hidden).collect();
            let pending_cnt = visible
                .iter()
                .filter(|g| matches!(g.planned_direction, SyncDirection::Upload | SyncDirection::Download))
                .count();
            let nopath_cnt = visible.iter().filter(|g| g.save_path.is_none()).count();

            for (mode, lbl) in [
                (FilterMode::All, format!("{} ({})", self.tr("Todos", "All"), visible.len())),
                (FilterMode::Pending, format!("{} ({pending_cnt})", self.tr("Pendientes", "Pending"))),
                (FilterMode::NoPath, format!("{} ({nopath_cnt})", self.tr("Sin ruta", "No folder"))),
            ] {
                if ui.selectable_label(self.filter == mode, lbl).clicked() {
                    self.filter = mode;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let sort_lbl = match self.sort {
                    SortMode::Smart => self.tr("Orden: ★ Inteligente", "Sort: ★ Smart"),
                    SortMode::Alpha => self.tr("Orden: A–Z", "Sort: A–Z"),
                    SortMode::Recent => self.tr("Orden: Recientes", "Sort: Recent"),
                };
                if ui.small_button(sort_lbl).clicked() {
                    self.sort = match self.sort {
                        SortMode::Smart => SortMode::Alpha,
                        SortMode::Alpha => SortMode::Recent,
                        SortMode::Recent => SortMode::Smart,
                    };
                }
            });
        });
        ui.add_space(6.0);

        let needle = self.search.trim().to_ascii_lowercase();
        let mut games: Vec<GameRecord> = self
            .games
            .iter()
            .filter(|g| !g.is_hidden)
            .filter(|g| needle.is_empty() || g.name.to_ascii_lowercase().contains(&needle))
            .filter(|g| match self.filter {
                FilterMode::All => true,
                FilterMode::Pending => matches!(g.planned_direction, SyncDirection::Upload | SyncDirection::Download),
                FilterMode::NoPath => g.save_path.is_none(),
            })
            .cloned()
            .collect();

        match self.sort {
            SortMode::Smart => {}
            SortMode::Alpha => games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortMode::Recent => games.sort_by(|a, b| {
                let am = a.local.as_ref().map_or(0, |l| l.latest_mtime_ms).max(a.remote.as_ref().map_or(0, |r| r.latest_mtime_ms));
                let bm = b.local.as_ref().map_or(0, |l| l.latest_mtime_ms).max(b.remote.as_ref().map_or(0, |r| r.latest_mtime_ms));
                bm.cmp(&am).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }),
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            if games.is_empty() {
                ui.add_space(16.0);
                ui.label(
                    RichText::new(self.tr(
                        "No hay juegos en esta vista.",
                        "No games match this filter.",
                    ))
                    .color(TEXT_MUTED),
                );
                return;
            }

            let ui_ctx = ui.ctx().clone();
            let es = self.es();
            for rec in games {
                let cover_tex = self.cover_texture(&ui_ctx, &rec.game_id);
                let is_syncing = self.active_sync_id.as_deref() == Some(&rec.game_id);
                let is_queued = self.is_queued(&rec.game_id);
                let is_cover_loading = self.refreshing_cover_ids.contains(&rec.game_id);
                let running_exe = self.running_games.get(&rec.game_id).cloned();

                let frame = egui::Frame::none()
                    .fill(CARD_BG)
                    .stroke(Stroke::new(1.0_f32, CARD_BORDER))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 10.0));

                let card_resp = frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let cover_size = Vec2::new(44.0, 60.0);
                        if let Some(tex_id) = cover_tex {
                            ui.add(
                                egui::Image::new(egui::load::SizedTexture::new(tex_id, cover_size))
                                    .rounding(Rounding::same(5.0)),
                            );
                        } else {
                            let (rect, _) = ui.allocate_exact_size(cover_size, egui::Sense::hover());
                            ui.painter().rect_filled(rect, Rounding::same(5.0), Color32::from_rgb(28, 37, 54));
                        }
                        ui.add_space(10.0);

                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let star = if rec.is_favorite { "★" } else { "☆" };
                                let star_col = if rec.is_favorite {
                                    Color32::from_rgb(250, 204, 21)
                                } else {
                                    TEXT_MUTED
                                };
                                if ui
                                    .add(egui::Button::new(RichText::new(star).color(star_col)).frame(false))
                                    .clicked()
                                {
                                    self.trigger_toggle_favorite(rec.game_id.clone());
                                }
                                ui.label(RichText::new(&rec.name).size(14.5).strong());

                                if is_queued {
                                    ui.label(
                                        RichText::new(self.tr("⏳ En cola", "⏳ Queued"))
                                            .size(11.5)
                                            .strong()
                                            .color(Color32::from_rgb(251, 191, 36)),
                                    );
                                } else {
                                    let (dir_txt, dir_col) = match rec.planned_direction {
                                        SyncDirection::UpToDate => (
                                            self.tr("✓ Al día", "✓ Up to date"),
                                            Color32::from_rgb(74, 222, 128),
                                        ),
                                        SyncDirection::Upload => (
                                            self.tr("↑ Subir", "↑ Upload"),
                                            ACCENT,
                                        ),
                                        SyncDirection::Download => (
                                            self.tr("↓ Descargar", "↓ Download"),
                                            Color32::from_rgb(192, 155, 255),
                                        ),
                                        SyncDirection::Conflict => (
                                            self.tr("! Ambas cambiaron", "! Both changed"), Color32::from_rgb(251,146,60),
                                        ),
                                        SyncDirection::Unverified => (
                                            self.tr("? Sin verificar", "? Unverified"), Color32::from_rgb(250,204,21),
                                        ),
                                        SyncDirection::NoSaveFound => (
                                            if rec.save_path.is_some() { self.tr("Sin partida", "No save") } else { self.tr("Sin ruta","No folder") },
                                            TEXT_MUTED,
                                        ),
                                    };
                                    ui.label(RichText::new(dir_txt).size(11.5).strong().color(dir_col));
                                }
                                if let Some(ref exe) = running_exe {
                                    ui.label(
                                        RichText::new(self.tr("● En ejecución", "● Running"))
                                            .size(11.0)
                                            .strong()
                                            .color(Color32::from_rgb(74, 222, 128)),
                                    )
                                    .on_hover_text(exe);
                                }
                                if is_cover_loading {
                                    ui.spinner();
                                }
                            });

                            let local_txt = rec
                                .local
                                .as_ref()
                                .map(|l| format!("PC {} ({})", fmt_bytes(l.total_bytes), fmt_age(l.latest_mtime_ms, es)))
                                .unwrap_or_else(|| "PC —".to_owned());
                            let remote_txt = rec
                                .remote
                                .as_ref()
                                .map(|r| format!("{} ↑ {} · {}", r.device_name, fmt_age(r.uploaded_at_ms, es), fmt_bytes(r.total_bytes)))
                                .unwrap_or_else(|| self.tr("Nube —", "Cloud —").to_owned());
                            let backup_txt = if rec.backup.is_some() { "  ·  Backup ✓" } else { "" };
                            ui.label(
                                RichText::new(format!("{local_txt}  ·  {remote_txt}{backup_txt}"))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.menu_button("•••", |ui| {
                                let this_busy = is_syncing || is_queued;
                                let mut excluded=self.auto.excluded.contains(&rec.game_id);
                                if ui.checkbox(&mut excluded,self.tr("Excluir de sincronización automática","Exclude from auto-sync")).changed(){
                                    let old=self.auto.clone();
                                    if excluded{self.auto.excluded.insert(rec.game_id.clone());}else{self.auto.excluded.remove(&rec.game_id);}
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
                                    let lbl = format!("{} ({})", self.tr("↺ Restaurar backup", "↺ Restore Backup"), fmt_age(b.created_at_ms, es));
                                    if ui
                                        .add_enabled(!this_busy && rec.save_path.is_some(), egui::Button::new(lbl))
                                        .clicked()
                                    {
                                        ui.close_menu();
                                        self.guarded_enqueue_sync_job(rec.clone(), SyncJobKind::Restore);
                                    }
                                    if ui.button(self.tr("🗑 Borrar backup", "🗑 Delete Backup")).clicked() {
                                        ui.close_menu();
                                        self.trigger_delete_backup(rec.game_id.clone());
                                    }
                                }
                                ui.separator();
                                if let Some(ref sp) = rec.save_path {
                                    if ui.add_enabled(!this_busy, egui::Button::new(self.tr("Archivos a sincronizar…", "Files to sync…"))).clicked() {
                                        ui.close_menu();
                                        let tx = self.tx.clone();
                                        let dir = PathBuf::from(sp);
                                        let id = rec.game_id.clone();
                                        let name = rec.name.clone();
                                        thread::spawn(move || {
                                            let result = AppPaths::discover().and_then(|paths| savesync_core::sync::file_choices(&paths,&id,&dir));
                                            let event = match result {
                                                Ok((mut files, selected)) => {
                                                    let all = selected.is_none();
                                                    let selected = selected.unwrap_or_else(||files.clone());
                                                    files.extend(selected.iter().cloned());
                                                    WorkerEvent::Files(FileDialogState { id,name,dir,files,selected,all })
                                                }
                                                Err(e) => WorkerEvent::Error(e.to_string()),
                                            };
                                            let _ = tx.send(event);
                                        });
                                    }
                                    if ui.button(self.tr("📂 Abrir carpeta de partidas", "📂 Open Save Folder")).clicked() {
                                        ui.close_menu();
                                        let _ = open::that(sp);
                                    }
                                }
                                if rec.backup.is_some() {
                                    if let Some(ref auth) = self.auth {
                                        let bdir = PathBuf::from(&auth.backups_dir).join(&rec.game_id);
                                        if ui.button(self.tr("📦 Abrir carpeta de backup", "📦 Open Backup Folder")).clicked() {
                                            ui.close_menu();
                                            let _ = open::that(bdir);
                                        }
                                    }
                                }
                                if ui.button(self.tr("📁 Elegir carpeta manual…", "📁 Choose Folder Manually…")).clicked() {
                                    ui.close_menu();
                                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                        self.trigger_set_path(rec.game_id.clone(), folder);
                                    }
                                }
                                if rec.manual_path.is_some() && rec.source == SaveSourceKind::ManualOverride {
                                    if ui.button(self.tr("↺ Usar ruta automática", "↺ Use Auto Path")).clicked() {
                                        ui.close_menu();
                                        self.trigger_clear_path(rec.game_id.clone());
                                    }
                                }
                                ui.separator();
                                if ui.button(self.tr("✏ Cambiar nombre…", "✏ Rename…")).clicked() {
                                    ui.close_menu();
                                    self.rename_dialog = Some(RenameDialog {
                                        game_id: rec.game_id.clone(),
                                        name: rec.name.clone(),
                                        has_custom_name: rec.has_custom_name,
                                    });
                                }
                                if ui
                                    .add_enabled(!is_cover_loading, egui::Button::new(self.tr("🖼 Actualizar portada", "🖼 Refresh Cover")))
                                    .clicked()
                                {
                                    ui.close_menu();
                                    self.trigger_refresh_cover(rec.clone());
                                }
                                if ui.button(self.tr("👁 Ocultar juego", "👁 Hide Game")).clicked() {
                                    ui.close_menu();
                                    self.trigger_set_hidden(rec.game_id.clone(), true);
                                }
                                if rec.source == SaveSourceKind::CustomGame {
                                    if ui.button(self.tr("✕ Quitar juego añadido", "✕ Remove Custom Game")).clicked() {
                                        ui.close_menu();
                                        self.trigger_remove_custom(rec.game_id.clone());
                                    }
                                }
                            });

                            if is_syncing {
                                ui.spinner();
                            } else if is_queued {
                                ui.add_enabled(false, egui::Button::new(self.tr("En cola", "Queued")));
                            } else if rec.save_path.is_none() {
                                if ui.button(self.tr("Elegir carpeta", "Set Folder")).clicked() {
                                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                        self.trigger_set_path(rec.game_id.clone(), folder);
                                    }
                                }
                            } else {
                                let action = match rec.planned_direction {
                                    SyncDirection::Upload => Some(self.tr("↑ Subir","↑ Upload")),
                                    SyncDirection::Download => Some(self.tr("↓ Descargar","↓ Download")),
                                    _ => None,
                                };
                                if ui
                                    .add_enabled(connected && action.is_some(), egui::Button::new(RichText::new(action.unwrap_or("Sync")).color(ACCENT).strong()))
                                    .clicked()
                                {
                                    self.guarded_enqueue_sync_job(rec.clone(), SyncJobKind::Sync(SyncMode::Auto));
                                }
                            }
                        });
                    });
                });

                let tip = rec
                    .save_path
                    .as_deref()
                    .unwrap_or_else(|| self.tr("Ruta no detectada", "Save path not detected"));
                card_resp.response.on_hover_text(format!("[{}] {}", rec.game_id, tip));
                ui.add_space(6.0);
            }
        });
    }

    fn draw_cloud_tab(&mut self, ui: &mut egui::Ui) {
        let connected = self.auth.as_ref().is_some_and(|a| a.connected);
        if !connected {
            ui.label(self.tr(
                "Conecta tu cuenta de OneDrive desde la pestaña Cuenta.",
                "Connect your OneDrive account from the Account tab.",
            ));
            return;
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.refreshing, egui::Button::new(self.tr("↻ Actualizar nube", "↻ Refresh Cloud")))
                .clicked()
            {
                self.trigger_refresh(true);
            }
        });
        ui.add_space(8.0);

        let Some(info) = self.cloud.clone() else {
            ui.label(self.tr("Pulsa actualizar para consultar OneDrive.", "Press Refresh to inspect OneDrive."));
            return;
        };

        egui::Frame::none()
            .fill(CARD_BG)
            .stroke(Stroke::new(1.0_f32, CARD_BORDER))
            .rounding(Rounding::same(10.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                let total = info.total_bytes.unwrap_or(0);
                let used = info.used_bytes.unwrap_or(0);
                let free = info.free_bytes.unwrap_or(0);
                ui.label(
                    RichText::new(format!(
                        "SaveSync: {}   ·   {}: {}   ·   {}: {}   ·   {}: {}",
                        fmt_bytes(info.savesync_used_bytes),
                        self.tr("Usado total", "Total used"),
                        fmt_bytes(used),
                        self.tr("Disponible", "Free"),
                        fmt_bytes(free),
                        self.tr("Cuota", "Quota"),
                        fmt_bytes(total),
                    ))
                    .strong(),
                );
                if total > 0 {
                    ui.add_space(6.0);
                    draw_two_tone_quota(ui, used, info.savesync_used_bytes, total);
                }
            });
        ui.add_space(10.0);

        let ui_ctx = ui.ctx().clone();
        let es = self.es();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for g in info.games {
                let cover_tex = self.cover_texture(&ui_ctx, &g.game_id);
                egui::Frame::none()
                    .fill(CARD_BG)
                    .stroke(Stroke::new(1.0_f32, CARD_BORDER))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let csize = Vec2::new(34.0, 46.0);
                            if let Some(tid) = cover_tex {
                                ui.add(
                                    egui::Image::new(egui::load::SizedTexture::new(tid, csize))
                                        .rounding(Rounding::same(4.0)),
                                );
                            } else {
                                let (rect, _) = ui.allocate_exact_size(csize, egui::Sense::hover());
                                ui.painter().rect_filled(rect, Rounding::same(4.0), Color32::from_rgb(28, 37, 54));
                            }
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&g.name).strong());
                                ui.label(
                                    RichText::new(format!(
                                        "{} ({} {}) · {} · {}",
                                        fmt_bytes(g.total_bytes),
                                        fmt_bytes(g.compressed_bytes),
                                        self.tr("en nube", "compressed"),
                                        g.device_name,
                                        fmt_age(g.latest_mtime_ms, es),
                                    ))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .button(
                                        RichText::new(self.tr("🗑 Eliminar", "🗑 Delete"))
                                            .color(Color32::from_rgb(248, 113, 113)),
                                    )
                                    .clicked()
                                {
                                    self.delete_confirm = Some(DeleteCloudConfirm {
                                        game_id: g.game_id.clone(),
                                        game_name: g.name.clone(),
                                    });
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
    }

    fn draw_folders_tab(&mut self, ui: &mut egui::Ui) {
        let Some(auth) = self.auth.clone() else {
            return;
        };
        ui.label(
            RichText::new(self.tr("Carpetas de juegos (no Steam)", "Game Installation Folders (non-Steam)"))
                .size(16.0)
                .strong(),
        );
        ui.label(
            RichText::new(self.tr(
                "Añade las carpetas donde instalas juegos fuera de Steam (ej. C:\\Juegos) para detectar sus partidas automáticamente.",
                "Add folders where you install non-Steam games (e.g. C:\\Games) so SaveSync detects their saves automatically.",
            ))
            .color(TEXT_MUTED),
        );
        ui.add_space(10.0);

        if ui.button(self.tr("+ Añadir carpeta...", "+ Add folder...")).clicked() {
            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                self.trigger_add_game_root(p);
            }
        }
        ui.add_space(10.0);

        if auth.game_roots.is_empty() {
            ui.label(RichText::new(self.tr("Ninguna carpeta añadida.", "No folders added yet.")).color(TEXT_MUTED));
            return;
        }
        for r in &auth.game_roots {
            egui::Frame::none()
                .fill(CARD_BG)
                .stroke(Stroke::new(1.0_f32, CARD_BORDER))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(10.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(r);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(RichText::new(self.tr("Quitar", "Remove")).color(Color32::from_rgb(248, 113, 113)))
                                .clicked()
                            {
                                self.trigger_remove_game_root(r.clone());
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
    }

    fn draw_account_tab(&mut self, ui: &mut egui::Ui) {
        let Some(auth) = self.auth.clone() else {
            return;
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
        if ui.button(self.tr("Actividad reciente", "Recent activity")).clicked(){
            if let Ok(p)=AppPaths::discover(){self.activity=savesync_core::activity::recent(&p);self.activity_limit=20;}
        }
        if self.activity_limit>0{
            if self.activity.is_empty(){ui.label(self.tr("Sin actividad","No activity"));}
            if ui.small_button(self.tr("Cerrar historial","Close history")).clicked(){self.activity.clear();self.activity_limit=0;}
            for row in self.activity.iter().take(self.activity_limit){
                let title=match row.result.as_str(){
                    "uploaded"=>self.tr("Subida","Uploaded"),
                    "downloaded"=>self.tr("Descarga","Downloaded"),
                    "restored"=>self.tr("Restaurada","Restored"),
                    "conflict"=>self.tr("Conflicto","Conflict"),
                    "paused"=>self.tr("En pausa","Paused"),
                    "unverified"=>self.tr("Sin verificar","Unverified"),
                    "cloud_error"=>self.tr("Error de nube","Cloud error"),
                    "invalid"=>self.tr("Copia no válida","Invalid save"),
                    _=>"Error",
                };
                ui.label(format!("{} · {} · {} · {} · {} · {:.1} s",row.name,title,if row.automatic{"Auto"}else{"Manual"},fmt_age(row.at,self.es()),fmt_bytes(row.bytes),row.duration_ms as f64/1000.0));
            }
            if self.activity.len()>self.activity_limit&&ui.small_button(self.tr("Ver más","Show more")).clicked(){self.activity_limit+=20;}
        }
        let old=self.auto.clone();
        let es=self.es();
        ui.heading(if es{"Sincronización automática"}else{"Automatic sync"});
        macro_rules! setting {($ui:ident,$field:ident,$es:expr,$en:expr)=>{$ui.checkbox(&mut self.auto.$field,if es{$es}else{$en});}}
        setting!(ui,enabled,"Activar sincronización automática","Enable automatic sync");
        ui.add_enabled_ui(self.auto.enabled,|ui|{
            ui.horizontal(|ui|{
                ui.radio_value(&mut self.auto.favorites,true,if es{"Solo favoritos"}else{"Favorites only"});
                ui.radio_value(&mut self.auto.favorites,false,if es{"Todos"}else{"All games"});
            });
            setting!(ui,startup,"Al abrir SaveSync","When SaveSync starts");
            setting!(ui,refresh,"Al pulsar Actualizar","On manual refresh");
            setting!(ui,exit,"Subir al cerrar un juego","Upload on game exit");
            setting!(ui,notify,"Mostrar notificaciones","Show notifications");
        });
        setting!(ui,login,"Iniciar con Windows","Start with Windows");
        setting!(ui,minimized,"Iniciar en la bandeja","Start in system tray");
        setting!(ui,tray,"Minimizar a la bandeja al cerrar","Close to system tray");
        if self.auto!=old{self.save_preferences(old);}
        ui.separator();
        ui.label(RichText::new(self.tr("Cuenta Microsoft OneDrive", "Microsoft OneDrive Account")).size(16.0).strong());
        ui.add_space(8.0);
        ui.label(format!("{}: {}", self.tr("Nombre del equipo", "Device name"), auth.device_name));
        ui.add_space(6.0);
        ui.label(format!("{}: {}", self.tr("Carpeta de backups", "Backups folder"), auth.backups_dir));
        ui.horizontal(|ui| {
            if ui.small_button(self.tr("📂 Abrir", "📂 Open")).clicked() {
                let _ = open::that(&auth.backups_dir);
            }
            if ui.small_button(self.tr("📁 Cambiar carpeta…", "📁 Change Folder…")).clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    self.trigger_set_backups_dir(p);
                }
            }
            if auth.custom_backups_dir.is_some()
                && ui.small_button(self.tr("↺ Predeterminada", "↺ Use Default")).clicked()
            {
                self.trigger_clear_backups_dir();
            }
        });
        if !auth.rclone_available {
            ui.label(
                RichText::new(self.tr(
                    "Falta rclone.exe junto a savesync.exe.",
                    "Missing rclone.exe next to savesync.exe.",
                ))
                .color(Color32::from_rgb(248, 113, 113)),
            );
        }
        ui.add_space(10.0);
        if self.auth_cancel.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(self.tr(
                    "Completa el inicio de sesión en tu navegador...",
                    "Complete Microsoft sign-in in your browser...",
                ));
                if ui.button(self.tr("Cancelar", "Cancel")).clicked() {
                    if let Some(flag) = &self.auth_cancel {
                        flag.store(true, Ordering::Relaxed);
                    }
                }
            });
            if let Some(url) = &self.opened_auth_url {
                ui.small(url);
            }
        } else if auth.connected {
            if ui.button(self.tr("Desconectar OneDrive", "Disconnect OneDrive")).clicked() {
                self.trigger_disconnect();
            }
        } else if ui
            .add_enabled(
                auth.rclone_available,
                egui::Button::new(self.tr("Conectar Microsoft OneDrive", "Connect Microsoft OneDrive")),
            )
            .clicked()
        {
            self.trigger_auth();
        }

        if auth.connected {
            ui.add_space(16.0);
            ui.separator();
            ui.add_space(10.0);
            egui::Frame::none()
                .fill(CARD_BG)
                .stroke(Stroke::new(1.0_f32, CARD_BORDER))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(self.tr("Respaldo de configuración en OneDrive", "OneDrive Config Backup"))
                            .size(14.5)
                            .strong(),
                    );
                    ui.label(
                        RichText::new(self.tr(
                            "Guarda en OneDrive tus rutas manuales, carpetas de juegos, juegos añadidos, favoritos, ocultos y nombres personalizados (sin incluir credenciales de sesión).",
                            "Backs up manual paths, game folders, custom games, favorites, hidden games and custom names to OneDrive (without login credentials).",
                        ))
                        .size(11.5)
                        .color(TEXT_MUTED),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.config_busy,
                                egui::Button::new(RichText::new(self.tr("☁ Guardar config en OneDrive", "☁ Save Config to OneDrive")).color(ACCENT).strong()),
                            )
                            .clicked()
                        {
                            self.trigger_backup_config();
                        }
                        if ui
                            .add_enabled(
                                !self.config_busy,
                                egui::Button::new(self.tr("↻ Ver respaldos", "↻ Refresh Backups")),
                            )
                            .clicked()
                        {
                            self.trigger_list_cloud_configs();
                        }
                        if self.config_busy {
                            ui.spinner();
                        }
                    });

                    let es = self.es();
                    if let Some(ov) = self.cloud_configs.clone() {
                        ui.add_space(8.0);
                        if let Some(ref sh) = ov.shared {
                            ui.horizontal(|ui| {
                                let lbl = format!(
                                    "★ {} ({} · {})",
                                    self.tr("Restaurar solo favoritos, ocultos y nombres", "Restore Favorites, Hidden & Names Only"),
                                    sh.updated_by,
                                    fmt_age(sh.updated_at_ms, es),
                                );
                                if ui.add_enabled(!self.config_busy, egui::Button::new(lbl)).clicked() {
                                    self.config_restore_confirm = Some(ConfigRestoreConfirm {
                                        profile_id: None,
                                        shared_only: true,
                                        label: format!("{} ({})", sh.updated_by, fmt_age(sh.updated_at_ms, es)),
                                        os_mismatch: false,
                                    });
                                }
                            });
                            ui.add_space(4.0);
                        }

                        if ov.profiles.is_empty() {
                            ui.label(
                                RichText::new(self.tr("No hay respaldos de configuración guardados todavía.", "No configuration backups saved on OneDrive yet."))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );
                        } else {
                            for prof in &ov.profiles {
                                let os_label = if prof.os.eq_ignore_ascii_case("windows") {
                                    "Windows"
                                } else {
                                    "SteamOS"
                                };
                                let os_mismatch = !prof.os.eq_ignore_ascii_case(&ov.current_os);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("{os_label} · {}", prof.device_name)).strong());
                                    ui.label(
                                        RichText::new(format!(
                                            "({}) · {} {} · {} {} · ★{}",
                                            fmt_age(prof.updated_at_ms, es),
                                            prof.manual_paths.len(),
                                            self.tr("rutas", "paths"),
                                            prof.game_roots.len(),
                                            self.tr("carpetas", "folders"),
                                            prof.favorites.len(),
                                        ))
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                    );
                                    if ui
                                        .add_enabled(
                                            !self.config_busy,
                                            egui::Button::new(self.tr("Restaurar", "Restore")),
                                        )
                                        .clicked()
                                    {
                                        self.config_restore_confirm = Some(ConfigRestoreConfirm {
                                            profile_id: Some(prof.profile_id.clone()),
                                            shared_only: false,
                                            label: format!("{os_label} · {}", prof.device_name),
                                            os_mismatch,
                                        });
                                    }
                                });
                            }
                        }
                    }
                });
        }

        let hidden: Vec<GameRecord> = self.games.iter().filter(|g| g.is_hidden).cloned().collect();
        if !hidden.is_empty() {
            ui.add_space(16.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(RichText::new(self.tr("Juegos ocultos", "Hidden Games")).strong());
            ui.add_space(4.0);
            for g in hidden {
                ui.horizontal(|ui| {
                    ui.label(&g.name);
                    if ui.button(self.tr("Mostrar", "Unhide")).clicked() {
                        self.trigger_set_hidden(g.game_id, false);
                    }
                });
            }
        }
        });
    }
}

// The synchronization queue and tray live across separate graphics sessions.
struct Window(std::rc::Rc<std::cell::RefCell<SaveSyncApp>>);
impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.0.borrow_mut().draw(ctx);
    }
}

fn main() -> eframe::Result<()> {
    if !tray::single() {
        return Ok(());
    }
    let state = std::rc::Rc::new(std::cell::RefCell::new(SaveSyncApp::new()));
    loop {
        while state.borrow().hidden {
            let delay = state.borrow_mut().tick(None);
            if state.borrow().quitting {
                return Ok(());
            }
            if !state.borrow().hidden {
                break;
            }
            match delay {
                Some(timeout) => thread::park_timeout(timeout),
                None => thread::park(),
            }
        }
        let mut viewport = egui::ViewportBuilder::default().with_inner_size([920.0, 640.0]);
        if let Some(icon) = load_window_icon() {
            viewport = viewport.with_icon(Arc::new(icon));
        }
        let shared = state.clone();
        eframe::run_native(
            "SaveSync",
            eframe::NativeOptions {
                viewport,
                run_and_return: true,
                ..Default::default()
            },
            Box::new(move |cc| {
                tray::attach(Some(cc.egui_ctx.clone()));
                shared.borrow_mut().app_icon_tex = load_app_icon_rgba().map(|(size, rgba)| {
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                    cc.egui_ctx.load_texture(
                        "savesync_app_icon",
                        image,
                        egui::TextureOptions::LINEAR,
                    )
                });
                Ok(Box::new(Window(shared)))
            }),
        )?;
        tray::attach(None);
        tray::finish_window();
        let mut app = state.borrow_mut();
        if app.quitting || !app.hidden {
            return Ok(());
        }
        app.cancel_covers.store(true, Ordering::Relaxed);
        app.cover_textures = HashMap::new();
        app.app_icon_tex = None;
    }
}
