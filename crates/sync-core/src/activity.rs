use crate::{
    config::{now_utc_ms, write_atomic, AppPaths},
    model::{SyncDirection, SyncOutcome},
};
use serde::{Deserialize, Serialize};
use std::{fs, io, time::Instant};

#[derive(Serialize, Deserialize, Clone)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub device: String,
    pub at: u64,
    pub duration_ms: u64,
    pub automatic: bool,
    pub result: String,
    pub bytes: u64,
}
pub fn recent(paths: &AppPaths) -> Vec<Entry> {
    fs::read(paths.data_dir.join("activity.json"))
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default()
}
pub fn track<T: std::fmt::Display>(
    paths: &AppPaths,
    id: &str,
    name: &str,
    automatic: bool,
    restore: bool,
    run: impl FnOnce() -> Result<SyncOutcome, T>,
) -> Result<SyncOutcome, T> {
    let start = Instant::now();
    stage("checking");
    let outcome = run();
    let (result, bytes) = match &outcome {
        Ok(o) => {
            let label = match o.direction {
                SyncDirection::UpToDate | SyncDirection::NoSaveFound => return outcome,
                SyncDirection::Conflict => "conflict",
                SyncDirection::Unverified => "unverified",
                SyncDirection::Upload => "uploaded",
                SyncDirection::Download if restore => "restored",
                SyncDirection::Download => "downloaded",
            };
            (label, o.local.as_ref().map_or(0, |s| s.total_bytes))
        }
        Err(e) => {
            let msg = e.to_string();
            let category = match msg.as_str() {
                "Unchanged" | "No save" => return outcome,
                "Auto-sync paused or game active" => "paused",
                _ if msg.contains("OneDrive") || msg.contains("cloud") => "cloud_error",
                _ if msg.contains("manifest") => "invalid",
                _ => "error",
            };
            (category, 0)
        }
    };
    // Never persist raw stderr, credentials or local paths.
    let mut list = recent(paths);
    list.truncate(99);
    list.insert(
        0,
        Entry {
            id: id.into(),
            name: name.into(),
            device: paths.device_name(),
            automatic,
            result: result.into(),
            at: now_utc_ms(),
            bytes,
            duration_ms: start.elapsed().as_millis() as u64,
        },
    );
    if let Ok(data) = serde_json::to_vec(&list) {
        let _ = write_atomic(&paths.data_dir.join("activity.json"), &data);
    }
    outcome
}
thread_local! {static STREAM:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn enable_stream() {
    STREAM.with(|f| f.set(true))
}
pub(crate) fn stage(value: &str) {
    if STREAM.with(|f| f.get()) {
        use std::io::Write;
        let mut output = io::stdout().lock();
        let _ = writeln!(output, "{}", serde_json::json!({"stage":value}));
        let _ = output.flush();
    }
}
