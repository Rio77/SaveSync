//! Eden saves are independent by title, even when the emulator is shared.
//! Only a local account folder can supply a destination. Never infer it from a cloud path.
use crate::config::{is_link, AppPaths};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit()) && s.bytes().any(|b| b != b'0')
}
pub fn is_game(id: &str) -> bool {
    id.strip_prefix("eden_").is_some_and(|s| hex(s, 16))
}
pub fn executable(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "eden" | "eden.exe" | "eden-cli" | "eden-cli.exe" | "eden.appimage" | "eden-emulator"
    ) || (name.starts_with("eden-") && (name.ends_with(".appimage") || name.ends_with(".exe")))
}
fn directory(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link(&m))
}
fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
    directory(dir)
        .then(|| fs::read_dir(dir).ok())
        .flatten()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}
fn text(p: &Path) -> String {
    let mut buf = Vec::new();
    if fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && !is_link(&m)) {
        if let Ok(file) = fs::File::open(p) {
            let _ = file.take(2 * 1024 * 1024).read_to_end(&mut buf);
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}
fn roots() -> Vec<(PathBuf, PathBuf)> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    if let Some(base) = env::var_os("APPDATA") {
        let data = PathBuf::from(base).join("eden");
        roots.push((data.clone(), data.join("config")));
    }
    #[cfg(not(windows))]
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        let xdg = |key: &str, fallback: &str| {
            env::var_os(key)
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(fallback))
                .join("eden")
        };
        roots.push((
            xdg("XDG_DATA_HOME", ".local/share"),
            xdg("XDG_CONFIG_HOME", ".config"),
        ));
        for sandbox in entries(&home.join(".var/app")) {
            if sandbox
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains("eden")
            {
                roots.push((sandbox.join("data/eden"), sandbox.join("config/eden")));
            }
        }
    }
    roots
}
pub(crate) struct Title {
    pub id: String,
    pub name: Option<String>,
    pub candidates: Vec<PathBuf>,
    pub destination: Option<PathBuf>,
}
fn names_from_log(log: &str, names: &mut BTreeMap<String, String>) {
    for line in log.lines() {
        if let Some((id, title)) = line
            .split_once("Booting game: ")
            .and_then(|(_, s)| s.split_once(" | "))
        {
            let title = title
                .split(" | ")
                .next()
                .unwrap_or("")
                .trim_end_matches(" (64-bit)")
                .trim_end_matches(" (32-bit)")
                .trim();
            if hex(id, 16)
                && !title.is_empty()
                && title.len() <= 240
                && !title.chars().any(char::is_control)
            {
                names.insert(id.to_ascii_uppercase(), title.to_owned());
            }
        }
    }
}
// Some Eden libraries include an unambiguous title ID in the NUP header.
// Match only an existing save/cache ID, never infer a title from directory order.
fn local_names(
    ini: &str,
    found: &BTreeMap<String, BTreeSet<PathBuf>>,
    names: &mut BTreeMap<String, String>,
) {
    let ids: BTreeMap<u64, &String> = found
        .keys()
        .filter_map(|id| Some((u64::from_str_radix(id, 16).ok()?, id)))
        .collect();
    if ids.is_empty() {
        return;
    }
    for line in ini
        .lines()
        .filter(|l| l.starts_with(r"Paths\gamedirs\"))
        .take(64)
    {
        let Some((_, value)) = line.split_once(r"\path=") else {
            continue;
        };
        let root = Path::new(value.trim().trim_matches('"'));
        if !root.is_absolute() || root.to_string_lossy().starts_with(r"\\") {
            continue;
        }
        for file in entries(root).take(4096) {
            if !fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && !is_link(&m)) {
                continue;
            }
            let Some(stem) = file.file_stem().and_then(|v| v.to_str()) else {
                continue;
            };
            let ext = file
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            let mut matches = BTreeSet::new();
            if ext == "nup" {
                let mut header = [0u8; 512];
                if fs::File::open(&file)
                    .and_then(|mut f| f.read_exact(&mut header))
                    .is_ok()
                    && header.starts_with(b"NUP\x01")
                {
                    for word in header.chunks_exact(8) {
                        if let Some(id) = ids.get(&u64::from_le_bytes(word.try_into().unwrap())) {
                            matches.insert(*id);
                        }
                    }
                }
            } else if matches!(ext.as_str(), "xci" | "nsp" | "nsz" | "xcz") {
                for token in stem
                    .split(|c: char| !c.is_ascii_hexdigit())
                    .filter(|t| hex(t, 16))
                {
                    if let Some(id) = ids.get(&u64::from_str_radix(token, 16).unwrap()) {
                        matches.insert(*id);
                    }
                }
            }
            let label = stem.split('[').next().unwrap_or("").trim();
            if matches.len() == 1 && !label.is_empty() && label.len() < 240 && !hex(label, 16) {
                names
                    .entry(matches.into_iter().next().unwrap().clone())
                    .or_insert_with(|| label.to_owned());
            }
        }
    }
}
fn collect(
    roots: Vec<(PathBuf, PathBuf)>,
    mut names: BTreeMap<String, String>,
) -> (Vec<Title>, BTreeMap<String, String>) {
    let mut accounts = BTreeSet::new();
    let mut found: BTreeMap<String, BTreeSet<PathBuf>> = BTreeMap::new();
    for (data, config) in roots {
        let ini = text(&config.join("qt-config.ini"));
        let nand = ini
            .lines()
            .find_map(|l| l.strip_prefix("nand_directory="))
            .map(|s| PathBuf::from(s.trim().trim_matches('"')))
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| data.join("nand"));
        if !directory(&nand)
            || !directory(&nand.join("user"))
            || !directory(&nand.join("user/save"))
        {
            continue;
        }
        for account in entries(&nand.join("user/save/0000000000000000")) {
            if !hex(
                &account.file_name().unwrap_or_default().to_string_lossy(),
                32,
            ) || !directory(&account)
            {
                continue;
            }
            accounts.insert(account.clone());
            for dir in entries(&account) {
                let id = dir
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_uppercase();
                if hex(&id, 16) && directory(&dir) {
                    found.entry(id).or_default().insert(dir);
                }
            }
        }
        for file in [
            "yuzu_log.txt.old.txt",
            "yuzu_log.txt",
            "eden_log.txt.old.txt",
            "eden_log.txt",
        ] {
            names_from_log(&text(&data.join("log").join(file)), &mut names);
        }
        let mut caches = vec![data.join("cache/game_list")];
        #[cfg(not(windows))]
        if let Some(base) = data.parent().and_then(Path::parent) {
            if base.ends_with(".local") {
                if let Some(home) = base.parent() {
                    caches.push(home.join(".cache/eden/game_list"));
                }
            } else if data.parent().is_some_and(|p| p.ends_with("data")) {
                caches.push(base.join("cache/eden/game_list"));
            }
        }
        #[cfg(windows)]
        if let Some(base) = env::var_os("LOCALAPPDATA") {
            caches.push(PathBuf::from(base).join("eden/cache/game_list"));
        }
        for path in caches.iter().flat_map(|dir| entries(dir)) {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            if let Some(id) = file.strip_suffix(".pv.txt").filter(|id| hex(id, 16)) {
                found.entry(id.to_ascii_uppercase()).or_default();
            }
        }
        local_names(&ini, &found, &mut names);
    }
    let mut titles = vec![];
    for (id, dirs) in found {
        // A cached title without a local save is useful only for a known cloud game.
        let destination = if accounts.len() == 1 && dirs.len() <= 1 {
            let p = dirs
                .first()
                .cloned()
                .unwrap_or_else(|| accounts.first().unwrap().join(&id));
            (directory(&p)
                || fs::symlink_metadata(&p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound))
            .then_some(p)
        } else {
            None
        };
        titles.push(Title {
            name: names.get(&id).cloned(),
            id: format!("eden_{id}"),
            candidates: dirs.into_iter().collect(),
            destination,
        });
    }
    (titles, names)
}
// Offline ID/name pairs from https://github.com/blawar/titledb (US.en.json).
pub(crate) fn catalog(id: &str) -> Option<String> {
    static DATA: std::sync::OnceLock<BTreeMap<String, String>> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        let mut text = String::new();
        let bytes = include_bytes!("../../../data/eden-names.tsv.gz");
        if flate2::read::GzDecoder::new(&bytes[..])
            .read_to_string(&mut text)
            .is_err()
        {
            return BTreeMap::new();
        }
        text.lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .collect()
    })
    .get(id)
    .cloned()
}
pub(crate) fn discover(paths: &AppPaths) -> Vec<Title> {
    if !paths.discover_emulators {
        return Vec::new();
    }
    let cache = paths.data_dir.join("eden-titles.json");
    let old: BTreeMap<String, String> = serde_json::from_str(&text(&cache)).unwrap_or_default();
    let (mut titles, names) = collect(roots(), old.clone());
    for title in &mut titles {
        if title.name.is_none() {
            title.name = catalog(&title.id[5..]).map(|name| {
                // The store sometimes lists a newer edition under a base title ID.
                if title.id.starts_with("eden_0100") {
                    name.trim_end_matches(" – Nintendo Switch™ 2 Edition").to_owned()
                } else { name }
            });
        }
    }
    if old != names {
        if let Ok(bytes) = serde_json::to_vec(&names) {
            let _ = crate::config::write_atomic(&cache, &bytes);
        }
    }
    titles
}
pub(crate) fn validate_title_folder(id: &str, dir: &Path) -> io::Result<()> {
    if !is_game(id) {
        return Ok(());
    }
    if !dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .eq_ignore_ascii_case(&id[5..])
    {
        return Err(io::Error::other(
            "Eden: choose the matching title ID folder, not the entire account",
        ));
    }
    Ok(())
}
pub(crate) fn check(id: &str, dir: &Path) -> io::Result<()> {
    if !is_game(id) {
        return Ok(());
    }
    validate_title_folder(id, dir)?;
    #[cfg(windows)]
    let active = crate::running::list_running_processes()
        .iter()
        .any(|p| executable(&p.exe_name));
    #[cfg(not(windows))]
    let active = entries(Path::new("/proc"))
        .filter(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .parse::<u32>()
                .is_ok()
        })
        .any(|p| {
            executable(text(&p.join("comm")).trim())
                || fs::read_link(p.join("exe")).is_ok_and(|exe| {
                    executable(&exe.file_name().unwrap_or_default().to_string_lossy())
                })
        });
    if active {
        return Err(io::Error::other(
            "Close Eden before syncing / Cerrá Eden antes de sincronizar",
        ));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn title_identity() {
        assert_eq!(
            catalog("010069401ADB8000").as_deref(),
            Some("Unicorn Overlord")
        );
        let mut names = BTreeMap::new();
        names_from_log("Booting game: 010069401ADB8000 | Unicorn Overlord (64-bit) | 1.00\nBooting game: ../unsafe | Bad | 2",&mut names);
        assert_eq!(names.len(), 1);
        assert_eq!(names["010069401ADB8000"], "Unicorn Overlord");
        assert!(is_game("eden_010069401ADB8000"));
        assert!(!is_game("eden_../../bad"));
        assert!(executable("Eden.exe"));
        assert!(!executable("EdenRing.exe"));
        assert!(check("eden_010069401ADB8000", Path::new("account")).is_err());
    }
    #[test]
    fn profiles_remain_separate() {
        let base = env::temp_dir().join(format!("savesync-eden-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let root = base.join("nand/user/save/0000000000000000");
        let a = root.join("A".repeat(32)).join("010069401ADB8000");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(root.join("not-user/010069401ADB8000")).unwrap();
        let scan = || collect(vec![(base.clone(), base.join("config"))], BTreeMap::new()).0;
        let first = scan();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].destination.as_ref(), Some(&a));
        fs::create_dir_all(root.join("B".repeat(32)).join("010069401ADB8000")).unwrap();
        let both = scan();
        assert_eq!(both.len(), 1);
        assert_eq!(both[0].candidates.len(), 2);
        assert!(both[0].destination.is_none());
        fs::remove_dir_all(base).unwrap();
    }
}
