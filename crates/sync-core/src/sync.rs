use crate::backup::{apply_checked_archive, get_backup_info, restore_backup};
use crate::config::{now_utc_ms, AppPaths};
use crate::model::{
    validate_game_id, GameRecord, LocalSaveSummary, RemoteSaveManifest, SyncAllReport,
    SyncDirection, SyncMode, SyncOutcome,
};
use crate::onedrive::OneDriveClient;
use crate::snapshot::{pack_save_dir, scan_save_dir};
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

pub fn decide_sync(
    local: Option<&LocalSaveSummary>,
    remote: Option<&RemoteSaveManifest>,
    mode: SyncMode,
) -> SyncDirection {
    match (mode, local, remote) {
        (SyncMode::ForceUpload, Some(_), _) => SyncDirection::Upload,
        (SyncMode::ForceUpload, None, _) => SyncDirection::NoSaveFound,
        (SyncMode::ForceDownload, _, Some(_)) => SyncDirection::Download,
        (SyncMode::ForceDownload, _, None) => SyncDirection::NoSaveFound,
        (SyncMode::Auto, None, None) => SyncDirection::NoSaveFound,
        (SyncMode::Auto, Some(_), None) => SyncDirection::Upload,
        (SyncMode::Auto, None, Some(_)) => SyncDirection::Download,
        (SyncMode::Auto, Some(l), Some(r)) => {
            if l.content_sha256 == r.content_sha256 {
                SyncDirection::UpToDate
            } else if l.latest_mtime_ms >= r.latest_mtime_ms {
                SyncDirection::Upload
            } else {
                SyncDirection::Download
            }
        }
    }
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
    let _lock = lock_game(paths, &record.game_id)?;
    let save_path_str = record.save_path.as_deref().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "No local save directory configured for this game",
        )
    })?;
    let save_dir = PathBuf::from(save_path_str);
    paths.validate_save_path(&save_dir)?;
    let local = scan_save_dir(&save_dir)?;
    let direction = decide_sync(local.as_ref(), record.remote.as_ref(), mode);

    match direction {
        SyncDirection::NoSaveFound => Ok(SyncOutcome {
            game_id: record.game_id.clone(),
            name: record.name.clone(),
            direction,
            replaced: false,
            backup_created: false,
            local,
            remote: record.remote.clone(),
            backup: get_backup_info(paths, &record.game_id)?,
            message: "No local or cloud save found".to_owned(),
        }),
        SyncDirection::UpToDate => Ok(SyncOutcome {
            game_id: record.game_id.clone(),
            name: record.name.clone(),
            direction,
            replaced: false,
            backup_created: false,
            local,
            remote: record.remote.clone(),
            backup: get_backup_info(paths, &record.game_id)?,
            message: "Already synchronized".to_owned(),
        }),
        SyncDirection::Upload => {
            let staged_archive = paths.staging_dir.join(format!("{}.upload.tar.gz", record.game_id));
            let _ = fs::remove_file(&staged_archive);
            let packed = pack_save_dir(&save_dir, &staged_archive)?;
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
            };
            let up_res = backend.upload_snapshot(&record.game_id, &staged_archive, &remote_manifest);
            let _ = fs::remove_file(&staged_archive);
            up_res?;

            Ok(SyncOutcome {
                game_id: record.game_id.clone(),
                name: record.name.clone(),
                direction: SyncDirection::Upload,
                replaced: true,
                backup_created: false,
                local: Some(packed),
                remote: Some(remote_manifest),
                backup: get_backup_info(paths, &record.game_id)?,
                message: "Uploaded local save to OneDrive".to_owned(),
            })
        }
        SyncDirection::Download => {
            let staged_archive = paths.staging_dir.join(format!("{}.download.tar.gz", record.game_id));
            let _ = fs::remove_file(&staged_archive);
            let dl_res = backend.download_snapshot(&record.game_id, &staged_archive);
            if let Err(e) = dl_res {
                let _ = fs::remove_file(&staged_archive);
                return Err(e);
            }
            let backup_res = apply_checked_archive(
                paths, &record.game_id, &save_dir, &staged_archive, record.remote.as_ref(),
            );
            let _ = fs::remove_file(&staged_archive);
            let backup = backup_res?;
            let new_local = scan_save_dir(&save_dir)?;
            Ok(SyncOutcome {
                game_id: record.game_id.clone(),
                name: record.name.clone(),
                direction: SyncDirection::Download,
                replaced: true,
                backup_created: backup.is_some(),
                local: new_local,
                remote: record.remote.clone(),
                backup,
                message: "Downloaded cloud save (local backup saved)".to_owned(),
            })
        }
    }
}

pub fn restore_game_backup(
    paths: &AppPaths,
    record: &GameRecord,
) -> io::Result<SyncOutcome> {
    let _lock = lock_game(paths, &record.game_id)?;
    let save_path_str = record.save_path.as_deref().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "No local save directory configured for this game",
        )
    })?;
    let save_dir = PathBuf::from(save_path_str);
    let backup = restore_backup(paths, &record.game_id, &save_dir)?;
    let new_local = scan_save_dir(&save_dir)?;
    Ok(SyncOutcome {
        game_id: record.game_id.clone(),
        name: record.name.clone(),
        direction: SyncDirection::Download,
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
        if rec.is_hidden || rec.save_path.is_none() || (rec.local.is_none() && rec.remote.is_none()) {
            report.skipped += 1;
            continue;
        }
        match sync_single_game(paths, backend, rec, SyncMode::Auto) {
            Ok(outcome) => {
                match outcome.direction {
                    SyncDirection::Upload => report.uploaded += 1,
                    SyncDirection::Download => report.downloaded += 1,
                    SyncDirection::UpToDate => report.up_to_date += 1,
                    SyncDirection::NoSaveFound => report.skipped += 1,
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
