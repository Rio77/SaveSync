use crate::config::is_link;
use crate::model::{LocalSaveSummary, MAX_SAVE_BYTES, MAX_SAVE_FILES};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};
use tar::{Archive, Builder, EntryType};

const SKIP_FILENAMES: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini"];

#[derive(Clone, Debug)]
struct ScannedFile {
    rel_posix: String,
    abs_path: PathBuf,
    size: u64,
    mtime_ms: u64,
    sha256: String,
}

fn is_skipped_name(name: &str) -> bool {
    name.starts_with(".savesync")
        || SKIP_FILENAMES
            .iter()
            .any(|junk| junk.eq_ignore_ascii_case(name))
}

pub type Selection = std::collections::BTreeSet<String>;

pub fn file_names(root: &Path) -> io::Result<Selection> {
    Ok(collect_sorted_files(root, None)?
        .into_iter()
        .map(|f| f.rel_posix)
        .collect())
}

fn collect_sorted_files(root: &Path, selected: Option<&Selection>) -> io::Result<Vec<ScannedFile>> {
    collect_tree(root, selected, false)
}

fn collect_tree(
    root: &Path,
    selected: Option<&Selection>,
    preserve: bool,
) -> io::Result<Vec<ScannedFile>> {
    match fs::symlink_metadata(root) {
        Ok(meta) if meta.is_dir() && !is_link(&meta) => {}
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Save path is not a regular directory",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    }

    let mut collected = Vec::new();
    let mut total_bytes: u64 = 0;
    walk_recursive(
        root,
        Path::new(""),
        &mut total_bytes,
        &mut collected,
        selected,
        preserve,
    )?;
    collected.sort_by(|a, b| a.rel_posix.cmp(&b.rel_posix));
    Ok(collected)
}

fn walk_recursive(
    base: &Path,
    rel: &Path,
    total_bytes: &mut u64,
    out: &mut Vec<ScannedFile>,
    selected: Option<&Selection>,
    preserve: bool,
) -> io::Result<()> {
    let dir = if rel.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(rel)
    };
    let mut entries = Vec::new();
    for entry in fs::read_dir(&dir)? {
        entries.push(entry?);
    }
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !preserve && is_skipped_name(&name_str) {
            continue;
        }
        let abs = entry.path();
        let meta = fs::symlink_metadata(&abs)?;
        if is_link(&meta) || !(meta.is_file() || meta.is_dir()) {
            if preserve {
                return Err(io::Error::other(
                    "Cannot safely retain links or special files",
                ));
            }
            continue;
        }
        let next_rel = if rel.as_os_str().is_empty() {
            PathBuf::from(&name)
        } else {
            rel.join(&name)
        };
        if meta.is_dir() {
            walk_recursive(base, &next_rel, total_bytes, out, selected, preserve)?;
        } else if meta.is_file() {
            let rel_posix = to_posix_rel(&next_rel)?;
            if selected.is_some_and(|names| !names.contains(&rel_posix)) {
                continue;
            }
            if out.len() >= MAX_SAVE_FILES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Save directory exceeds maximum file count",
                ));
            }
            let size = meta.len();
            *total_bytes = total_bytes
                .checked_add(size)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Save size overflow"))?;
            if *total_bytes > MAX_SAVE_BYTES as u64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Save directory exceeds 512 MiB safety limit",
                ));
            }
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis().min(u128::from(u64::MAX)) as u64)
                .unwrap_or(0);
            let file_sha = if preserve {
                String::new()
            } else {
                sha256_file(&abs)?
            };

            out.push(ScannedFile {
                rel_posix,
                abs_path: abs,
                size,
                mtime_ms,
                sha256: file_sha,
            });
        }
    }
    Ok(())
}

fn to_posix_rel(rel: &Path) -> io::Result<String> {
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => parts.push(seg.to_string_lossy().to_string()),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid relative path component in save directory",
                ));
            }
        }
    }
    if parts.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Empty relative path",
        ));
    }
    Ok(parts.join("/"))
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn scan_save_dir(dir: &Path) -> io::Result<Option<LocalSaveSummary>> {
    scan_selected(dir, None)
}

pub fn scan_selected(
    dir: &Path,
    selected: Option<&Selection>,
) -> io::Result<Option<LocalSaveSummary>> {
    summarize(dir, &collect_sorted_files(dir, selected)?)
}

fn summarize(dir: &Path, files: &[ScannedFile]) -> io::Result<Option<LocalSaveSummary>> {
    if files.is_empty() {
        return Ok(None);
    }
    let mut tree_hasher = Sha256::new();
    let mut total_bytes: u64 = 0;
    let mut latest_mtime_ms: u64 = 0;
    for f in files {
        total_bytes = total_bytes.saturating_add(f.size);
        latest_mtime_ms = latest_mtime_ms.max(f.mtime_ms);
        tree_hasher.update(f.rel_posix.as_bytes());
        tree_hasher.update(b"\0");
        tree_hasher.update(f.size.to_le_bytes());
        tree_hasher.update(f.sha256.as_bytes());
        tree_hasher.update(b"\n");
    }
    Ok(Some(LocalSaveSummary {
        path: dir.to_string_lossy().to_string(),
        content_sha256: format!("{:x}", tree_hasher.finalize()),
        latest_mtime_ms,
        total_bytes,
        file_count: files.len(),
    }))
}

pub fn pack_save_dir(dir: &Path, archive_dest: &Path) -> io::Result<LocalSaveSummary> {
    pack_selected(dir, archive_dest, None)
}

pub fn pack_selected(
    dir: &Path,
    archive_dest: &Path,
    selected: Option<&Selection>,
) -> io::Result<LocalSaveSummary> {
    let files = collect_sorted_files(dir, selected)?;
    if files.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "No save files found to pack",
        ));
    }
    let summary = summarize(dir, &files)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No save files found to pack"))?;

    if let Some(parent) = archive_dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = archive_dest.with_extension("tar.gz.tmp");
    let _ = fs::remove_file(&tmp);

    let write_res = (|| -> io::Result<()> {
        let out = File::create_new(&tmp)?;
        let enc = GzEncoder::new(out, Compression::default());
        let mut builder = Builder::new(enc);
        for f in &files {
            builder.append_path_with_name(&f.abs_path, &f.rel_posix)?;
        }
        builder.finish()?;
        let enc = builder.into_inner()?;
        let out = enc.finish()?;
        out.sync_all()?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_res?;
    fs::rename(&tmp, archive_dest)?;
    Ok(summary)
}

pub fn unpack_save_archive_safe(archive_path: &Path, dest_dir: &Path) -> io::Result<()> {
    if dest_dir.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Staging unpack directory already exists",
        ));
    }
    if let Some(parent) = dest_dir.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(dest_dir)?;

    let res = (|| -> io::Result<()> {
        let file = File::open(archive_path)?;
        let dec = GzDecoder::new(file);
        let mut archive = Archive::new(dec.take(MAX_SAVE_BYTES as u64 + 64 * 1024 * 1024));
        let mut total_bytes: u64 = 0;
        let mut file_count: usize = 0;

        for entry_res in archive.entries()? {
            let mut entry = entry_res?;
            let etype = entry.header().entry_type();
            if etype == EntryType::Directory {
                continue;
            }
            if etype != EntryType::Regular {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Archive contains non-regular file entry",
                ));
            }
            let rel_path = entry.path()?.into_owned();
            if rel_path.is_absolute() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Archive contains absolute path",
                ));
            }
            let mut clean_parts = Vec::new();
            for comp in rel_path.components() {
                match comp {
                    Component::Normal(s) => {
                        let ss = s.to_string_lossy();
                        if is_skipped_name(&ss)
                            || ss.contains([':', '\\'])
                            || ss.ends_with([' ', '.'])
                        {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "Unsafe path component in archive",
                            ));
                        }
                        clean_parts.push(s.to_os_string());
                    }
                    Component::CurDir => {}
                    _ => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Disallowed path component in archive",
                        ));
                    }
                }
            }
            if clean_parts.is_empty() {
                continue;
            }
            file_count += 1;
            if file_count > MAX_SAVE_FILES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Archive file count exceeds limit",
                ));
            }
            let size = entry.size();
            total_bytes = total_bytes.checked_add(size).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "Archive size overflow")
            })?;
            if total_bytes > MAX_SAVE_BYTES as u64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Archive exceeds 512 MiB safety limit",
                ));
            }

            let mut target = dest_dir.to_path_buf();
            for part in &clean_parts {
                target.push(part);
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create_new(&target)?;
            if io::copy(&mut entry, &mut out)? != size {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Incomplete save file",
                ));
            }
            out.sync_all()?;
        }

        if file_count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Save archive is empty",
            ));
        }
        Ok(())
    })();

    if res.is_err() {
        let _ = fs::remove_dir_all(dest_dir);
    }
    res
}

// Only paths enumerated from the local tree or the validated staging tree are used for I/O.
pub(crate) fn merge_selected(
    local: &Path,
    incoming: &Path,
    selected: &Selection,
) -> io::Result<()> {
    let mut found = false;
    for file in collect_sorted_files(incoming, None)? {
        if selected.contains(&file.rel_posix) {
            found = true;
        } else {
            fs::remove_file(file.abs_path)?;
        }
    }
    if !found {
        return Err(io::Error::other("No selected files in this snapshot"));
    }
    for file in collect_tree(local, None, true)? {
        if !selected.contains(&file.rel_posix) {
            let dest = incoming.join(
                file.abs_path
                    .strip_prefix(local)
                    .map_err(io::Error::other)?,
            );
            fs::create_dir_all(dest.parent().unwrap())?;
            let mut target = File::create_new(dest)?;
            let mut source = File::open(file.abs_path)?;
            io::copy(&mut source, &mut target)?;
            target.set_modified(source.metadata()?.modified()?)?;
        }
    }
    Ok(())
}
