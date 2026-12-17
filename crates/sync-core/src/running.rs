use crate::model::{normalize_title_key, GameRecord};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningProcess {
    pub pid: u32,
    pub exe_name: String,
    pub exe_path: Option<String>,
}

const IGNORED_EXES: &[&str] = &[
    "savesync.exe",
    "rclone.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "steamservice.exe",
    "gameoverlayui.exe",
    "explorer.exe",
    "svchost.exe",
    "crashpad_handler.exe",
    "unitycrashhandler64.exe",
    "unitycrashhandler32.exe",
    "ue4prereqsetup_x64.exe",
    "ueprereqsetup_x64.exe",
    "dxsetup.exe",
    "dotnetfx35.exe",
    "ndp48-web.exe",
    "unins000.exe",
    "setup.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
    "rundll32.exe",
    "msiexec.exe",
    "easyanticheat_eos.exe",
];

fn is_ignored_helper(exe_name: &str) -> bool {
    let lower = exe_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    if IGNORED_EXES.contains(&lower.as_str()) {
        return true;
    }
    lower.starts_with("vcredist")
        || lower.starts_with("vc_redist")
        || lower.starts_with("crashreporter")
        || lower.starts_with("unins0")
}

fn normalize_win_path(raw: &str) -> String {
    let forward = raw.trim().replace('\\', "/");
    let stripped = forward.strip_prefix("//?/").unwrap_or(&forward);
    stripped.trim_end_matches('/').to_ascii_lowercase()
}

pub fn detect_running_game_ids(
    games: &[GameRecord],
    procs: &[RunningProcess],
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let active_procs: Vec<(&RunningProcess, Option<String>, String)> = procs
        .iter()
        .filter(|p| !is_ignored_helper(&p.exe_name))
        .map(|p| {
            let norm_path = p.exe_path.as_deref().map(normalize_win_path);
            let stem = p
                .exe_name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&p.exe_name);
            let stem_no_ext = stem
                .strip_suffix(".exe")
                .or_else(|| stem.strip_suffix(".EXE"))
                .unwrap_or(stem);
            let stem_key = normalize_title_key(stem_no_ext);
            (p, norm_path, stem_key)
        })
        .collect();

    for game in games {
        if crate::emulators::system(&game.game_id).is_some(){
            if let Some(p)=procs.iter().find(|p|crate::emulators::matches(&game.game_id,&p.exe_name)){out.insert(game.game_id.clone(),p.exe_name.clone());}
            continue;
        }
        if crate::eden::is_game(&game.game_id) {
            if let Some(p) = procs.iter().find(|p| crate::eden::executable(&p.exe_name)) {
                out.insert(game.game_id.clone(), p.exe_name.clone());
            }
            continue;
        }
        if let Some(ref install_dir) = game.install_dir {
            let norm_dir = normalize_win_path(install_dir);
            if !norm_dir.is_empty() {
                let prefix = format!("{norm_dir}/");
                if let Some((proc_info, _, _)) = active_procs.iter().find(|(_, p_opt, _)| {
                    p_opt
                        .as_deref()
                        .is_some_and(|p| p.starts_with(&prefix) || p == norm_dir)
                }) {
                    out.insert(game.game_id.clone(), proc_info.exe_name.clone());
                    continue;
                }
            }
        }

        // Fallback for custom or cloud-only entries with no install_dir: exact normalized exe stem match.
        if game.install_dir.is_none() {
            let name_key = normalize_title_key(&game.name);
            let alt_key = game
                .alt_name
                .as_deref()
                .map(normalize_title_key)
                .unwrap_or_default();
            if let Some((proc_info, _, _)) = active_procs.iter().find(|(_, _, stem_key)| {
                stem_key.len() >= 5
                    && ((name_key.len() >= 5 && *stem_key == name_key)
                        || (alt_key.len() >= 5 && *stem_key == alt_key))
            }) {
                out.insert(game.game_id.clone(), proc_info.exe_name.clone());
            }
        }
    }
    out
}

pub fn detect_running_games_now(games: &[GameRecord]) -> HashMap<String, String> {
    let procs = list_running_processes();
    detect_running_game_ids(games, &procs)
}

#[cfg(windows)]
pub fn list_running_processes() -> Vec<RunningProcess> {
    use core::ffi::c_void;
    use std::mem;

    type Handle = *mut c_void;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const INVALID_HANDLE_VALUE: Handle = (-1isize) as Handle;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> Handle;
        fn Process32FirstW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> Handle;
        fn QueryFullProcessImageNameW(
            h_process: Handle,
            dw_flags: u32,
            lp_exe_name: *mut u16,
            lpdw_size: *mut u32,
        ) -> i32;
        fn CloseHandle(h_object: Handle) -> i32;
    }

    let self_pid = std::process::id();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap == INVALID_HANDLE_VALUE {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut entry: ProcessEntry32W = unsafe { mem::zeroed() };
    entry.dw_size = mem::size_of::<ProcessEntry32W>() as u32;

    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let pid = entry.th32_process_id;
            if pid > 4 && pid != self_pid {
                let nul_pos = entry
                    .sz_exe_file
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.sz_exe_file.len());
                let exe_name = String::from_utf16_lossy(&entry.sz_exe_file[..nul_pos]);

                let mut exe_path = None;
                let h_proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
                if !h_proc.is_null() {
                    let mut buf = [0u16; 1024];
                    let mut len = buf.len() as u32;
                    if unsafe { QueryFullProcessImageNameW(h_proc, 0, buf.as_mut_ptr(), &mut len) }
                        != 0
                        && len > 0
                    {
                        exe_path = Some(String::from_utf16_lossy(&buf[..len as usize]));
                    }
                    unsafe {
                        CloseHandle(h_proc);
                    }
                }

                out.push(RunningProcess {
                    pid,
                    exe_name,
                    exe_path,
                });
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }

    unsafe {
        CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
pub fn list_running_processes() -> Vec<RunningProcess> {
    Vec::new()
}
