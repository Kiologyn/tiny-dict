#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
mod cursor;
mod input;
mod speech;
mod ui;
use anyhow::{Result, ensure};
use input::Target;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::*},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::*, Threading::*},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

static LEVEL: AtomicU32 = AtomicU32::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static KEY: AtomicU32 = AtomicU32::new(0);
static CAPTURE: AtomicBool = AtomicBool::new(false);
static REQUEST: OnceLock<mpsc::Sender<isize>> = OnceLock::new();
static CONFIG: OnceLock<Mutex<Config>> = OnceLock::new();
static ERROR: Mutex<String> = Mutex::new(String::new());
static PREVIEW: Mutex<String> = Mutex::new(String::new());
const START: u32 = WM_APP + 10;
const DONE: u32 = WM_APP + 11;
const REBIND: u32 = WM_APP + 12;
const STATUS: u32 = WM_APP + 13;
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn window() -> HWND {
    WINDOW.load(Relaxed) as HWND
}
fn post(msg: u32, data: usize) {
    unsafe {
        PostMessageW(window(), msg, data, 0);
    }
}
fn config() -> Config {
    CONFIG.get().unwrap().lock().unwrap().clone()
}
fn folder() -> PathBuf {
    std::env::current_exe().unwrap().parent().unwrap().into()
}
fn config_file() -> PathBuf {
    if folder().join("portable").exists() {
        folder().join("settings.toml")
    } else {
        PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("TinyDict/settings.toml")
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    key: u32,
    device: String,
    lang: String,
    live: bool,
    select: bool,
    animate: bool,
    startup: bool,
    color: usize,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            key: VK_F13 as u32,
            device: String::new(),
            lang: "ru".into(),
            live: true,
            select: true,
            animate: true,
            startup: false,
            color: 0,
        }
    }
}
fn modifier(key: u32) -> bool {
    matches!(key,16..=18|91|92|160..=165)
}
const CTRL_RIGHT_ALT: u32 = (1 << 8) | VK_RMENU as u32;
fn valid_binding(code: u32) -> bool {
    code == CTRL_RIGHT_ALT || (code & 255 != 0 && !modifier(code & 255) && code < 4096)
}
fn binding_for(key: u32, mods: u32) -> Option<u32> {
    let code = key | (mods << 8);
    valid_binding(code).then_some(code)
}
static ALT_CONSUMED: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn hook(n: i32, msg: usize, data: isize) -> isize {
    if n >= 0 {
        let k = &*(data as *const KBDLLHOOKSTRUCT);
        let down = matches!(msg as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let key = k.vkCode;
        if k.dwExtraInfo == input::MARKER {
            return CallNextHookEx(null_mut(), n, msg, data);
        }
        if key == VK_RMENU as u32 && ALT_CONSUMED.load(Relaxed) {
            if !down {
                ALT_CONSUMED.store(false, Relaxed);
                HELD.store(false, Release);
            }
            return 1;
        }
        if CAPTURE.load(Relaxed)
            && GetForegroundWindow() == window()
            && down
            && let Some(code) = binding_for(key, input::modifiers())
        {
            CAPTURE.store(false, Relaxed);
            ALT_CONSUMED.store(code == CTRL_RIGHT_ALT, Relaxed);
            post(REBIND, code as usize);
            return 1;
        }
        let binding = KEY.load(Relaxed);
        if binding == CTRL_RIGHT_ALT && !down && matches!(key, 17 | 162 | 163) {
            HELD.store(false, Release);
        }
        if key == binding & 255 && HELD.load(Acquire) {
            if !down {
                HELD.store(false, Release)
            }
            return 1;
        }
        if BUSY.load(Acquire) && down && !modifier(key) {
            if key == VK_ESCAPE as u32 {
                CANCEL.store(true, Release);
                return 1;
            }
            INTERRUPTED.store(true, Release);
        }
        if down
            && key == binding & 255
            && input::modifiers() == binding >> 8
            && READY.load(Acquire)
            && IsWindowVisible(window()) == 0
            && !BUSY.swap(true, AcqRel)
        {
            CANCEL.store(false, Release);
            ALT_CONSUMED.store(binding == CTRL_RIGHT_ALT, Relaxed);
            INTERRUPTED.store(false, Release);
            HELD.store(true, Release);
            LEVEL.store(0, Relaxed);
            post(START, 0);
            let _ = REQUEST.get().unwrap().send(GetForegroundWindow() as isize);
            return 1;
        }
    }
    CallNextHookEx(null_mut(), n, msg, data)
}

fn dictate(
    engine: &mut speech::Engine,
    automation: &windows::Win32::UI::Accessibility::IUIAutomation,
    hwnd: HWND,
) -> Result<()> {
    let c = config();
    if !HELD.load(Acquire) {
        return Ok(());
    }
    let mic = speech::Mic::open(&c.device)
        .map_err(|_| anyhow::anyhow!("Проверьте доступ к микрофону"))?;
    let mut field = Target::capture(automation, hwnd).map_err(|e| {
        if e.is::<windows::core::Error>() {
            anyhow::anyhow!("Выберите поле для текста")
        } else {
            e
        }
    })?;
    let inline = c.live && field.live() && input::can_type();
    if !inline {
        *PREVIEW.lock().unwrap() = "Текст появится после отпускания".into();
    }
    let mut pending = Vec::new();
    let mut last = Instant::now();
    let mut shown = String::new();
    let mut stream = Some(mic.stream);
    loop {
        if INTERRUPTED.load(Acquire) {
            return Ok(());
        }
        if CANCEL.load(Acquire) {
            drop(stream);
            return field.cancel();
        }
        ensure!(
            unsafe { GetForegroundWindow() } == hwnd,
            "Сменилось активное окно"
        );
        ensure!(
            !mic.failed.load(Acquire),
            "Микрофон отключён или очередь аудио переполнена"
        );
        if !HELD.load(Acquire) {
            stream.take();
        }
        match mic.rx.recv_timeout(Duration::from_millis(20)) {
            Ok(block) => pending.extend(block),
            Err(_) if stream.is_none() => break,
            Err(_) => continue,
        }
        if c.lang != "auto" || pending.len() >= 32000 {
            break;
        }
    }
    if pending.is_empty() {
        return Ok(());
    }
    let mut d = engine.start(&c.lang, &pending)?;
    loop {
        if INTERRUPTED.load(Acquire) {
            return Ok(());
        }
        if !HELD.load(Acquire) {
            stream.take();
        }
        if CANCEL.load(Acquire) {
            drop(stream);
            return field.cancel();
        }
        ensure!(
            unsafe { GetForegroundWindow() } == hwnd,
            "Сменилось активное окно"
        );
        ensure!(!mic.failed.load(Acquire), "Ошибка записи звука");
        if !pending.is_empty() {
            let text = d.push(&pending);
            pending.clear();
            if !inline && c.live && !text.is_empty() && shown != text {
                let start = text.char_indices().rev().nth(33).map_or(0, |(i, _)| i);
                *PREVIEW.lock().unwrap() = if start > 0 {
                    format!("…{}", &text[start..])
                } else {
                    text.into()
                };
                shown = text.into();
            }
            if inline
                && stream.is_some()
                && last.elapsed() > Duration::from_millis(180)
                && input::can_type()
                && !text.is_empty()
                && shown != text
                && !CANCEL.load(Acquire)
            {
                field.update(text, false)?;
                shown = text.into();
                last = Instant::now();
            }
        }
        match mic.rx.recv_timeout(Duration::from_millis(20)) {
            Ok(block) => pending = block,
            Err(_) if stream.is_none() => break,
            Err(_) => continue,
        }
    }
    let text = d.finish();
    for _ in 0..50 {
        if input::modifiers() == 0 {
            break;
        }
        thread::sleep(Duration::from_millis(20))
    }
    if INTERRUPTED.load(Acquire) {
        return Ok(());
    }
    if CANCEL.load(Acquire) {
        field.cancel()
    } else if text.is_empty() {
        field.cancel()?;
        anyhow::bail!("Не слышно речи")
    } else {
        field.update(&text, c.select)
    }
}
fn worker(rx: mpsc::Receiver<isize>) -> Result<()> {
    let mut engine = speech::Engine::load(&folder())?;
    let automation = input::automation()?;
    READY.store(true, Release);
    post(STATUS, 0);
    for hwnd in rx {
        PREVIEW.lock().unwrap().clear();
        let result = dictate(&mut engine, &automation, hwnd as HWND);
        PREVIEW.lock().unwrap().clear();
        if let Err(ref err) = result {
            *ERROR.lock().unwrap() = err.to_string()
        }
        post(DONE, result.is_err() as usize);
        BUSY.store(false, Release);
    }
    Ok(())
}
fn main() {
    if let Some(pid) = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .filter(|_| std::env::args().nth(1).as_deref() == Some("--cursor-guard"))
    {
        unsafe { cursor::guard(pid) }
        return;
    }
    unsafe {
        let mutex = CreateMutexW(null(), 0, w("Local\\TinyDict.App").as_ptr());
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
        if let Err(e) = run() {
            MessageBoxW(
                null_mut(),
                w(&e.to_string()).as_ptr(),
                w("TinyDict").as_ptr(),
                MB_ICONERROR,
            );
        }
    }
}
unsafe fn run() -> Result<()> {
    let c: Config = match std::fs::read_to_string(config_file()) {
        Ok(s) => toml::from_str(&s)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(e) => return Err(e.into()),
    };
    ensure!(valid_binding(c.key), "Неверная клавиша");
    KEY.store(c.key, Relaxed);
    CONFIG.set(Mutex::new(c)).ok().unwrap();
    let (tx, rx) = mpsc::channel();
    REQUEST.set(tx).unwrap();
    let module = GetModuleHandleW(null());
    let hwnd = CreateDialogParamW(module, 101usize as _, null_mut(), Some(ui::dialog), 0);
    ensure!(!hwnd.is_null(), "Не удалось создать окно настроек");
    WINDOW.store(hwnd as isize, Relaxed);
    let handle = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0);
    if handle.is_null() {
        DestroyWindow(hwnd);
        anyhow::bail!("Горячая клавиша недоступна")
    }
    thread::spawn(move || {
        let result = std::panic::catch_unwind(|| worker(rx));
        if let Err(e) =
            result.unwrap_or_else(|_| Err(anyhow::anyhow!("Ошибка движка распознавания")))
        {
            READY.store(false, Release);
            *ERROR.lock().unwrap() = e.to_string();
            post(DONE, 1);
        }
    });
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if IsWindowVisible(hwnd) == 0 || IsDialogMessageW(hwnd, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    UnhookWindowsHookEx(handle);
    Ok(())
}

#[test]
fn right_alt_requires_control() {
    let c: Config = toml::from_str("key = 421").unwrap();
    assert_eq!(binding_for(VK_RMENU as u32, 1), Some(c.key));
    assert_eq!(binding_for(VK_LMENU as u32, 1), None);
    assert_eq!(binding_for(VK_RMENU as u32, 0), None);
    assert_eq!(binding_for(VK_RMENU as u32, 5), None);
    assert_eq!(binding_for(VK_F13 as u32, 0), Some(Config::default().key));
}
