use crate::{
    config::{write_atomic, AppPaths},
    model::{GameRecord, SyncDirection},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, io};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Preferences {
    pub enabled: bool,
    pub favorites: bool,
    pub startup: bool,
    pub refresh: bool,
    pub periodic: bool,
    pub exit: bool,
    pub notify: bool,
    pub excluded: BTreeSet<String>,
    pub login: bool,
    pub minimized: bool,
    pub tray: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            favorites: true,
            startup: true,
            refresh: true,
            periodic: true,
            exit: true,
            notify: true,
            excluded: BTreeSet::new(),
            login: false,
            minimized: false,
            tray: false,
        }
    }
}
impl Preferences {
    pub fn load(p: &AppPaths) -> io::Result<Self> {
        match fs::read(p.data_dir.join("automatic.json")) {
            Ok(b) => Ok(serde_json::from_slice(&b)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    pub fn save(&self, p: &AppPaths) -> io::Result<()> {
        write_atomic(
            &p.data_dir.join("automatic.json"),
            &serde_json::to_vec(self)?,
        )
    }
    pub fn accepts(&self, id: &str, favorite: bool, hidden: bool) -> bool {
        self.enabled && !hidden && (!self.favorites || favorite) && !self.excluded.contains(id)
    }
    pub fn eligible(&self, g: &GameRecord) -> bool {
        g.save_path.is_some() && self.accepts(&g.game_id, g.is_favorite, g.is_hidden)
    }
}
// A runtime can own several save records. Keep their histories and filters independent.
pub fn runtime_ids(game: &GameRecord) -> impl Iterator<Item = u32> {
    [game.steam_app_id, game.shortcut_app_id]
        .into_iter()
        .flatten()
}
pub fn allowed(direction: SyncDirection, exit: bool) -> bool {
    direction == SyncDirection::Upload || (!exit && direction == SyncDirection::Download)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opt_in_and_exclusion() {
        let mut p = Preferences::default();
        assert!(!p.accepts("a", true, false));
        p.enabled = true;
        assert!(!p.accepts("a", false, false));
        assert!(p.accepts("a", true, false));
        p.favorites = false;
        assert!(p.accepts("a", false, false));
        p.excluded.insert("a".into());
        assert!(!p.accepts("a", true, false));
        assert!(!p.accepts("b", true, true));
    }
    #[test]
    fn exit_only_uploads() {
        use SyncDirection::*;
        for d in [Conflict, Unverified, NoSaveFound, UpToDate, Download] {
            assert!(!allowed(d, true))
        }
        assert!(allowed(Upload, true));
        assert!(allowed(Download, false));
    }
}
