use savesync_core::backup::{delete_backup, get_backup_info};
use savesync_core::config::{apply_device_profile, apply_shared_config, AppPaths};
use savesync_core::covers::{clean_cover_query, resolve_local_cover};
use savesync_core::discovery::discover_games;
use savesync_core::manifest::{ManifestEntry, SaveManifest};
use savesync_core::model::{
    CustomGameEntry, DeviceConfigBackup, GameRecord, RemoteSaveManifest, SharedConfigBackup,
    SyncDirection, SyncMode, UserConfig,
};
use savesync_core::running::{detect_running_game_ids, RunningProcess};
use savesync_core::snapshot::unpack_save_archive_safe;
use savesync_core::steam::SteamEnvironment;
use savesync_core::sync::{
    decide_sync, restore_game_backup, sync_all_games, sync_single_game, CloudBackend,
};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

struct MockCloud {
    root: PathBuf,
    manifests: Mutex<BTreeMap<String, RemoteSaveManifest>>,
}

impl MockCloud {
    fn new(root: PathBuf) -> Self {
        fs::create_dir_all(&root).unwrap();
        Self {
            root,
            manifests: Mutex::new(BTreeMap::new()),
        }
    }
}

impl CloudBackend for MockCloud {
    fn list_remote_manifests(&self) -> io::Result<BTreeMap<String, RemoteSaveManifest>> {
        Ok(self.manifests.lock().unwrap().clone())
    }

    fn upload_snapshot(
        &self,
        game_id: &str,
        archive_path: &Path,
        manifest: &RemoteSaveManifest,
    ) -> io::Result<()> {
        let gdir = self.root.join(game_id);
        fs::create_dir_all(&gdir)?;
        fs::copy(archive_path, gdir.join("snapshot.tar.gz"))?;
        self.manifests
            .lock()
            .unwrap()
            .insert(game_id.to_owned(), manifest.clone());
        Ok(())
    }

    fn download_snapshot(&self, game_id: &str, dest_archive: &Path) -> io::Result<()> {
        let src = self.root.join(game_id).join("snapshot.tar.gz");
        fs::copy(src, dest_archive)?;
        Ok(())
    }

    fn delete_cloud_game(&self, game_id: &str) -> io::Result<()> {
        self.manifests.lock().unwrap().remove(game_id);
        let gdir = self.root.join(game_id);
        if gdir.exists() {
            fs::remove_dir_all(gdir)?;
        }
        Ok(())
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let mut rnd = [0_u8; 8];
    getrandom::fill(&mut rnd).unwrap();
    let p = std::env::temp_dir().join(format!(
        "savesync_test_{name}_{:016x}",
        u64::from_ne_bytes(rnd)
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn sync_skips_identical_and_picks_newest_with_single_backup() {
    let root = temp_dir("sync_newest");
    let pc_paths = AppPaths::from_root(root.join("pc-data")).unwrap();
    let deck_paths = AppPaths::from_root(root.join("deck-data")).unwrap();
    let cloud = MockCloud::new(root.join("cloud"));

    let pc_save = root.join("pc-game/save");
    let deck_save = root.join("deck-game/save");
    fs::create_dir_all(&pc_save).unwrap();
    fs::create_dir_all(&deck_save).unwrap();

    // PC creates save v1 -> upload
    fs::write(pc_save.join("slot1.dat"), b"PC_SAVE_V1").unwrap();
    let pc_rec = GameRecord {
        game_id: "steam_367520".into(),
        name: "Hollow Knight".into(),
        steam_app_id: Some(367520),
        shortcut_app_id: None,
        alt_name: None,
        cover_path: None,
        install_dir: None,
        proton_prefix: None,
        source: savesync_core::model::SaveSourceKind::SteamAuto,
        save_path: Some(pc_save.to_string_lossy().into()),
        manual_path: None,
        candidate_paths: vec![],
        local: None,
        remote: None,
        backup: None,
        planned_direction: SyncDirection::Upload,
        is_favorite: false,
        is_hidden: false,
        has_custom_name: false,
    };

    let out1 = sync_single_game(&pc_paths, &cloud, &pc_rec, SyncMode::Auto).unwrap();
    assert_eq!(out1.direction, SyncDirection::Upload);
    assert!(out1.replaced);

    // PC syncs again -> identical hash -> UpToDate (no transfer)
    let mut pc_rec_synced = pc_rec.clone();
    pc_rec_synced.remote = out1.remote.clone();
    let out_same = sync_single_game(&pc_paths, &cloud, &pc_rec_synced, SyncMode::Auto).unwrap();
    assert_eq!(out_same.direction, SyncDirection::UpToDate);
    assert!(!out_same.replaced);

    // Deck has an older save -> downloads PC save and creates Deck single-slot backup
    fs::write(deck_save.join("slot1.dat"), b"DECK_OLD_SAVE").unwrap();
    // Explicitly stamp deck's file to an earlier mtime than PC's uploaded manifest
    let earlier = UNIX_EPOCH + std::time::Duration::from_millis(out1.remote.as_ref().unwrap().latest_mtime_ms - 5_000);
    fs::File::options()
        .write(true)
        .open(deck_save.join("slot1.dat"))
        .unwrap()
        .set_modified(earlier)
        .unwrap();

    let deck_rec = GameRecord {
        game_id: "steam_367520".into(),
        name: "Hollow Knight".into(),
        steam_app_id: Some(367520),
        shortcut_app_id: None,
        alt_name: None,
        cover_path: None,
        install_dir: None,
        proton_prefix: None,
        source: savesync_core::model::SaveSourceKind::SteamAuto,
        save_path: Some(deck_save.to_string_lossy().into()),
        manual_path: None,
        candidate_paths: vec![],
        local: None,
        remote: out1.remote.clone(),
        backup: None,
        planned_direction: SyncDirection::Download,
        is_favorite: false,
        is_hidden: false,
        has_custom_name: false,
    };
    let mut inconsistent = deck_rec.clone();
    inconsistent.remote.as_mut().unwrap().content_sha256 = "0".repeat(64);
    assert!(sync_single_game(&deck_paths, &cloud, &inconsistent, SyncMode::ForceDownload).is_err());
    assert_eq!(fs::read(deck_save.join("slot1.dat")).unwrap(), b"DECK_OLD_SAVE");
    assert!(get_backup_info(&deck_paths, "steam_367520").unwrap().is_none());
    let initial = sync_single_game(&deck_paths, &cloud, &deck_rec, SyncMode::Auto).unwrap();
    assert_eq!(initial.direction, SyncDirection::Unverified);
    assert!(!initial.replaced);
    let dl1 = sync_single_game(&deck_paths, &cloud, &deck_rec, SyncMode::ForceDownload).unwrap();
    assert_eq!(dl1.direction, SyncDirection::Download);
    assert!(dl1.backup_created);
    assert_eq!(fs::read(deck_save.join("slot1.dat")).unwrap(), b"PC_SAVE_V1");

    // Verify backup holds DECK_OLD_SAVE
    let b1 = get_backup_info(&deck_paths, "steam_367520").unwrap().unwrap();
    assert_eq!(b1.file_count, 1);

    // Restore backup on Deck -> restores DECK_OLD_SAVE and swaps PC_SAVE_V1 into backup
    let restored = restore_game_backup(&deck_paths, &deck_rec).unwrap();
    assert!(restored.replaced);
    assert_eq!(fs::read(deck_save.join("slot1.dat")).unwrap(), b"DECK_OLD_SAVE");

    // Verify single-slot backup now contains PC_SAVE_V1 (not multiple old archives left behind)
    let backup_dir = deck_paths.backups_dir.join("steam_367520");
    let entries: Vec<_> = fs::read_dir(&backup_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(entries.len(), 2); // latest.tar.gz + latest.json only
    assert!(entries.contains(&"latest.tar.gz".to_string()));
    assert!(entries.contains(&"latest.json".to_string()));

    // Restore again brings back PC_SAVE_V1 cleanly
    restore_game_backup(&deck_paths, &deck_rec).unwrap();
    assert_eq!(fs::read(deck_save.join("slot1.dat")).unwrap(), b"PC_SAVE_V1");

    // Delete backup & delete cloud
    delete_backup(&deck_paths, "steam_367520").unwrap();
    assert!(get_backup_info(&deck_paths, "steam_367520").unwrap().is_none());
    cloud.delete_cloud_game("steam_367520").unwrap();
    assert!(cloud.list_remote_manifests().unwrap().is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn discovery_parses_steam_and_manual_override_and_sync_all() {
    let root = temp_dir("discovery");
    let data_dir = root.join("app-data");
    let paths = AppPaths::from_root(data_dir).unwrap();

    // Mock Steam library with appmanifest_1145360.acf (Hades)
    let steam_root = root.join("Steam");
    let steamapps = steam_root.join("steamapps");
    let compat_pfx = steamapps.join("compatdata/1145360/pfx/drive_c/users/steamuser/Documents/Saved Games/Hades");
    fs::create_dir_all(&compat_pfx).unwrap();
    fs::write(compat_pfx.join("Profile1.sav"), b"HADES_SAVE_1").unwrap();
    fs::write(
        steamapps.join("appmanifest_1145360.acf"),
        r#"
"AppState"
{
    "appid" "1145360"
    "name" "Hades"
    "installdir" "Hades"
}
"#,
    )
    .unwrap();

    let mut by_steam = std::collections::HashMap::new();
    by_steam.insert(
        1145360,
        ManifestEntry {
            name: "Hades".into(),
            win: if cfg!(windows) { vec![compat_pfx.to_string_lossy().into_owned()] } else { vec!["<winDocuments>/Saved Games/Hades".into()] },
            linux: vec![],
        },
    );
    let manifest = SaveManifest {
        by_steam_id: by_steam,
        by_title: Default::default(),
        by_steam_title: Default::default(),
    };
    let steam = SteamEnvironment::from_roots(vec![steam_root]);
    let cloud = MockCloud::new(root.join("cloud"));

    // Add a custom non-Steam game manually
    let custom_dir = root.join("nonsteam/save");
    fs::create_dir_all(&custom_dir).unwrap();
    fs::write(custom_dir.join("auto.sav"), b"CUSTOM_SAVE").unwrap();
    paths
        .add_or_update_custom_game(CustomGameEntry {
            game_id: "custom_engage".into(),
            name: "Engage Recomp".into(),
            save_path: custom_dir.to_string_lossy().into(),
            steam_app_id: None,
        })
        .unwrap();

    let games = discover_games(&paths, &manifest, &steam, &BTreeMap::new()).unwrap();
    assert_eq!(games.len(), 2);
    let hades = games.iter().find(|g| g.game_id == "steam_1145360").unwrap();
    assert!(hades.local.is_some());
    assert_eq!(hades.planned_direction, SyncDirection::Upload);

    // Sync All uploads both Hades & Engage Recomp
    let report = sync_all_games(&paths, &cloud, &games);
    assert_eq!(report.uploaded, 2);
    assert!(report.errors.is_empty());

    // Override Hades path manually
    let override_dir = root.join("hades_manual");
    fs::create_dir_all(&override_dir).unwrap();
    paths.set_manual_path("steam_1145360", &override_dir).unwrap();
    let remote = cloud.list_remote_manifests().unwrap();
    let games2 = discover_games(&paths, &manifest, &steam, &remote).unwrap();
    let hades2 = games2.iter().find(|g| g.game_id == "steam_1145360").unwrap();
    assert_eq!(hades2.save_path.as_deref(), Some(override_dir.to_string_lossy().as_ref()));
    assert_eq!(hades2.planned_direction, SyncDirection::Download);

    // Reject path traversal tar check
    let dummy_tar = root.join("bad.tar.gz");
    {
        let f = fs::File::create(&dummy_tar).unwrap();
        let enc = flate2::write::GzEncoder::new(f, flate2::Compression::default());
        let mut tar = tar::Builder::new(enc);
        let mut hdr = tar::Header::new_gnu();
        let bad_name = b"../evil.txt";
        hdr.as_gnu_mut().unwrap().name[..bad_name.len()].copy_from_slice(bad_name);
        hdr.set_size(3);
        hdr.set_mode(0o644);
        hdr.set_cksum();
        tar.append(&hdr, b"bad".as_slice()).unwrap();
        tar.finish().unwrap();
    }
    assert!(unpack_save_archive_safe(&dummy_tar, &root.join("unpack_bad")).is_err());
    assert_eq!(
        decide_sync(None, None, SyncMode::Auto),
        SyncDirection::NoSaveFound
    );

    let _ = fs::remove_dir_all(&root);
}

fn push_vdf_str(buf: &mut Vec<u8>, key: &str, val: &str) {
    buf.push(0x01);
    buf.extend_from_slice(key.as_bytes());
    buf.push(0);
    buf.extend_from_slice(val.as_bytes());
    buf.push(0);
}

fn push_vdf_u32(buf: &mut Vec<u8>, key: &str, val: u32) {
    buf.push(0x02);
    buf.extend_from_slice(key.as_bytes());
    buf.push(0);
    buf.extend_from_slice(&val.to_le_bytes());
}

#[test]
fn discovers_non_steam_game_roots_with_shortcuts_and_in_folder_saves() {
    let root = temp_dir("nonsteam_roots");
    let data_dir = root.join("app-data");
    let paths = AppPaths::from_root(data_dir).unwrap();

    // Create two non-Steam games inside a user game root
    let games_root = root.join("Juegos");
    let visions_dir = games_root.join("Visions of Mana");
    fs::create_dir_all(&visions_dir).unwrap();

    let recomp_save = games_root.join("MyRecomp/save");
    fs::create_dir_all(&recomp_save).unwrap();
    fs::write(recomp_save.join("slot1.sav"), b"RECOMP_SAVE").unwrap();

    let ue_save = games_root.join("UnrealTest/GameUE/Saved/SaveGames");
    fs::create_dir_all(&ue_save).unwrap();
    fs::write(ue_save.join("save0.sav"), b"UE_SAVE").unwrap();

    // Create a mock Steam environment with a binary shortcuts.vdf pointing to Visions of Mana
    // and another shortcut named "Darkest Dungeon II" whose Proton prefix has an unrelated "ark" dir.
    let steam_root = root.join("Steam");
    let uid_cfg = steam_root.join("userdata/110121690/config");
    fs::create_dir_all(&uid_cfg).unwrap();

    let visions_appid: u32 = 3747629585;
    let visions_save = steam_root
        .join("steamapps/compatdata")
        .join(visions_appid.to_string())
        .join("pfx/drive_c/users/steamuser/Documents/My Games/Visions of Mana/Saved/SaveGames");
    fs::create_dir_all(&visions_save).unwrap();
    fs::write(visions_save.join("Game00.sav"), b"VOM_SAVE").unwrap();

    let dd2_appid: u32 = 1940340;
    let dd2_install = steam_root.join("steamapps/common/Darkest Dungeon II");
    fs::create_dir_all(&dd2_install).unwrap();
    fs::write(
        steam_root.join("steamapps/appmanifest_1940340.acf"),
        r#"
"AppState"
{
    "appid" "1940340"
    "name" "Darkest Dungeon II"
    "installdir" "Darkest Dungeon II"
}
"#,
    )
    .unwrap();
    let dd2_unrelated_ark = steam_root
        .join("steamapps/compatdata")
        .join(dd2_appid.to_string())
        .join("pfx/drive_c/users/steamuser/AppData/Roaming/ark");
    fs::create_dir_all(&dd2_unrelated_ark).unwrap();
    fs::write(dd2_unrelated_ark.join("unrelated.dat"), b"ARK").unwrap();

    let mut vdf = Vec::new();
    vdf.push(0x00);
    vdf.extend_from_slice(b"shortcuts\0");
    vdf.push(0x00);
    vdf.extend_from_slice(b"0\0");
    push_vdf_u32(&mut vdf, "appid", visions_appid);
    push_vdf_str(&mut vdf, "AppName", "Visions of Mana");
    push_vdf_str(
        &mut vdf,
        "Exe",
        &format!("\"{}\"", visions_dir.join("VisionsofMana.exe").display()),
    );
    push_vdf_str(
        &mut vdf,
        "StartDir",
        &format!("\"{}\"", visions_dir.display()),
    );
    vdf.push(0x08);
    vdf.push(0x08);
    fs::write(uid_cfg.join("shortcuts.vdf"), vdf).unwrap();

    let mut by_steam = std::collections::HashMap::new();
    let vom_entry = ManifestEntry {
        name: "Visions of Mana".into(),
        win: if cfg!(windows) { vec![visions_save.to_string_lossy().into_owned()] } else { vec!["<winDocuments>/My Games/Visions of Mana/Saved/SaveGames".into()] },
        linux: vec![],
    };
    by_steam.insert(2490990, vom_entry.clone());
    let mut by_steam_title = std::collections::HashMap::new();
    by_steam_title.insert("visionsofmana".into(), (2490990, vom_entry));

    let manifest = SaveManifest {
        by_steam_id: by_steam,
        by_title: Default::default(),
        by_steam_title,
    };

    let steam = SteamEnvironment::from_roots(vec![steam_root]);
    assert_eq!(steam.shortcuts.len(), 1);
    assert!(steam.shortcuts[0].proton_prefix.is_some());

    paths.add_game_root(&games_root).unwrap();
    // Adding same folder again must deduplicate
    paths.add_game_root(&games_root).unwrap();
    assert_eq!(paths.game_roots().unwrap().len(), 1);

    let games = discover_games(&paths, &manifest, &steam, &BTreeMap::new()).unwrap();

    // Darkest Dungeon II must NOT falsely match "ark"
    let dd2 = games.iter().find(|g| g.game_id == "steam_1940340").unwrap();
    assert_eq!(dd2.save_path, None);
    assert_eq!(
        dd2.proton_prefix.as_deref().map(Path::new),
        steam.games.iter().find(|g| g.app_id == dd2_appid).unwrap().proton_prefix.as_deref()
    );
    assert!(dd2.proton_prefix.is_some());

    // Visions of Mana must map to canonical Steam manifest ID "steam_2490990" and find save inside shortcut Proton prefix
    let vom = games.iter().find(|g| g.game_id == "steam_2490990").unwrap();
    assert_eq!(vom.proton_prefix.as_deref().map(Path::new), steam.shortcuts[0].proton_prefix.as_deref());
    assert_eq!(vom.source, savesync_core::model::SaveSourceKind::FolderAuto);
    assert_eq!(vom.local.as_ref().unwrap().file_count, 1);

    // Non-manifest games must map to folder_<slug> and find in-folder saves
    let recomp = games.iter().find(|g| g.game_id == "folder_myrecomp").unwrap();
    assert!(recomp.proton_prefix.is_none());
    assert_eq!(recomp.source, savesync_core::model::SaveSourceKind::FolderHeuristic);
    assert_eq!(recomp.local.as_ref().unwrap().file_count, 1);

    let ue = games.iter().find(|g| g.game_id == "folder_unrealtest").unwrap();
    assert_eq!(ue.source, savesync_core::model::SaveSourceKind::FolderHeuristic);
    assert_eq!(ue.local.as_ref().unwrap().file_count, 1);

    // Removing the game root hides folder-discovered games again
    paths.remove_game_root(&paths.game_roots().unwrap()[0]).unwrap();
    assert!(paths.game_roots().unwrap().is_empty());
    let games_after = discover_games(&paths, &manifest, &steam, &BTreeMap::new()).unwrap();
    assert!(!games_after.iter().any(|g| g.game_id == "folder_myrecomp"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn covers_resolve_local_and_custom_game_without_path_works() {
    let root = temp_dir("covers_custom");
    let data_dir = root.join("app-data");
    let paths = AppPaths::from_root(data_dir).unwrap();

    assert_eq!(
        clean_cover_query("Fire Emblem: Engage Recomp v0.3.3"),
        "Fire Emblem: Engage"
    );
    assert_eq!(
        clean_cover_query("FE3H-Deck-Recomp"),
        "FE3H"
    );

    let steam_root = root.join("Steam");
    let grid_dir = steam_root.join("userdata/110121690/config/grid");
    fs::create_dir_all(&grid_dir).unwrap();
    let grid_img = grid_dir.join("3747629585p.png");
    fs::write(&grid_img, b"\x89PNG\r\n\x1a\nFAKEPNG").unwrap();

    let steam = SteamEnvironment::from_roots(vec![steam_root]);
    let found_grid = resolve_local_cover(&paths, &steam, "folder_visions", None, Some(3747629585));
    assert_eq!(found_grid.as_deref(), Some(grid_img.as_path()));

    let cached_img = paths.covers_dir.join("custom_test.jpg");
    fs::write(&cached_img, b"\xff\xd8\xff\xe0FAKEJPG").unwrap();
    let found_cached = resolve_local_cover(&paths, &steam, "custom_test", None, None);
    assert_eq!(found_cached.as_deref(), Some(cached_img.as_path()));

    paths
        .add_or_update_custom_game(CustomGameEntry {
            game_id: "custom_test".into(),
            name: "Custom Test".into(),
            save_path: String::new(),
            steam_app_id: None,
        })
        .unwrap();
    let games = discover_games(&paths, &SaveManifest::default(), &steam, &BTreeMap::new()).unwrap();
    let rec = games.iter().find(|g| g.game_id == "custom_test").unwrap();
    assert_eq!(rec.save_path, None);
    assert_eq!(
        rec.cover_path.as_deref(),
        Some(cached_img.to_string_lossy().as_ref())
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn favorites_hidden_and_smart_sort_work() {
    let root = temp_dir("fav_hidden");
    let paths = AppPaths::from_root(root.join("data")).unwrap();
    let cloud = MockCloud::new(root.join("cloud"));

    let s_alpha = root.join("alpha");
    let s_zeta = root.join("zeta");
    let s_hidden = root.join("hidden");
    for (p, data) in [(&s_alpha, b"A"), (&s_zeta, b"Z"), (&s_hidden, b"H")] {
        fs::create_dir_all(p).unwrap();
        fs::write(p.join("save.dat"), data).unwrap();
    }

    for (gid, name, p) in [
        ("custom_alpha", "Alpha", &s_alpha),
        ("custom_zeta", "Zeta", &s_zeta),
        ("custom_hidden", "HiddenGame", &s_hidden),
    ] {
        paths
            .add_or_update_custom_game(CustomGameEntry {
                game_id: gid.into(),
                name: name.into(),
                save_path: p.to_string_lossy().into(),
                steam_app_id: None,
            })
            .unwrap();
    }
    paths
        .add_or_update_custom_game(CustomGameEntry {
            game_id: "custom_nosave".into(),
            name: "AAA No Save".into(),
            save_path: String::new(),
            steam_app_id: None,
        })
        .unwrap();

    assert!(paths.toggle_favorite("custom_zeta").unwrap());
    paths.set_hidden("custom_hidden", true).unwrap();

    let games = discover_games(
        &paths,
        &SaveManifest::default(),
        &SteamEnvironment::default(),
        &BTreeMap::new(),
    )
    .unwrap();
    let order: Vec<&str> = games.iter().map(|g| g.game_id.as_str()).collect();
    assert_eq!(
        order,
        vec![
            "custom_zeta",
            "custom_alpha",
            "custom_nosave",
            "custom_hidden"
        ]
    );
    assert!(games[0].is_favorite);
    assert!(games[3].is_hidden);

    let rep = sync_all_games(&paths, &cloud, &games);
    assert_eq!(rep.uploaded, 2);
    assert_eq!(rep.skipped, 2); // custom_nosave + custom_hidden
    assert!(!cloud.list_remote_manifests().unwrap().contains_key("custom_hidden"));

    assert!(!paths.toggle_favorite("custom_zeta").unwrap());
    paths.set_hidden("custom_hidden", false).unwrap();
    assert!(paths.favorites().unwrap().is_empty());
    assert!(paths.hidden_games().unwrap().is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn custom_backups_dir_and_rename_game_work() {
    let root = temp_dir("backups_rename");
    let data_dir = root.join("app-data");
    let custom_backups = root.join("custom-backups");
    fs::create_dir_all(&custom_backups).unwrap();

    let paths = AppPaths::from_root(data_dir.clone()).unwrap();
    paths.set_backups_dir(&custom_backups).unwrap();
    assert_eq!(
        fs::canonicalize(paths.custom_backups_dir().unwrap().unwrap()).unwrap(),
        fs::canonicalize(&custom_backups).unwrap()
    );

    let reloaded = AppPaths::from_root(data_dir).unwrap();
    assert_eq!(fs::canonicalize(&reloaded.backups_dir).unwrap(), fs::canonicalize(&custom_backups).unwrap());

    reloaded.clear_backups_dir().unwrap();
    assert_eq!(reloaded.custom_backups_dir().unwrap(), None);

    let save_dir = root.join("game/save");
    fs::create_dir_all(&save_dir).unwrap();
    fs::write(save_dir.join("slot.dat"), b"DATA").unwrap();
    reloaded
        .add_or_update_custom_game(CustomGameEntry {
            game_id: "folder_rawname".into(),
            name: "Raw Folder Name".into(),
            save_path: save_dir.to_string_lossy().into(),
            steam_app_id: None,
        })
        .unwrap();

    reloaded
        .set_custom_name("folder_rawname", "Clean Pretty Name")
        .unwrap();
    let games = discover_games(
        &reloaded,
        &SaveManifest::default(),
        &SteamEnvironment::default(),
        &BTreeMap::new(),
    )
    .unwrap();
    let g = games.iter().find(|x| x.game_id == "folder_rawname").unwrap();
    assert_eq!(g.name, "Clean Pretty Name");
    assert!(g.has_custom_name);

    // Clearing custom name restores default
    reloaded.set_custom_name("folder_rawname", "").unwrap();
    let games2 = discover_games(
        &reloaded,
        &SaveManifest::default(),
        &SteamEnvironment::default(),
        &BTreeMap::new(),
    )
    .unwrap();
    let g2 = games2.iter().find(|x| x.game_id == "folder_rawname").unwrap();
    assert!(!g2.has_custom_name);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn running_game_detection_matches_install_dir_and_ignores_helpers() {
    let make_game = |id: &str, name: &str, install_dir: Option<&str>| GameRecord {
        game_id: id.into(),
        name: name.into(),
        steam_app_id: None,
        shortcut_app_id: None,
        alt_name: None,
        cover_path: None,
        install_dir: install_dir.map(str::to_owned),
        proton_prefix: None,
        source: savesync_core::model::SaveSourceKind::FolderAuto,
        save_path: Some(r"C:\Saves\Game".into()),
        manual_path: None,
        candidate_paths: vec![],
        local: None,
        remote: None,
        backup: None,
        planned_direction: SyncDirection::Download,
        is_favorite: false,
        is_hidden: false,
        has_custom_name: false,
    };

    let games = vec![
        make_game("steam_367520", "Hollow Knight", Some(r"C:\Games\Hollow Knight")),
        make_game("custom_celeste", "Celeste", None),
        make_game("steam_999999", "Other Game", Some(r"D:\Steam\steamapps\common\Other Game")),
    ];

    let procs = vec![
        RunningProcess {
            pid: 100,
            exe_name: "steam.exe".into(),
            exe_path: Some(r"C:\Program Files (x86)\Steam\steam.exe".into()),
        },
        RunningProcess {
            pid: 101,
            exe_name: "UnityCrashHandler64.exe".into(),
            exe_path: Some(r"C:\Games\Hollow Knight\UnityCrashHandler64.exe".into()),
        },
        RunningProcess {
            pid: 102,
            exe_name: "hollow_knight.exe".into(),
            exe_path: Some(r"\\?\C:\Games\Hollow Knight\hollow_knight.exe".into()),
        },
        RunningProcess {
            pid: 103,
            exe_name: "Celeste.exe".into(),
            exe_path: Some(r"E:\Portable\Celeste\Celeste.exe".into()),
        },
    ];

    let running = detect_running_game_ids(&games, &procs);
    assert_eq!(running.get("steam_367520").map(String::as_str), Some("hollow_knight.exe"));
    assert_eq!(running.get("custom_celeste").map(String::as_str), Some("Celeste.exe"));
    assert!(!running.contains_key("steam_999999"));
}

#[test]
fn cloud_config_restore_respects_os_boundaries_and_shared_mode() {
    let mut win_cfg = UserConfig {
        manual_paths: [("steam_10".into(), r"C:\Users\Me\Saves".into())].into_iter().collect(),
        custom_games: vec![CustomGameEntry {
            game_id: "custom_pc".into(),
            name: "PC Only".into(),
            save_path: r"C:\Games\PCOnly\Save".into(),
            steam_app_id: None,
        }],
        game_roots: vec![r"C:\Juegos".into()],
        favorites: vec!["steam_1".into()],
        hidden_games: vec![],
        backups_dir: None,
        custom_names: BTreeMap::new(),
        device_name: Some("MyPC".into()),
    };

    // 1. Shared restore keeps Windows paths untouched while updating favorites/hidden/custom names.
    let shared = SharedConfigBackup {
        format: 1,
        updated_at_ms: 1000,
        updated_by: "SteamDeck".into(),
        favorites: vec!["steam_367520".into(), "folder_hades".into()],
        hidden_games: vec!["steam_228980".into()],
        custom_names: [("folder_hades".into(), "Hades".into())].into_iter().collect(),
    };
    let out_shared = apply_shared_config(&mut win_cfg, &shared);
    assert_eq!(out_shared.mode, "shared_only");
    assert_eq!(win_cfg.game_roots, vec![r"C:\Juegos".to_owned()]);
    assert_eq!(win_cfg.favorites, vec!["steam_367520".to_owned(), "folder_hades".to_owned()]);
    assert_eq!(win_cfg.custom_names.get("folder_hades").map(String::as_str), Some("Hades"));

    // 2. Restoring a Linux (SteamOS) profile onto Windows refuses to overwrite Windows paths.
    let deck_profile = DeviceConfigBackup {
        format: 1,
        profile_id: "deck_steamdeck".into(),
        device_name: "SteamDeck".into(),
        os: "linux".into(),
        updated_at_ms: 2000,
        manual_paths: [("steam_10".into(), "/home/deck/.local/share/saves".into())].into_iter().collect(),
        custom_games: vec![],
        game_roots: vec!["/home/deck/Games".into()],
        backups_dir: Some("/home/deck/Backups".into()),
        favorites: vec!["steam_99".into()],
        hidden_games: vec!["steam_77".into()],
        custom_names: BTreeMap::new(),
    };
    let out_cross = apply_device_profile(&mut win_cfg, &deck_profile, "windows");
    assert_eq!(out_cross.mode, "shared_only");
    assert_eq!(win_cfg.game_roots, vec![r"C:\Juegos".to_owned()]);
    assert_eq!(win_cfg.manual_paths.get("steam_10").map(String::as_str), Some(r"C:\Users\Me\Saves"));
    assert_eq!(win_cfg.favorites, vec!["steam_99".to_owned()]);

    // 3. Restoring a matching OS profile also preserves local paths.
    let pc_profile = DeviceConfigBackup {
        format: 1,
        profile_id: "win_newpc".into(),
        device_name: "NewPC".into(),
        os: "windows".into(),
        updated_at_ms: 3000,
        manual_paths: [("steam_55".into(), r"D:\Saves\G55".into())].into_iter().collect(),
        custom_games: vec![],
        game_roots: vec![r"D:\Games".into()],
        backups_dir: None,
        favorites: vec!["steam_55".into()],
        hidden_games: vec![],
        custom_names: BTreeMap::new(),
    };
    let mut pc_profile = pc_profile;
    let forbidden = temp_dir("remote").join("never-created");
    pc_profile.backups_dir = Some(forbidden.to_string_lossy().into_owned());
    pc_profile.custom_games.push(CustomGameEntry {
        game_id: "custom_remote".into(), name: "Remote".into(), steam_app_id: None, save_path: r"D:\Games".into(),
    });
    let outcome = apply_device_profile(&mut win_cfg, &pc_profile, "windows");
    assert_eq!(outcome.mode, "shared_only");
    assert_eq!(win_cfg.game_roots, vec![r"C:\Juegos".to_owned()]);
    assert_eq!(win_cfg.manual_paths.len(), 1);
    assert!(win_cfg.manual_paths.contains_key("steam_10"));
    assert_eq!(win_cfg.custom_games.len(), 1);
    assert_eq!(win_cfg.custom_games[0].game_id, "custom_pc");
    assert!(win_cfg.backups_dir.is_none());
    assert!(!forbidden.exists());
    assert_eq!(win_cfg.favorites, vec!["steam_55"]);
}

#[test]
fn manual_saves_require_dedicated_paths() {
    let root = temp_dir("paths");
    let paths = AppPaths::from_root(root.join("app")).unwrap();
    for path in [root.clone(), root.join("app/rclone"), root.join(".config/autostart"),
                 root.join("other/../save"), PathBuf::from("relative")] {
        assert!(paths.set_manual_path("steam_1", &path).is_err());
    }
    paths.set_manual_path("steam_1", &root.join("game/save")).unwrap();
}

#[test]
fn duplicate_archive_files_do_not_overwrite_each_other() {
    let root = temp_dir("duplicate");
    let archive = root.join("save.tar.gz");
    let output = root.join("unpacked");
    let stream = flate2::write::GzEncoder::new(
        fs::File::create(&archive).unwrap(),
        flate2::Compression::default(),
    );
    let mut tar = tar::Builder::new(stream);
    for data in [b"one", b"two"] {
        let mut header = tar::Header::new_gnu();
        header.set_size(3);
        header.set_mode(0o600);
        tar.append_data(&mut header, "slot.dat", &data[..]).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap();
    let err = unpack_save_archive_safe(&archive, &output).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert!(!output.exists());
}

#[test]
fn missing_save_uses_prefix_from_another_steam_library_for_picker_only() {
    let root = temp_dir("pfx_picker");
    let paths = AppPaths::from_root(root.join("profile")).unwrap();
    let steam_root = root.join("Steam");
    let library = root.join("SD Card");
    let prefix = library.join("steamapps/compatdata/1234567/pfx");
    fs::create_dir_all(prefix.join("drive_c")).unwrap();
    fs::create_dir_all(steam_root.join("steamapps")).unwrap();
    fs::write(steam_root.join("steamapps/appmanifest_1234567.acf"),
        r#""AppState" { "appid" "1234567" "name" "SaveSyncFixture123" "installdir" "Fixture" }"#).unwrap();
    fs::write(steam_root.join("steamapps/libraryfolders.vdf"),
        format!(r#""libraryfolders" {{ "1" {{ "path" "{}" }} }}"#, library.to_string_lossy().replace('\\', "/"))).unwrap();
    let steam = SteamEnvironment::from_roots(vec![steam_root]);
    let games = discover_games(&paths, &SaveManifest::default(), &steam, &BTreeMap::new()).unwrap();
    let game = games.iter().find(|g| g.game_id == "steam_1234567").unwrap();
    assert_eq!(game.proton_prefix.as_deref().map(Path::new), Some(prefix.as_path()));
    assert!(game.save_path.is_none());
    assert!(!game.candidate_paths.contains(&prefix.to_string_lossy().into_owned()));
    fs::remove_dir_all(root).unwrap();
}
