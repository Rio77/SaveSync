use crate::config::{ensure_private_dir, is_link, now_utc_ms, sync_directory, write_atomic, AppPaths};
use crate::model::{validate_game_id, BackupInfo};
use crate::snapshot::{ scan_save_dir, unpack_save_archive_safe};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const LATEST_ARCHIVE: &str = "latest.tar.gz";
const LATEST_META: &str = "latest.json";

fn game_backup_dir(paths: &AppPaths, game_id: &str) -> io::Result<PathBuf> {
    validate_game_id(game_id)?;
    Ok(paths.backups_dir.join(game_id))
}

pub fn get_backup_info(paths: &AppPaths, game_id: &str) -> io::Result<Option<BackupInfo>> {
    let dir = game_backup_dir(paths, game_id)?;
    let meta_path = dir.join(LATEST_META);
    let archive_path = dir.join(LATEST_ARCHIVE);
    if !meta_path.is_file() || !archive_path.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(&meta_path)?;
    match serde_json::from_slice::<BackupInfo>(&bytes) {
        Ok(info) => Ok(Some(info)),
        Err(_) => Ok(None),
    }
}

/// Create or atomically replace the single-slot backup for `game_id`.
/// Previous backup is only replaced/removed after the new archive & metadata are verified on disk.
pub fn create_single_backup(
    paths: &AppPaths,
    game_id: &str,
    save_dir: &Path,
) -> io::Result<Option<BackupInfo>> {
    let card=crate::emulators::selection(game_id,save_dir)?;
    let Some(_) = crate::snapshot::scan_selected(save_dir,card.as_ref())? else {
        return Ok(None);
    };
    let bdir = game_backup_dir(paths, game_id)?;
    ensure_private_dir(&bdir)?;

    let new_archive = bdir.join("backup.new.tar.gz");
    let prev_archive = bdir.join("backup.prev.tar.gz");
    let latest_archive = bdir.join(LATEST_ARCHIVE);
    let latest_meta = bdir.join(LATEST_META);
    let _ = fs::remove_file(&new_archive);
    let _ = fs::remove_file(&prev_archive);

    let summary = crate::snapshot::pack_selected(save_dir,&new_archive,card.as_ref())?;
    let compressed_bytes = fs::metadata(&new_archive)?.len();
    // Verify the freshly created backup unpacks cleanly before replacing any previous backup.
    let verify_dir = bdir.join(".verify-unpack");
    let _ = fs::remove_dir_all(&verify_dir);
    unpack_save_archive_safe(&new_archive, &verify_dir)?;
    let _ = fs::remove_dir_all(&verify_dir);

    let info = BackupInfo {
        game_id: game_id.to_owned(),
        created_at_ms: now_utc_ms(),
        original_latest_mtime_ms: summary.latest_mtime_ms,
        total_bytes: summary.total_bytes,
        compressed_bytes,
        file_count: summary.file_count,
        content_sha256: summary.content_sha256,
    };
    let meta_bytes = serde_json::to_vec_pretty(&info)?;

    if latest_archive.exists() {
        fs::rename(&latest_archive, &prev_archive)?;
    }
    if let Err(err) = fs::rename(&new_archive, &latest_archive) {
        if prev_archive.exists() {
            let _ = fs::rename(&prev_archive, &latest_archive);
        }
        return Err(err);
    }
    if let Err(err) = write_atomic(&latest_meta, &meta_bytes) {
        if prev_archive.exists() {
            let _ = fs::rename(&prev_archive, &latest_archive);
        }
        return Err(err);
    }
    let _ = fs::remove_file(&prev_archive);
    sync_directory(&bdir)?;
    Ok(Some(info))
}

pub fn apply_archive_atomically(
    paths: &AppPaths,
    game_id: &str,
    save_dir: &Path,
    archive_path: &Path,
) -> io::Result<Option<BackupInfo>> {
    apply_checked_archive(paths, game_id, save_dir, archive_path, None, None, || Ok(()))
}

pub(crate) fn apply_checked_archive(
    paths: &AppPaths,
    game_id: &str,
    save_dir: &Path,
    archive_path: &Path,
    expected: Option<&crate::model::RemoteSaveManifest>,
    selected: Option<&crate::snapshot::Selection>,
    guard: impl Fn() -> io::Result<()>,
) -> io::Result<Option<BackupInfo>> {
    paths.validate_save_path(save_dir)?;
    validate_game_id(game_id)?;
    let parent = save_dir.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Save path has no parent directory")
    })?;
    fs::create_dir_all(parent)?;

    if let Ok(meta) = fs::symlink_metadata(save_dir) {
        if is_link(&meta) || !meta.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Target save path is not a regular directory",
            ));
        }
    }

    // Never remove pre-existing sibling directories, including interrupted recovery data.
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|_| io::Error::other("System randomness unavailable"))?;
    let id = u128::from_le_bytes(nonce);
    let incoming_dir = parent.join(format!(".savesync-{id:x}.incoming"));
    let old_dir = parent.join(format!(".savesync-{id:x}.old"));
    unpack_save_archive_safe(archive_path, &incoming_dir)?;

    if let Some(expected) = expected {
        let verified = scan_save_dir(&incoming_dir).map(|summary| {
            summary.is_some_and(|actual| {
                expected.game_id == game_id
                    && actual.content_sha256 == expected.content_sha256
                    && actual.file_count == expected.file_count
                    && actual.total_bytes == expected.total_bytes
            })
        });
        if !matches!(verified, Ok(true)) {
            let _ = fs::remove_dir_all(&incoming_dir);
            verified?;
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Save manifest mismatch"));
        }
    }

    if crate::emulators::single(game_id){
        // Never replace a shared card directory. Accept exactly the existing local filename.
        let result=(||{
            let names=crate::emulators::selection(game_id,save_dir)?.ok_or_else(||io::Error::other("Missing card"))?;
            if crate::snapshot::file_names(&incoming_dir)?!=names||selected!=Some(&names){return Err(io::Error::other("Card mismatch"))}
            let file=names.first().unwrap();
            let src=incoming_dir.join(file);
            if fs::metadata(&src)?.len()>128*1024*1024{return Err(io::Error::other("Card too large"))}
            let bytes=fs::read(src)?;
            let backup=create_single_backup(paths,game_id,save_dir)?;
            guard()?;
            crate::emulators::check(game_id)?;
            write_atomic(&save_dir.join(file),&bytes)?;
            Ok(backup)
        })();
        let _=fs::remove_dir_all(&incoming_dir);
        return result;
    }
    if let Some(names) = selected {
        if let Err(e) = crate::snapshot::merge_selected(save_dir, &incoming_dir, names) {
            let _ = fs::remove_dir_all(&incoming_dir);
            return Err(e);
        }
    }
    let backup = match create_single_backup(paths, game_id, save_dir) {
        Ok(b) => b,
        Err(e) => {
            let _ = fs::remove_dir_all(&incoming_dir);
            return Err(e);
        }
    };

    if let Err(e)=guard().and_then(|_|crate::emulators::check(game_id)){
        let _=fs::remove_dir_all(&incoming_dir);
        return Err(e);
    }
    let had_existing = save_dir.exists();
    if had_existing {
        if let Err(e) = fs::rename(save_dir, &old_dir) {
            let _ = fs::remove_dir_all(&incoming_dir);
            return Err(e);
        }
    }

    if let Err(e) = fs::rename(&incoming_dir, save_dir) {
        if had_existing && old_dir.exists() {
            let _ = fs::rename(&old_dir, save_dir);
        }
        let _ = fs::remove_dir_all(&incoming_dir);
        return Err(e);
    }

    if had_existing {
        let _ = fs::remove_dir_all(&old_dir);
    }
    sync_directory(parent)?;
    Ok(backup)
}

/// Replace active local save with the stored backup, while swapping the active save
/// into the single backup slot so a restore can always be reversed safely.
pub fn restore_backup(
    paths: &AppPaths,
    game_id: &str,
    save_dir: &Path,
) -> io::Result<Option<BackupInfo>> {
    restore_selected(paths, game_id, save_dir, None)
}

pub(crate) fn restore_selected(paths: &AppPaths, game_id: &str, save_dir: &Path, selected: Option<&crate::snapshot::Selection>) -> io::Result<Option<BackupInfo>> {
    let bdir = game_backup_dir(paths, game_id)?;
    let latest_archive = bdir.join(LATEST_ARCHIVE);
    if !latest_archive.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No local backup exists for this game",
        ));
    }
    let staged_restore = bdir.join("restore.pending.tar.gz");
    let _ = fs::remove_file(&staged_restore);
    fs::copy(&latest_archive, &staged_restore)?;
    let res = apply_checked_archive(paths, game_id, save_dir, &staged_restore, None, selected, || Ok(()));
    let _ = fs::remove_file(&staged_restore);
    res
}

pub fn delete_backup(paths: &AppPaths, game_id: &str) -> io::Result<()> {
    let bdir = game_backup_dir(paths, game_id)?;
    if bdir.exists() {
        fs::remove_dir_all(&bdir)?;
    }
    Ok(())
}
