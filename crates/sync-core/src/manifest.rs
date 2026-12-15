use crate::model::normalize_title_key;
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize)]
pub struct ManifestEntry {
    pub name: String,
    #[serde(default)]
    pub win: Vec<String>,
    #[serde(default)]
    pub linux: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RawManifestFile {
    #[serde(default)]
    by_steam_id: HashMap<String, ManifestEntry>,
    #[serde(default)]
    by_title: HashMap<String, ManifestEntry>,
}

#[derive(Clone, Debug, Default)]
pub struct SaveManifest {
    pub by_steam_id: HashMap<u32, ManifestEntry>,
    pub by_title: HashMap<String, ManifestEntry>,
    pub by_steam_title: HashMap<String, (u32, ManifestEntry)>,
}

impl SaveManifest {
    pub fn load_default() -> Self {
        let mut candidates = Vec::new();
        if let Some(p) = env::var_os("SAVESYNC_MANIFEST_PATH") {
            candidates.push(PathBuf::from(p));
        }
        if let Ok(exe) = env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("data/save_manifest.json.gz"));
                candidates.push(dir.join("../data/save_manifest.json.gz"));
                candidates.push(dir.join("save_manifest.json.gz"));
            }
        }
        candidates.push(PathBuf::from("data/save_manifest.json.gz"));

        for p in candidates {
            if p.is_file() {
                if let Ok(m) = Self::load_from_path(&p) {
                    return m;
                }
            }
        }
        Self::default()
    }

    pub fn load_from_path(path: &Path) -> std::io::Result<Self> {
        let f = fs::File::open(path)?;
        let dec = GzDecoder::new(f);
        let raw: RawManifestFile = serde_json::from_reader(dec)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        let mut by_steam_id = HashMap::with_capacity(raw.by_steam_id.len());
        let mut by_steam_title = HashMap::with_capacity(raw.by_steam_id.len());
        for (k, v) in raw.by_steam_id {
            if let Ok(appid) = k.parse::<u32>() {
                let norm = normalize_title_key(&v.name);
                if !norm.is_empty() {
                    by_steam_title.entry(norm).or_insert((appid, v.clone()));
                }
                by_steam_id.insert(appid, v);
            }
        }

        Ok(Self {
            by_steam_id,
            by_title: raw.by_title,
            by_steam_title,
        })
    }

    pub fn lookup_with_steam_id(
        &self,
        steam_app_id: Option<u32>,
        title: &str,
    ) -> Option<(Option<u32>, &ManifestEntry)> {
        if let Some(appid) = steam_app_id {
            if let Some(entry) = self.by_steam_id.get(&appid) {
                return Some((Some(appid), entry));
            }
        }
        let norm = normalize_title_key(title);
        if norm.is_empty() {
            return None;
        }
        if let Some((appid, entry)) = self.by_steam_title.get(&norm) {
            return Some((Some(*appid), entry));
        }
        self.by_title.get(&norm).map(|entry| (None, entry))
    }

    pub fn lookup(&self, steam_app_id: Option<u32>, title: &str) -> Option<&ManifestEntry> {
        self.lookup_with_steam_id(steam_app_id, title)
            .map(|(_, entry)| entry)
    }
}
