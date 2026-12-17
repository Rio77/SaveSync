use eframe::egui;
use std::{
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, OnceLock,
    },
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{Accessibility::*, Shell::*, WindowsAndMessaging::*},
};
pub static SUSPENDED: AtomicBool = AtomicBool::new(false);
pub static WATCH: AtomicBool = AtomicBool::new(false);
pub static DIRTY: AtomicBool = AtomicBool::new(false);
static OWNER: OnceLock<std::thread::Thread> = OnceLock::new();
static CTX: std::sync::Mutex<Option<egui::Context>> = std::sync::Mutex::new(None);

pub fn attach(ctx: Option<egui::Context>) {
    *CTX.lock().unwrap() = ctx;
}

fn wake() {
    let ctx = CTX.lock().unwrap().clone();
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
    if let Some(thread) = OWNER.get() {
        thread.unpark();
    }
}
static SEND: OnceLock<mpsc::Sender<usize>> = OnceLock::new();
const CALLBACK: u32 = WM_APP + 8;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn single() -> bool {
    unsafe {
        let mutex = CreateMutexW(null(), 0, wide("Local\\SaveSync-Desktop").as_ptr());
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            let window = FindWindowW(wide("SaveSyncTray").as_ptr(), null());
            if !window.is_null() {
                PostMessageW(window, WM_COMMAND, 1, 0);
            }
            return false;
        }
        true
    }
}
pub fn login(on: bool) -> std::io::Result<()> {
    use winreg::{enums::*, RegKey};
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?
        .0;
    if on {
        key.set_value(
            "SaveSync",
            &format!("\"{}\" --login", std::env::current_exe()?.display()),
        )
    } else {
        match key.delete_value("SaveSync") {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        }
    }
}
unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    obj: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if obj == 0 && WATCH.load(Ordering::Relaxed) && !DIRTY.swap(true, Ordering::Relaxed) {
        unsafe {
            SetTimer(
                FindWindowW(wide("SaveSyncTray").as_ptr(), null()),
                2,
                1100,
                None,
            );
        }
    }
}
fn put(dest: &mut [u16], s: &str) {
    let n = dest.len() - 1;
    for (d, c) in dest.iter_mut().take(n).zip(s.encode_utf16()) {
        *d = c
    }
}
fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    unsafe {
        let mut n: NOTIFYICONDATAW = std::mem::zeroed();
        n.cbSize = std::mem::size_of_val(&n) as u32;
        n.hWnd = hwnd;
        n.uID = 1;
        n
    }
}
pub fn notify(text: &str) {
    unsafe {
        let mut n = data(FindWindowW(wide("SaveSyncTray").as_ptr(), null()));
        n.uFlags = NIF_INFO;
        put(&mut n.szInfoTitle, "SaveSync");
        put(&mut n.szInfo, text);
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    let mut cmd = 0;
    match msg {
        CALLBACK if l as u32 == WM_RBUTTONUP => {
            let menu = CreatePopupMenu();
            for (i, title) in [
                "Abrir / Open",
                "Sincronizar / Sync",
                "Pausar o reanudar / Pause or resume",
                "Salir / Quit",
            ]
            .iter()
            .enumerate()
            {
                AppendMenuW(menu, MF_STRING, i + 1, wide(title).as_ptr());
            }
            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd, null()) as usize;
            DestroyMenu(menu);
        }
        CALLBACK if l as u32 == WM_LBUTTONUP => cmd = 1,
        WM_TIMER => {
            KillTimer(hwnd, w);
            wake();
        }
        WM_POWERBROADCAST => {
            if w == 4 {
                SUSPENDED.store(true, Ordering::Relaxed);
            }
            if matches!(w, 7 | 18) {
                SUSPENDED.store(false, Ordering::Relaxed);
            }
            return 1;
        }
        WM_COMMAND => cmd = w,
        WM_DESTROY => {
            Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    if cmd != 0 {
        if let Some(tx) = SEND.get() {
            let _ = tx.send(cmd);
        }
        wake();
    }
    0
}
pub struct Tray {
    pub rx: mpsc::Receiver<usize>,
    pub available: bool,
    hwnd: usize,
}
impl Drop for Tray {
    fn drop(&mut self) {
        if self.available {
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
    }
}
pub fn start() -> Tray {
    let _ = OWNER.set(std::thread::current());
    let (tx, rx) = mpsc::channel();
    let _ = SEND.set(tx);

    let (ready, wait) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        let class = wide("SaveSyncTray");
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return;
        }
        let mut n = data(h);
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = CALLBACK;
        n.hIcon = LoadIconW(instance, 1 as *const u16);
        if n.hIcon.is_null() {
            n.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        put(&mut n.szTip, "SaveSync");
        if Shell_NotifyIconW(NIM_ADD, &n) == 0 {
            return;
        }
        let _ = ready.send(h as usize);
        SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_DESTROY,
            null_mut(),
            Some(event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    });
    let hwnd = wait.recv().unwrap_or_default();
    Tray {
        rx,
        available: hwnd != 0,
        hwnd,
    }
}

// Winit posts a deferred destroy message to the UI thread. Dispatch it before
// parking that thread so Windows can release the window and graphics surfaces.
pub fn finish_window() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
