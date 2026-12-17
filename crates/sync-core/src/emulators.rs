use crate::{
    config::{is_link, AppPaths},
    snapshot::Selection,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

pub struct Entry {
    pub id: String,
    pub name: String,
    pub folder: Option<PathBuf>,
    pub details: Option<String>,
    pub candidates: Vec<PathBuf>,
}
fn dirs(p: &Path) -> Vec<PathBuf> {
    if !folder(p) {
        return vec![];
    }
    let mut v: Vec<_> = fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| !is_link(&m)))
        .collect();
    v.sort();
    v
}
fn folder(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link(&m))
}
fn name(p: &Path) -> &str {
    p.file_name().and_then(|s| s.to_str()).unwrap_or("")
}
fn hex(p: &Path, len: usize) -> bool {
    folder(p) && name(p).len() == len && name(p).bytes().all(|b| b.is_ascii_hexdigit())
}
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))[..32].to_string()
}
pub fn system(id: &str) -> Option<&str> {
    let key = id.strip_prefix("emu_")?.split_once('_')?.0;
    match key {
        "pcsx2" | "duckstation" | "dolphin" | "ppsspp" | "rpcs3" | "cemu" | "retroarch"
        | "yuzu" | "ryujinx" | "azahar" | "citra" | "melonds" | "mgba" | "vita3k" => Some(key),
        _ => None,
    }
}
pub fn single(id: &str) -> bool {
    id.starts_with("emu_") && id.split('_').nth(2) == Some("file")
}
pub fn matches(id: &str, exe: &str) -> bool {
    let Some(key) = system(id) else { return false };
    let exe = exe.to_ascii_lowercase();
    let stem = exe.trim_end_matches(".exe").trim_end_matches(".appimage");
    stem == key
        || stem.starts_with(&format!("{key}-"))
        || (key == "ppsspp" && stem.starts_with("ppssppwindows"))
        || (key == "ryujinx" && stem.starts_with("ryujinx."))
}
pub fn check(id: &str) -> io::Result<()> {
    if system(id).is_none() {
        return Ok(());
    }
    #[cfg(windows)]
    let active = crate::running::list_running_processes()
        .iter()
        .any(|p| matches(id, &p.exe_name));
    #[cfg(not(windows))]
    let active = dirs(Path::new("/proc"))
        .iter()
        .filter(|p| name(p).parse::<u32>().is_ok())
        .any(|p| {
            fs::read_to_string(p.join("comm")).is_ok_and(|v| matches(id, v.trim()))
                || fs::read_link(p.join("exe")).is_ok_and(|v| matches(id, name(&v)))
        });
    if active {
        Err(io::Error::other(
            "Close the emulator first / Cerrá el emulador primero",
        ))
    } else {
        Ok(())
    }
}
fn file_id(key: &str, file: &str) -> String {
    format!("emu_{key}_file_{}", digest(file))
}
pub fn selection(id: &str, dir: &Path) -> io::Result<Option<Selection>> {
    if !single(id) {
        return Ok(None);
    }
    let key = system(id).ok_or_else(|| io::Error::other("Unknown emulator"))?;
    let file = dirs(dir)
        .into_iter()
        .find(|p| p.is_file() && file_id(key, name(p)) == id && allowed(key, p))
        .ok_or_else(|| io::Error::other("Matching local card or save file required"))?;
    Ok(Some([name(&file).to_owned()].into_iter().collect()))
}
fn allowed(key: &str, p: &Path) -> bool {
    let ext = p
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    match key {
        "pcsx2" => ext == "ps2",
        "duckstation" => matches!(ext.as_str(), "mcd" | "mcr" | "mc"),
        "dolphin" => matches!(ext.as_str(), "raw" | "gci"),
        "retroarch" | "mgba" | "melonds" => matches!(ext.as_str(), "sav" | "srm" | "dsv" | "mcr"),
        _ => false,
    }
}
fn field(raw: &[u8]) -> String {
    let end = raw.iter().position(|&v| v == 0).unwrap_or(raw.len());
    raw[..end]
        .iter()
        .filter_map(|&b| (b.is_ascii_graphic() || b == 32).then_some(b as char))
        .collect::<String>()
        .trim()
        .to_string()
}
// Read only directory entries. The synchronizer always transfers the original blob.
fn contents(raw: &[u8]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    if raw.starts_with(b"MC") && raw.len() == 131072 {
        for i in 1..16 {
            let entry = &raw[i * 128..][..128];
            if entry[0] != 0x51 {
                continue;
            }
            let title = &raw[i * 8192 + 4..][..64];
            let mut decoded = String::new();
            for pair in title.chunks_exact(2) {
                if pair[0] == 0 {
                    break;
                }
                match pair {
                    [0x82, b] if (0x4f..=0x58).contains(b) => {
                        decoded.push((b - 0x4f + b'0') as char)
                    }
                    [0x82, b] if (0x60..=0x79).contains(b) => {
                        decoded.push((b - 0x60 + b'A') as char)
                    }
                    [0x82, b] if (0x81..=0x9a).contains(b) => {
                        decoded.push((b - 0x81 + b'a') as char)
                    }
                    [0x81, 0x40] => decoded.push(' '),
                    _ => {}
                }
            }
            names.insert(if decoded.len() > 2 {
                decoded
            } else {
                field(&entry[10..30])
            });
        }
    } else if raw.starts_with(b"Sony PS2 Memory Card Format") {
        let stride = if raw.len() % 528 == 0 { 528 } else { 512 };
        for page in raw.chunks_exact(stride) {
            let mode = u16::from_le_bytes([page[0], page[1]]);
            if mode & 0x8020 == 0x8020 {
                let code = field(&page[64..96]);
                if code.starts_with('B') && code.len() >= 8 {
                    names.insert(code);
                }
            }
        }
    } else if raw.len() >= 524288 && raw.len().is_power_of_two() {
        let a = u16::from_be_bytes([raw[0x3ffa], raw[0x3ffb]]);
        let b = u16::from_be_bytes([raw[0x5ffa], raw[0x5ffb]]);
        let off = if b > a { 0x4000 } else { 0x2000 };
        for entry in raw[off..off + 127 * 64].chunks_exact(64) {
            if entry[..6].iter().all(u8::is_ascii_alphanumeric) {
                names.insert(format!("{} · {}", field(&entry[..6]), field(&entry[8..40])));
            }
        }
    }
    names.remove("");
    names
}
fn card_label(file: &Path) -> Option<String> {
    let size = fs::metadata(file).ok()?.len();
    if size > 70 * 1024 * 1024 {
        return None;
    }
    let mut raw = Vec::new();
    fs::File::open(file)
        .ok()?
        .take(size)
        .read_to_end(&mut raw)
        .ok()?;
    let list = contents(&raw)
        .into_iter()
        .take(127)
        .collect::<Vec<_>>()
        .join("\n");
    (!list.is_empty()).then_some(list)
}
fn add(
    out: &mut BTreeMap<String, Entry>,
    id: String,
    title: String,
    path: PathBuf,
    details: Option<String>,
) {
    let e = out.entry(id.clone()).or_insert_with(|| Entry {
        id,
        name: title,
        folder: Some(path.clone()),
        details,
        candidates: vec![],
    });
    if !e.candidates.contains(&path) {
        e.candidates.push(path);
    }
    if e.candidates.len() > 1 {
        e.folder = None;
    }
}
fn files(out: &mut BTreeMap<String, Entry>, key: &str, dir: &Path, background: bool) {
    let mut index = 0;
    for p in dirs(dir)
        .into_iter()
        .filter(|p| p.is_file() && allowed(key, p))
    {
        let stem = p.file_stem().unwrap_or_default().to_string_lossy();
        let shared = matches!(key, "pcsx2" | "duckstation" | "dolphin")
            && !name(&p).to_lowercase().ends_with(".gci");
        let title = if shared {
            index += 1;
            format!("Memory Card {index} · {stem}")
        } else {
            stem.to_string()
        };
        let detail = if shared && !background {
            card_label(&p)
        } else {
            None
        };
        add(
            out,
            file_id(key, name(&p)),
            format!("{key} · {title}"),
            dir.to_owned(),
            detail,
        );
    }
}
// Parse just TITLE from a bounded PARAM.SFO; offsets are relative to the two tables.
fn sfo(dir: &Path) -> Option<String> {
    let path = dir.join("PARAM.SFO");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || is_link(&meta) || meta.len() > 65536 {
        return None;
    }
    let b = fs::read(path).ok()?;
    if !b.starts_with(b"\0PSF") {
        return None;
    }
    let word = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
    for i in 0..word(16)?.min(256) {
        let pos = 20 + 16 * i;
        let key = word(8)? + (word(pos)? & 65535);
        if b.get(key..key + 6) == Some(b"TITLE\0") {
            let start = word(12)? + word(pos + 12)?;
            let data = b.get(start..start + word(pos + 4)?.min(256))?;
            let title = std::str::from_utf8(data)
                .ok()?
                .trim_end_matches('\0')
                .trim();
            return (!title.is_empty() && !title.chars().any(char::is_control))
                .then(|| title.to_owned());
        }
    }
    None
}
pub fn validate(paths: &AppPaths, id: &str, dir: &Path) -> io::Result<()> {
    if system(id).is_some()
        && !discover(paths, true)
            .iter()
            .any(|entry| entry.id == id && entry.candidates.iter().any(|p| p == dir))
    {
        return Err(io::Error::other("Choose the detected save folder for this emulator / Elegí la carpeta detectada para este emulador"));
    }
    Ok(())
}
fn scan(out: &mut BTreeMap<String, Entry>, key: &str, root: &Path, background: bool) {
    if !folder(root) {
        return;
    }
    let leaf = |out: &mut BTreeMap<String, Entry>, p: PathBuf, code: String| {
        let title = if matches!(key, "ppsspp" | "rpcs3" | "vita3k") {
            sfo(&p).map(|n| format!("{n} · {code}"))
        } else if matches!(key, "yuzu" | "ryujinx") {
            crate::eden::catalog(&code)
        } else {
            None
        }
        .unwrap_or_else(|| code.clone());
        add(
            out,
            format!("emu_{key}_dir_{}", digest(&code)),
            format!("{key} · {title}"),
            p,
            None,
        );
    };
    match key {
        "pcsx2" => files(out, key, &root.join("memcards"), background),
        "duckstation" => files(out, key, &root.join("memcards"), background),
        "dolphin" => {
            let gc = root.join("GC");
            files(out, key, &gc, background);
            for region in dirs(&gc) {
                files(out, key, &region, background);
                for slot in dirs(&region) {
                    files(out, key, &slot, background);
                }
            }
        }
        "retroarch" | "mgba" | "melonds" => {
            let saves = root.join("saves");
            files(out, key, &saves, background);
            for core in dirs(&saves) {
                files(out, key, &core, background);
            }
        }
        "yuzu" => {
            for user in dirs(&root.join("nand/user/save/0000000000000000"))
                .into_iter()
                .filter(|p| hex(p, 32))
            {
                for title in dirs(&user).into_iter().filter(|p| hex(p, 16)) {
                    let id = name(&title).to_ascii_uppercase();
                    leaf(out, title, id);
                }
            }
        }
        "ryujinx" => {
            for save in dirs(&root.join("bis/user/save"))
                .into_iter()
                .filter(|p| hex(p, 16))
            {
                let mut meta = [0; 32];
                let path = save.join("ExtraData0");
                if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && !is_link(&m))
                    || fs::File::open(path)
                        .and_then(|mut f| f.read_exact(&mut meta))
                        .is_err()
                {
                    continue;
                }
                let code = format!("{:016X}", u64::from_le_bytes(meta[..8].try_into().unwrap()));
                if !code.starts_with("0100") {
                    continue;
                }
                let active = save.join("0");
                if folder(&active) && !dirs(&active).is_empty() {
                    leaf(out, active, code);
                }
            }
        }
        "ppsspp" => {
            for base in ["PSP/SAVEDATA", "SAVEDATA", "memstick/PSP/SAVEDATA"] {
                for p in dirs(&root.join(base))
                    .into_iter()
                    .filter(|p| folder(p) && p.join("PARAM.SFO").is_file())
                {
                    let code = name(&p).to_owned();
                    leaf(out, p, code);
                }
            }
        }
        "rpcs3" | "vita3k" => {
            let (base, suffix) = if key == "rpcs3" {
                ("dev_hdd0/home", "savedata")
            } else {
                ("ux0/user", "savedata")
            };
            for user in dirs(&root.join(base)).into_iter().filter(|p| folder(p)) {
                for p in dirs(&user.join(suffix)).into_iter().filter(|p| folder(p)) {
                    let code = name(&p).to_owned();
                    leaf(out, p, code);
                }
            }
        }
        "cemu" => {
            for p in dirs(&root.join("mlc01/usr/save/00050000"))
                .into_iter()
                .filter(|p| hex(p, 8))
            {
                for user in dirs(&p.join("user")).into_iter().filter(|p| hex(p, 8)) {
                    leaf(out, user, name(&p).to_owned());
                }
            }
        }
        "azahar" | "citra" => {
            for a in dirs(&root.join("sdmc/Nintendo 3DS"))
                .into_iter()
                .filter(|p| hex(p, 32))
            {
                for b in dirs(&a).into_iter().filter(|p| hex(p, 32)) {
                    for p in dirs(&b.join("title/00040000"))
                        .into_iter()
                        .filter(|p| hex(p, 8))
                    {
                        let save = p.join("data/00000001");
                        if folder(&save) {
                            leaf(out, save, name(&p).to_owned());
                        }
                    }
                }
            }
        }
        _ => {}
    }
}
pub fn discover(paths: &AppPaths, background: bool) -> Vec<Entry> {
    if !paths.discover_emulators {
        return vec![];
    }
    let mut out = BTreeMap::new();
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut bases = BTreeSet::new();
    if let Some(h) = home {
        for sub in [
            "Documents",
            ".local/share",
            ".config",
            "Emulation/saves",
            "Emulation/storage",
        ] {
            bases.insert(h.join(sub));
        }
        #[cfg(not(windows))]
        for app in dirs(&h.join(".var/app")) {
            bases.insert(app.join("data"));
            bases.insert(app.join("config"));
        }
    }
    if let Some(docs) = crate::discovery::documents_folder() {
        bases.insert(docs);
    }
    if let Ok(cfg) = paths.load_config() {
        for base in cfg.game_roots {
            bases.insert(PathBuf::from(base));
        }
    }
    for k in [
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
    ] {
        if let Some(v) = env::var_os(k) {
            bases.insert(v.into());
        }
    }
    for base in bases {
        for (key, label) in [
            ("pcsx2", "PCSX2"),
            ("duckstation", "DuckStation"),
            ("dolphin", "Dolphin Emulator"),
            ("dolphin", "dolphin-emu"),
            ("ppsspp", "PPSSPP"),
            ("rpcs3", "RPCS3"),
            ("cemu", "Cemu"),
            ("ryujinx", "Ryujinx"),
            ("yuzu", "yuzu"),
            ("azahar", "Azahar"),
            ("citra", "Citra"),
            ("vita3k", "Vita3K"),
            ("retroarch", "RetroArch"),
            ("melonds", "melonDS"),
            ("mgba", "mGBA"),
        ] {
            scan(&mut out, key, &base.join(label), background);
            #[cfg(not(windows))]
            if key != label {
                scan(&mut out, key, &base.join(key), background);
            }
        }
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_directories() {
        let mut ps2 = vec![0u8; 528 * 5];
        let magic = b"Sony PS2 Memory Card Format";
        ps2[..magic.len()].copy_from_slice(magic);
        for (page, serial) in [(1, b"BASLUS-12345"), (2, b"BASLUS-56789")] {
            ps2[page * 528..page * 528 + 2].copy_from_slice(&0x8020u16.to_le_bytes());
            ps2[page * 528 + 64..page * 528 + 76].copy_from_slice(serial);
        }
        assert_eq!(contents(&ps2).len(), 2);
        let mut gc = vec![255; 524288];
        gc[0x2000..0x2006].copy_from_slice(b"GABC01");
        gc[0x2040..0x2046].copy_from_slice(b"GDEF01");
        assert_eq!(contents(&gc).len(), 2);
    }
    #[test]
    fn layouts() {
        let root = env::temp_dir().join(format!("SaveSync-layouts-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for (key,file) in [
 ("pcsx2","memcards/Mcd001.ps2"),("dolphin","GC/MemoryCardA.USA.raw"),("duckstation","memcards/shared.mcd"),
 ("ppsspp","PSP/SAVEDATA/ULUS12345/PARAM.SFO"),("rpcs3","dev_hdd0/home/00000001/savedata/ABC/PARAM.SFO"),
 ("vita3k","ux0/user/00/savedata/ABC/slot"),("cemu","mlc01/usr/save/00050000/01234567/user/80000001/slot"),
 ("mgba","saves/Title.sav"),("melonds","saves/Title.dsv"),("retroarch","saves/Core/Title.srm"),
 ("yuzu","nand/user/save/0000000000000000/11111111111111111111111111111111/010069401ADB8000/slot"),
 ("ryujinx","bis/user/save/0000000000000001/0/slot"),
 ("citra","sdmc/Nintendo 3DS/11111111111111111111111111111111/22222222222222222222222222222222/title/00040000/01234567/data/00000001/slot"),
 ("azahar","sdmc/Nintendo 3DS/11111111111111111111111111111111/22222222222222222222222222222222/title/00040000/01234567/data/00000001/slot")
 ]{
 let base=root.join(key);let path=base.join(file);
 fs::create_dir_all(path.parent().unwrap()).unwrap();fs::write(&path,b"demo").unwrap();
 if key=="ryujinx"{let mut metadata=[0;32];metadata[..8].copy_from_slice(&0x010069401ADB8000u64.to_le_bytes());fs::write(base.join("bis/user/save/0000000000000001/ExtraData0"),metadata).unwrap();}
 let mut results=BTreeMap::new();scan(&mut results,key,&base,false);assert_eq!(results.len(),1,"{key}");
 let entry=results.values().next().unwrap();assert_eq!(system(&entry.id),Some(key));assert!(entry.folder.is_some());
 }
        fs::remove_dir_all(root).unwrap();
    }
}
