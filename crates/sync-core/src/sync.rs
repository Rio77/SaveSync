use crate::backup::{apply_checked_archive, get_backup_info, restore_selected};
use crate::config::{now_utc_ms, AppPaths};
use crate::model::{
    validate_game_id, GameRecord, LocalSaveSummary, RemoteSaveManifest, SyncAllReport,
    SyncDirection, SyncMode, SyncOutcome,
};
use crate::onedrive::OneDriveClient;
use crate::snapshot::{pack_selected, scan_selected, Selection};
use fs2::FileExt;
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
};

pub trait CloudBackend {
    fn list_remote_manifests(&self) -> io::Result<BTreeMap<String, RemoteSaveManifest>>;
    fn upload_snapshot(
        &self,
        game_id: &str,
        archive_path: &Path,
        manifest: &RemoteSaveManifest,
    ) -> io::Result<()>;
    fn download_snapshot(&self, game_id: &str, dest_archive: &Path) -> io::Result<()>;
    fn delete_cloud_game(&self, game_id: &str) -> io::Result<()>;
}

impl CloudBackend for OneDriveClient {
    fn list_remote_manifests(&self) -> io::Result<BTreeMap<String, RemoteSaveManifest>> {
        self.list_remote_manifests()
    }

    fn upload_snapshot(
        &self,
        game_id: &str,
        archive_path: &Path,
        manifest: &RemoteSaveManifest,
    ) -> io::Result<()> {
        self.upload_snapshot(game_id, archive_path, manifest)
    }

    fn download_snapshot(&self, game_id: &str, dest_archive: &Path) -> io::Result<()> {
        self.download_snapshot(game_id, dest_archive)
    }

    fn delete_cloud_game(&self, game_id: &str) -> io::Result<()> {
        self.delete_cloud_game(game_id)
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct History {
    folder: PathBuf,
    selected: Option<Selection>,
    baseline: Option<(String, String)>,
}

fn history_path(paths: &AppPaths, id: &str) -> io::Result<PathBuf> {
    validate_game_id(id)?;
    Ok(paths.data_dir.join("history").join(format!("{id}.json")))
}

fn history(
    paths: &AppPaths,
    id: &str,
    dir: &Path,
    remote: Option<&RemoteSaveManifest>,
) -> io::Result<History> {
    let mut state: History = match fs::read(history_path(paths, id)?) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => History {
            selected: remote.and_then(|r| r.selected_files.clone()),
            ..History::default()
        },
        Err(e) => return Err(e),
    };
    if state.folder != dir {
        state.folder = dir.to_owned();
        state.baseline = None;
    }
    if let Some(one)=crate::emulators::selection(id,dir)?{state.selected=Some(one);}
    Ok(state)
}

fn save_history(paths: &AppPaths, id: &str, state: &History) -> io::Result<()> {
    crate::config::write_atomic(&history_path(paths, id)?, &serde_json::to_vec(state)?)
}

pub fn file_choices(
    paths: &AppPaths,
    id: &str,
    dir: &Path,
) -> io::Result<(Selection, Option<Selection>)> {
    paths.validate_save_path(dir)?;
    let state = history(paths, id, dir, None)?;
    Ok((crate::snapshot::file_names(dir)?, state.selected))
}

pub fn set_selection(
    paths: &AppPaths,
    id: &str,
    dir: &Path,
    selected: Option<Selection>,
) -> io::Result<()> {
    let _lock = lock_game(paths, id)?;
    let (files, old) = file_choices(paths, id, dir)?;
    if let Some(names) = &selected {
        if names.is_empty()
            || serde_json::to_vec(names)?.len() > 240 * 1024
            || names
                .iter()
                .any(|n| !files.contains(n) && !old.as_ref().is_some_and(|prev| prev.contains(n)))
        {
            return Err(io::Error::other("Invalid or empty file selection"));
        }
    }
    let mut state = history(paths, id, dir, None)?;
    if state.selected != selected {
        state.selected = selected;
        state.baseline = None;
    }
    save_history(paths, id, &state)
}

pub fn decide_sync(
    local: Option<&LocalSaveSummary>,
    remote: Option<&RemoteSaveManifest>,
    mode: SyncMode,
) -> SyncDirection {
    decide(local, remote, mode, None)
}

fn decide(
    local: Option<&LocalSaveSummary>,
    remote: Option<&RemoteSaveManifest>,
    mode: SyncMode,
    baseline: Option<&(String, String)>,
) -> SyncDirection {
    use SyncDirection::*;
    match (mode, local, remote) {
        (SyncMode::ForceUpload, Some(_), _) => Upload,
        (SyncMode::ForceDownload, _, Some(_)) => Download,
        (SyncMode::Auto, Some(_), None) => Upload,
        (SyncMode::Auto, None, Some(_)) => Download,
        (SyncMode::Auto, Some(l), Some(r)) => {
            if l.content_sha256 == r.content_sha256 {
                return UpToDate;
            }
            let Some((left, right)) = baseline else {
                return Unverified;
            };
            match (l.content_sha256 != *left, r.content_sha256 != *right) {
                (false, false) => UpToDate,
                (true, false) => Upload,
                (false, true) => Download,
                (true, true) => Conflict,
            }
        }
        _ => NoSaveFound,
    }
}

pub(crate) fn inspect(
    paths: &AppPaths,
    id: &str,
    dir: Option<&Path>,
    remote: Option<&RemoteSaveManifest>,
) -> (Option<LocalSaveSummary>, SyncDirection) {
    let Some(dir) = dir else {
        return (None, decide_sync(None, remote, SyncMode::Auto));
    };
    let check = || -> io::Result<_> {
        let _lock = lock_game(paths, id)?;
        let mut state = history(paths, id, dir, remote)?;
        let local = scan_selected(dir, state.selected.as_ref())?;
        let direction = decide(
            local.as_ref(),
            remote,
            SyncMode::Auto,
            state.baseline.as_ref(),
        );
        if let (Some(l), Some(r)) = (&local, remote) {
            if direction == SyncDirection::UpToDate {
                let pair = Some((l.content_sha256.clone(), r.content_sha256.clone()));
                if state.baseline != pair {
                    state.baseline = pair;
                    save_history(paths, id, &state)?;
                }
            }
        }
        Ok((local, direction))
    };
    check().unwrap_or((None, SyncDirection::Unverified))
}

fn lock_game(paths: &AppPaths, game_id: &str) -> io::Result<fs::File> {
    validate_game_id(game_id)?;
    let lock_path = paths.locks_dir.join(format!("{game_id}.lock"));
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    FileExt::try_lock_exclusive(&f)?;
    Ok(f)
}

pub fn sync_single_game<B: CloudBackend>(
    paths: &AppPaths,
    backend: &B,
    record: &GameRecord,
    mode: SyncMode,
) -> io::Result<SyncOutcome> {
    sync_guarded(paths, backend, record, mode, || Ok(()))
}

pub fn sync_guarded<B: CloudBackend>(
    paths: &AppPaths,
    backend: &B,
    record: &GameRecord,
    mode: SyncMode,
    guard: impl Fn() -> io::Result<()>,
) -> io::Result<SyncOutcome> {
    let guard = || {
        guard()?;
        crate::emulators::check(&record.game_id)?;
        crate::eden::check(&record.game_id, Path::new(record.save_path.as_deref().unwrap_or_default()))
    };
    guard()?;
    let _lock = lock_game(paths, &record.game_id)?;
    let save_path_str = record.save_path.as_deref().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "No local save directory configured for this game",
        )
    })?;
    let save_dir = PathBuf::from(save_path_str);
    crate::emulators::validate(paths,&record.game_id,&save_dir)?;
    paths.validate_save_path(&save_dir)?;
    let mut state = history(paths, &record.game_id, &save_dir, record.remote.as_ref())?;
    let local = scan_selected(&save_dir, state.selected.as_ref())?;
    let direction = decide(
        local.as_ref(),
        record.remote.as_ref(),
        mode,
        state.baseline.as_ref(),
    );

    if mode == SyncMode::Auto
        && matches!(
            (record.planned_direction, direction),
            (SyncDirection::Upload, SyncDirection::Download)
                | (SyncDirection::Download, SyncDirection::Upload)
        )
    {
        return Err(io::Error::other(
            "Sync direction changed. Refresh the game list.",
        ));
    }
    let outcome = match direction {
        SyncDirection::Conflict | SyncDirection::Unverified | SyncDirection::NoSaveFound => {
            Ok::<_, io::Error>(SyncOutcome {
                game_id: record.game_id.clone(),
                name: record.name.clone(),
                direction,
                next_direction: direction,
                replaced: false,
                backup_created: false,
                local,
                remote: record.remote.clone(),
                backup: get_backup_info(paths, &record.game_id)?,
                message: match direction {
                    SyncDirection::Conflict => "Both copies changed. Choose upload or download.",
                    SyncDirection::Unverified => {
                        "Different saves without common history. Choose upload or download."
                    }
                    _ => "No local or cloud save found",
                }
                .to_owned(),
            })
        }
        SyncDirection::UpToDate => Ok(SyncOutcome {
            game_id: record.game_id.clone(),
            name: record.name.clone(),
            direction,
            next_direction: direction,
            replaced: false,
            backup_created: false,
            local,
            remote: record.remote.clone(),
            backup: get_backup_info(paths, &record.game_id)?,
            message: "Already synchronized".to_owned(),
        }),
        SyncDirection::Upload => {
            let staged_archive = paths
                .staging_dir
                .join(format!("{}.upload.tar.gz", record.game_id));
            let _ = fs::remove_file(&staged_archive);
            crate::activity::stage("preparing");
            let packed = pack_selected(&save_dir, &staged_archive, state.selected.as_ref())?;
            if local.as_ref() != Some(&packed) {
                let _ = fs::remove_file(&staged_archive);
                return Err(io::Error::other(
                    "Local files changed during upload preparation",
                ));
            }
            let compressed_bytes = fs::metadata(&staged_archive)?.len();
            let remote_manifest = RemoteSaveManifest {
                format: 1,
                game_id: record.game_id.clone(),
                game_name: record.name.clone(),
                content_sha256: packed.content_sha256.clone(),
                latest_mtime_ms: packed.latest_mtime_ms,
                uploaded_at_ms: now_utc_ms(),
                total_bytes: packed.total_bytes,
                compressed_bytes,
                file_count: packed.file_count,
                device_name: paths.device_name(),
                selected_files: state.selected.clone(),
            };
            let up_res = guard().and_then(|_| {
                crate::activity::stage("upload");
                backend.upload_snapshot(&record.game_id, &staged_archive, &remote_manifest)
            });
            let _ = fs::remove_file(&staged_archive);
            up_res?;

            Ok(SyncOutcome {
                game_id: record.game_id.clone(),
                name: record.name.clone(),
                direction: SyncDirection::Upload,
                next_direction: SyncDirection::UpToDate,
                replaced: true,
                backup_created: false,
                local: Some(packed),
                remote: Some(remote_manifest),
                backup: get_backup_info(paths, &record.game_id)?,
                message: "Uploaded local save to OneDrive".to_owned(),
            })
        }
        SyncDirection::Download => {
            let staged_archive = paths
                .staging_dir
                .join(format!("{}.download.tar.gz", record.game_id));
            let _ = fs::remove_file(&staged_archive);
            crate::activity::stage("download");
            let dl_res = backend.download_snapshot(&record.game_id, &staged_archive);
            if let Err(e) = dl_res {
                let _ = fs::remove_file(&staged_archive);
                return Err(e);
            }
            if scan_selected(&save_dir, state.selected.as_ref())? != local {
                let _ = fs::remove_file(&staged_archive);
                return Err(io::Error::other("Local files changed during download"));
            }
            let remote_selection = record
                .remote
                .as_ref()
                .and_then(|r| r.selected_files.as_ref());
            let common;
            let filter = match (state.selected.as_ref(), remote_selection) {
                (Some(a), Some(b)) => {
                    common = a.intersection(b).cloned().collect();
                    Some(&common)
                }
                (a, b) => a.or(b),
            };
            crate::activity::stage("verifying");
            let backup_res = guard().and_then(|_| {
                apply_checked_archive(
                    paths,
                    &record.game_id,
                    &save_dir,
                    &staged_archive,
                    record.remote.as_ref(),
                    filter,
                    &guard,
                )
            });
            let _ = fs::remove_file(&staged_archive);
            let backup = backup_res?;
            if state.selected.is_none() {
                state.selected = remote_selection.cloned();
            }
            let new_local = scan_selected(&save_dir, state.selected.as_ref())?;
            Ok(SyncOutcome {
                game_id: record.game_id.clone(),
                name: record.name.clone(),
                direction: SyncDirection::Download,
                next_direction: SyncDirection::UpToDate,
                replaced: true,
                backup_created: backup.is_some(),
                local: new_local,
                remote: record.remote.clone(),
                backup,
                message: "Downloaded cloud save (local backup saved)".to_owned(),
            })
        }
    }?;
    if matches!(
        direction,
        SyncDirection::Upload | SyncDirection::Download | SyncDirection::UpToDate
    ) {
        if let (Some(l), Some(r)) = (&outcome.local, &outcome.remote) {
            state.baseline = Some((l.content_sha256.clone(), r.content_sha256.clone()));
            save_history(paths, &record.game_id, &state)?;
        }
    }
    Ok(outcome)
}

pub fn restore_game_backup(paths: &AppPaths, record: &GameRecord) -> io::Result<SyncOutcome> {
    let _lock = lock_game(paths, &record.game_id)?;
    let save_path_str = record.save_path.as_deref().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "No local save directory configured for this game",
        )
    })?;
    let save_dir = PathBuf::from(save_path_str);
    crate::emulators::validate(paths,&record.game_id,&save_dir)?;
    crate::emulators::check(&record.game_id)?;
    crate::eden::check(&record.game_id, &save_dir)?;
    let state = history(paths, &record.game_id, &save_dir, record.remote.as_ref())?;
    let backup = restore_selected(paths, &record.game_id, &save_dir, state.selected.as_ref())?;
    let new_local = scan_selected(&save_dir, state.selected.as_ref())?;
    Ok(SyncOutcome {
        game_id: record.game_id.clone(),
        name: record.name.clone(),
        direction: SyncDirection::Download,
        next_direction: decide(
            new_local.as_ref(),
            record.remote.as_ref(),
            SyncMode::Auto,
            state.baseline.as_ref(),
        ),
        replaced: true,
        backup_created: backup.is_some(),
        local: new_local,
        remote: record.remote.clone(),
        backup,
        message: "Restored previous local backup".to_owned(),
    })
}

pub fn sync_all_games<B: CloudBackend>(
    paths: &AppPaths,
    backend: &B,
    records: &[GameRecord],
) -> SyncAllReport {
    let mut report = SyncAllReport {
        outcomes: Vec::new(),
        uploaded: 0,
        downloaded: 0,
        up_to_date: 0,
        skipped: 0,
        errors: Vec::new(),
    };

    for rec in records {
        if rec.is_hidden || rec.save_path.is_none() || (rec.local.is_none() && rec.remote.is_none())
        {
            report.skipped += 1;
            continue;
        }
        match sync_single_game(paths, backend, rec, SyncMode::Auto) {
            Ok(outcome) => {
                match outcome.direction {
                    SyncDirection::Upload => report.uploaded += 1,
                    SyncDirection::Download => report.downloaded += 1,
                    SyncDirection::UpToDate => report.up_to_date += 1,
                    _ => report.skipped += 1,
                }
                report.outcomes.push(outcome);
            }
            Err(e) => {
                report.errors.push(format!("{}: {e}", rec.name));
            }
        }
    }

    report
}

pub fn unattended(
    paths: &AppPaths,
    drive: &OneDriveClient,
    game: &GameRecord,
    exit: bool,
    idle: impl Fn() -> bool,
) -> io::Result<SyncOutcome> {
    let guard = || {
        let prefs = crate::automatic::Preferences::load(paths)?;
        let cfg = paths.load_config()?;
        if !drive.connected()
            || !prefs.accepts(
                &game.game_id,
                cfg.favorites.contains(&game.game_id),
                cfg.hidden_games.contains(&game.game_id),
            )
            || (exit && !prefs.exit)
            || !idle()
        {
            return Err(io::Error::other("Auto-sync paused or game active"));
        }
        Ok(())
    };
    guard()?;
    let mut rec = game.clone();
    if exit {
        let dir = Path::new(
            game.save_path
                .as_ref()
                .ok_or_else(|| io::Error::other("Missing path"))?,
        );
        paths.validate_save_path(dir)?;
        let state = history(paths, &game.game_id, dir, None)?;
        let before = scan_selected(dir, state.selected.as_ref())?
            .ok_or_else(|| io::Error::other("No save"))?;
        if state
            .baseline
            .as_ref()
            .is_some_and(|(hash, _)| hash == &before.content_sha256)
        {
            return Err(io::Error::other("Unchanged"));
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        if scan_selected(dir, state.selected.as_ref())?.as_ref() != Some(&before) {
            return Err(io::Error::other("Files still changing"));
        }
        rec.planned_direction = SyncDirection::Upload;
    }
    rec.remote = drive.get_remote_manifest(&game.game_id)?;
    sync_guarded(paths, drive, &rec, SyncMode::Auto, guard)
}
