use crate::config::{remove_if_exists, write_atomic, AppPaths};
use crate::model::{normalize_title_key, validate_game_id, GameRecord};
use crate::steam::SteamEnvironment;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::{
    fs, io,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const MAX_COVER_BYTES: usize = 4 * 1024 * 1024;
const NEGATIVE_CACHE_SECS: u64 = 24 * 60 * 60;

pub fn find_cached_cover(paths: &AppPaths, game_id: &str) -> Option<PathBuf> {
    if validate_game_id(game_id).is_err() {
        return None;
    }
    for ext in [
        "chosen.jpg",
        "chosen.png",
        "chosen.webp",
        "jpg",
        "png",
        "webp",
    ] {
        let p = paths.covers_dir.join(format!("{game_id}.{ext}"));
        if is_valid_image_file(&p) {
            return Some(p);
        }
    }
    None
}

pub fn find_local_steam_cover(
    steam: &SteamEnvironment,
    steam_app_id: Option<u32>,
    shortcut_app_id: Option<u32>,
) -> Option<PathBuf> {
    let ids: Vec<u32> = [shortcut_app_id, steam_app_id]
        .into_iter()
        .flatten()
        .collect();
    if ids.is_empty() {
        return None;
    }

    for id in &ids {
        for root in &steam.steam_roots {
            for uid in &steam.user_ids {
                let grid_dir = root.join("userdata").join(uid).join("config/grid");
                for suffix in ["p.png", "p.jpg", "p.webp", ".png", ".jpg", ".webp"] {
                    let p = grid_dir.join(format!("{id}{suffix}"));
                    if is_valid_image_file(&p) {
                        return Some(p);
                    }
                }
            }
        }
    }

    for id in &ids {
        for root in &steam.steam_roots {
            let lcache = root.join("appcache/librarycache");
            for rel in [
                format!("{id}/library_600x900.jpg"),
                format!("{id}/library_capsule.jpg"),
                format!("{id}_library_600x900.jpg"),
                format!("{id}/library_header.jpg"),
                format!("{id}_header.jpg"),
            ] {
                let p = lcache.join(rel);
                if is_valid_image_file(&p) {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn resolve_local_cover(
    paths: &AppPaths,
    steam: &SteamEnvironment,
    game_id: &str,
    steam_app_id: Option<u32>,
    shortcut_app_id: Option<u32>,
) -> Option<PathBuf> {
    find_cached_cover(paths, game_id)
        .or_else(|| find_local_steam_cover(steam, steam_app_id, shortcut_app_id))
}

fn is_valid_image_file(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || crate::config::is_link(&meta) || meta.len() > MAX_COVER_BYTES as u64 {
        return false;
    }
    let mut header = [0; 12];
    let len = meta.len().min(12) as usize;
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut header[..len]))
        .is_ok()
        && detect_image_ext(&header[..len]).is_some()
}

pub fn clean_cover_query(raw: &str) -> String {
    let stripped: String = raw
        .chars()
        .map(|c| match c {
            '®' | '™' | '©' => ' ',
            '-' | '_' => ' ',
            other => other,
        })
        .collect();

    let tokens: Vec<&str> = stripped
        .split_whitespace()
        .filter(|tok| {
            let low = tok.to_ascii_lowercase();
            let is_ver = low.starts_with('v')
                && low.len() >= 2
                && low[1..].chars().all(|c| c.is_ascii_digit() || c == '.');
            let is_num_ver =
                low.contains('.') && low.chars().all(|c| c.is_ascii_digit() || c == '.');
            !is_ver
                && !is_num_ver
                && !matches!(
                    low.as_str(),
                    "recomp" | "decomp" | "deck" | "portable" | "test" | "repack" | "edition"
                )
        })
        .collect();

    tokens.join(" ")
}

pub fn build_http_client() -> io::Result<Client> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(5))
        .user_agent("SaveSync/1.0")
        .build()
        .map_err(|e| io::Error::other(format!("HTTP client error: {e}")))
}

fn negative_cache_fresh(paths: &AppPaths, game_id: &str) -> bool {
    let marker = paths.covers_dir.join(format!("{game_id}.miss"));
    let Ok(meta) = fs::metadata(&marker) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .map(|d| d.as_secs() < NEGATIVE_CACHE_SECS)
        .unwrap_or(false)
}

pub fn ensure_cover_cached(
    client: &Client,
    paths: &AppPaths,
    steam: &SteamEnvironment,
    game: &GameRecord,
    force: bool,
) -> Option<PathBuf> {
    if validate_game_id(&game.game_id).is_err() {
        return None;
    }
    if let Some(local) = resolve_local_cover(
        paths,
        steam,
        &game.game_id,
        game.steam_app_id,
        game.shortcut_app_id,
    ) {
        return Some(local);
    }
    if crate::emulators::system(&game.game_id).is_some() {
        return None;
    }
    if crate::eden::is_game(&game.game_id) && game.name.starts_with("Eden · ") {
        return None;
    }
    if !force && negative_cache_fresh(paths, &game.game_id) {
        return None;
    }

    if let Some(saved) = fetch_online_cover(client, paths, game) {
        return Some(saved);
    }

    let marker = paths.covers_dir.join(format!("{}.miss", game.game_id));
    let _ = write_atomic(&marker, b"0");
    None
}

pub fn refresh_single_cover(
    client: &Client,
    paths: &AppPaths,
    steam: &SteamEnvironment,
    game: &GameRecord,
) -> Option<PathBuf> {
    if validate_game_id(&game.game_id).is_err() {
        return None;
    }
    for ext in ["jpg", "png", "webp", "miss"] {
        let _ = remove_if_exists(&paths.covers_dir.join(format!("{}.{ext}", game.game_id)));
    }
    if let Some(saved) = fetch_online_cover(client, paths, game) {
        return Some(saved);
    }
    find_local_steam_cover(steam, game.steam_app_id, game.shortcut_app_id)
}

fn fetch_online_cover(client: &Client, paths: &AppPaths, game: &GameRecord) -> Option<PathBuf> {
    if !game.has_custom_name {
        if let Some(appid) = game.steam_app_id {
            for url in [
                format!(
                    "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{appid}/library_600x900.jpg"
                ),
                format!(
                    "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{appid}/header.jpg"
                ),
            ] {
                if let Some(saved) = download_and_cache(client, paths, &game.game_id, &url) {
                    return Some(saved);
                }
            }
        }
    }

    let mut queries = Vec::new();
    for raw in [
        game.alt_name
            .as_deref()
            .filter(|_| crate::emulators::system(&game.game_id).is_none()),
        Some(game.name.as_str()),
    ]
    .into_iter()
    .flatten()
    {
        let q = clean_cover_query(&raw.replace(['™', '®'], ""));
        if q.len() >= 2
            && !queries
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&q))
        {
            queries.push(q);
        }
    }

    if let Some(first) = queries.first() {
        for url in grid_urls(paths, client, &percent_encode(first), game.steam_app_id)
            .iter()
            .take(2)
        {
            if let Some(saved) = download_and_cache(client, paths, &game.game_id, url) {
                return Some(saved);
            }
        }
    }
    for q in &queries {
        if let Some(saved) = try_lutris_igdb(client, paths, &game.game_id, q) {
            return Some(saved);
        }
    }

    for q in &queries {
        if let Some(saved) = try_steam_store_search(client, paths, &game.game_id, q) {
            return Some(saved);
        }
    }

    if game.has_custom_name {
        if let Some(appid) = game.steam_app_id {
            let url = format!(
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{appid}/library_600x900.jpg"
            );
            if let Some(saved) = download_and_cache(client, paths, &game.game_id, &url) {
                return Some(saved);
            }
        }
    }

    None
}

fn read_cover_response(resp: reqwest::blocking::Response) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    resp.take(MAX_COVER_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_COVER_BYTES).then_some(bytes)
}

fn download_and_cache(
    client: &Client,
    paths: &AppPaths,
    game_id: &str,
    url: &str,
) -> Option<PathBuf> {
    let bytes = fetch_image(client, url)?;
    let ext = detect_image_ext(&bytes)?;
    let out = paths.covers_dir.join(format!("{game_id}.{ext}"));
    write_atomic(&out, &bytes).ok()?;
    let _ = remove_if_exists(&paths.covers_dir.join(format!("{game_id}.miss")));
    Some(out)
}
fn fetch_image(client: &Client, url: &str) -> Option<Vec<u8>> {
    let url = reqwest::Url::parse(url).ok()?;
    let host = url.domain()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !(host == "lutris.net"
            || host.ends_with(".lutris.net")
            || host == "cdn2.steamgriddb.com"
            || host == "cdn.steamgriddb.com"
            || host == "steamstatic.com"
            || host.ends_with(".steamstatic.com"))
    {
        return None;
    }
    let resp = client.get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = read_cover_response(resp)?;
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    detect_image_ext(&bytes)?;
    Some(bytes)
}

pub fn choose(paths: &AppPaths, id: &str, source: &std::path::Path) -> io::Result<PathBuf> {
    validate_game_id(id)?;
    if !is_valid_image_file(source) {
        return Err(io::Error::other("PNG, JPEG, WebP · 4 MiB max"));
    }
    let mut bytes = Vec::new();
    fs::File::open(source)?
        .take(MAX_COVER_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_COVER_BYTES {
        return Err(io::Error::other("4 MiB max"));
    }
    let ext = detect_image_ext(&bytes).ok_or_else(|| io::Error::other("Invalid image"))?;
    let dest = paths.covers_dir.join(format!("{id}.chosen.{ext}"));
    write_atomic(&dest, &bytes)?;
    for old in ["jpg", "png", "webp"] {
        if old != ext {
            let _ = remove_if_exists(&paths.covers_dir.join(format!("{id}.chosen.{old}")));
        }
    }
    Ok(dest)
}

pub fn save_grid_key(paths: &AppPaths, key: &str) -> io::Result<()> {
    let path = paths.data_dir.join("steamgriddb.key");
    let key = key.trim();
    if key.is_empty() {
        return remove_if_exists(&path);
    }
    if !(16..=128).contains(&key.len())
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(io::Error::other(
            "Invalid SteamGridDB key / Clave de SteamGridDB no válida",
        ));
    }
    write_atomic(&path, key.as_bytes())
}
fn grid_images(body: &serde_json::Value) -> Vec<String> {
    body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| {
            !["nsfw", "humor", "epilepsy"]
                .iter()
                .any(|k| g[*k] == true || g[*k] == 1)
        })
        .filter_map(|g| g["url"].as_str())
        .filter(|url| {
            url.starts_with("https://cdn2.steamgriddb.com/grid/")
                || url.starts_with("https://cdn.steamgriddb.com/grid/")
        })
        .take(6)
        .map(str::to_owned)
        .collect()
}
fn grid_urls(paths: &AppPaths, client: &Client, query: &str, appid: Option<u32>) -> Vec<String> {
    let file = paths.data_dir.join("steamgriddb.key");
    if !fs::symlink_metadata(&file)
        .is_ok_and(|m| m.is_file() && !crate::config::is_link(&m) && m.len() <= 128)
    {
        return vec![];
    }
    let Ok(key) = fs::read_to_string(file) else {
        return vec![];
    };
    // Keep credentials on the API host. Redirects are disabled; image requests never use this header.
    let get = |endpoint: String| -> Option<serde_json::Value> {
        let resp = client
            .get(format!("https://www.steamgriddb.com/api/v2/{endpoint}"))
            .bearer_auth(key.trim())
            .send()
            .ok()?
            .error_for_status()
            .ok()?;
        serde_json::from_slice(&read_cover_response(resp)?).ok()
    };
    let grids = |kind: &str, id: u64| {
        get(format!(
            "grids/{kind}/{id}?dimensions=600x900&types=static&nsfw=false&humor=false"
        ))
        .as_ref()
        .map(grid_images)
        .unwrap_or_default()
    };
    if let Some(app) = appid {
        let images = grids("steam", app.into());
        if !images.is_empty() {
            return images;
        }
    }
    let Some(search) = get(format!("search/autocomplete/{query}")) else {
        return vec![];
    };
    let Some(id) = search["data"][0]["id"].as_u64() else {
        return vec![];
    };
    grids("game", id)
}

#[test]
fn grid_results_exclude_untrusted_and_adult_images() {
    let data = serde_json::json!({"data":[{"url":"https://cdn2.steamgriddb.com/grid/ok.png"},{"url":"https://cdn2.steamgriddb.com/grid/skip.png","nsfw":true},{"url":"https://cdn2.steamgriddb.com.example.org/grid/a.png"}]});
    assert_eq!(
        grid_images(&data),
        ["https://cdn2.steamgriddb.com/grid/ok.png"]
    );
}
pub fn options(paths: &AppPaths, query: &str, appid: Option<u32>) -> Vec<PathBuf> {
    let Ok(client) = build_http_client() else {
        return vec![];
    };
    let query = percent_encode(&query.replace(['™', '®'], ""));
    let mut urls = grid_urls(paths, &client, &query, appid);
    let steam = |id: u64| {
        format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900.jpg")
    };
    if let Some(id) = appid {
        urls.push(steam(id.into()));
    }
    let get = |url: String| client.get(url).send().ok().and_then(read_cover_response);
    if let Some(data) = get(format!("https://lutris.net/api/games?search={query}"))
        .and_then(|b| serde_json::from_slice::<LutrisResp>(&b).ok())
    {
        urls.extend(data.results.into_iter().filter_map(|i| i.coverart).take(5));
    }
    if let Some(data) = get(format!(
        "https://store.steampowered.com/api/storesearch/?term={query}&l=english&cc=US"
    ))
    .and_then(|b| serde_json::from_slice::<SteamSearchResp>(&b).ok())
    {
        urls.extend(data.items.into_iter().take(5).map(|i| steam(i.id as u64)));
    }
    let mut seen = std::collections::HashSet::new();
    urls.into_iter()
        .filter(|url| seen.insert(url.clone()))
        .filter_map(|url| {
            let bytes = fetch_image(&client, &url)?;
            let ext = detect_image_ext(&bytes)?;
            use sha2::Digest;
            let file = paths
                .covers_dir
                .join(format!("preview-{:x}.{ext}", sha2::Sha256::digest(&bytes)));
            write_atomic(&file, &bytes).ok()?;
            Some(file)
        })
        .collect()
}

fn detect_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some("jpg")
    } else if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        Some("png")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

#[derive(Deserialize)]
struct LutrisResp {
    #[serde(default)]
    results: Vec<LutrisGame>,
}

#[derive(Deserialize)]
struct LutrisGame {
    name: String,
    coverart: Option<String>,
}

fn try_lutris_igdb(
    client: &Client,
    paths: &AppPaths,
    game_id: &str,
    query: &str,
) -> Option<PathBuf> {
    let url = format!(
        "https://lutris.net/api/games?search={}",
        percent_encode(query)
    );
    let resp = client.get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let raw = read_cover_response(resp)?;
    let body: LutrisResp = serde_json::from_slice(&raw).ok()?;
    let target_norm = normalize_title_key(query);
    let mut ranked: Vec<(u8, String)> = Vec::new();
    for item in body.results {
        let Some(cover) = item.coverart.filter(|u| !u.trim().is_empty()) else {
            continue;
        };
        let norm = normalize_title_key(&item.name);
        let score = if !target_norm.is_empty() && norm == target_norm {
            0
        } else if !target_norm.is_empty()
            && (norm.contains(&target_norm) || target_norm.contains(&norm))
        {
            1
        } else {
            2
        };
        ranked.push((score, cover));
    }
    ranked.sort_by_key(|(score, _)| *score);
    for (_, cover_url) in ranked.into_iter().take(1) {
        if let Some(saved) = download_and_cache(client, paths, game_id, &cover_url) {
            return Some(saved);
        }
    }
    None
}

#[derive(Deserialize)]
struct SteamSearchResp {
    #[serde(default)]
    items: Vec<SteamSearchItem>,
}

#[derive(Deserialize)]
struct SteamSearchItem {
    id: u32,
    name: String,
    tiny_image: Option<String>,
}

fn try_steam_store_search(
    client: &Client,
    paths: &AppPaths,
    game_id: &str,
    query: &str,
) -> Option<PathBuf> {
    let url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
        percent_encode(query)
    );
    let resp = client.get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let raw = read_cover_response(resp)?;
    let body: SteamSearchResp = serde_json::from_slice(&raw).ok()?;
    let target_norm = normalize_title_key(query);
    let mut ranked: Vec<(u8, SteamSearchItem)> = body
        .items
        .into_iter()
        .map(|it| {
            let norm = normalize_title_key(&it.name);
            let score = if !target_norm.is_empty() && norm == target_norm {
                0
            } else if !target_norm.is_empty()
                && (norm.contains(&target_norm) || target_norm.contains(&norm))
            {
                1
            } else {
                2
            };
            (score, it)
        })
        .collect();
    ranked.sort_by_key(|(s, _)| *s);

    for (_, item) in ranked.into_iter().take(1) {
        let portrait = format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg",
            item.id
        );
        if let Some(saved) = download_and_cache(client, paths, game_id, &portrait) {
            return Some(saved);
        }
        if let Some(tiny) = item.tiny_image.filter(|u| !u.trim().is_empty()) {
            if let Some(saved) = download_and_cache(client, paths, game_id, &tiny) {
                return Some(saved);
            }
        }
    }
    None
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}
