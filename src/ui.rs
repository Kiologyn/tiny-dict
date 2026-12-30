use crate::*;
use std::cell::RefCell;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::*;

const TRAY: u32 = WM_APP + 20;
const LANG: [&str; 4] = ["ru", "en", "uk", "auto"];
static DRAFT: AtomicU32 = AtomicU32::new(0);
static TASKBAR: AtomicU32 = AtomicU32::new(u32::MAX);
thread_local! {
    static ANIM:RefCell<Option<cursor::Animation>>=const{RefCell::new(None)};
    static END:RefCell<Option<(Instant,bool)>>=const{RefCell::new(None)};
}
fn copy(to: &mut [u16], s: &str) {
    for (a, b) in to.iter_mut().zip(s.encode_utf16()) {
        *a = b
    }
    *to.last_mut().unwrap() = 0;
}
unsafe fn tray(hwnd: HWND, action: u32, err: bool) {
    let mut icon = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: LoadIconW(GetModuleHandleW(null()), 1usize as _),
        ..Default::default()
    };
    let tip = if READY.load(Acquire) {
        format!("TinyDict · {}", key_label(KEY.load(Relaxed)))
    } else if err {
        "TinyDict · Ошибка".into()
    } else {
        "TinyDict · Загрузка…".into()
    };
    copy(&mut icon.szTip, &tip);
    if err {
        icon.uFlags |= NIF_INFO;
        icon.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
        copy(&mut icon.szInfoTitle, "TinyDict");
        copy(&mut icon.szInfo, &ERROR.lock().unwrap());
    }
    Shell_NotifyIconW(action, &icon);
}
fn key_label(code: u32) -> String {
    if code == CTRL_RIGHT_ALT {
        return "Ctrl + правый Alt".into();
    }
    let mut prefix = String::new();
    for (i, s) in ["Ctrl", "Alt", "Shift", "Win"].iter().enumerate() {
        if code & (256 << i) != 0 {
            prefix.push_str(s);
            prefix.push_str(" + ")
        }
    }
    let key = code & 255;
    let name = match key {
        112..=135 => format!("F{}", key - 111),
        48..=57 | 65..=90 => (key as u8 as char).to_string(),
        _ => unsafe {
            let mut buf = [0; 64];
            let n = GetKeyNameTextW(
                (MapVirtualKeyW(key, MAPVK_VK_TO_VSC) << 16) as i32,
                buf.as_mut_ptr(),
                64,
            );
            if n > 0 {
                String::from_utf16_lossy(&buf[..n as usize])
            } else {
                format!("VK {key}")
            }
        },
    };
    prefix + &name
}
unsafe fn combo(hwnd: HWND, id: i32, list: &[&str], index: usize) {
    SendDlgItemMessageW(hwnd, id, CB_RESETCONTENT, 0, 0);
    for item in list {
        SendDlgItemMessageW(hwnd, id, CB_ADDSTRING, 0, w(item).as_ptr() as isize);
    }
    SendDlgItemMessageW(hwnd, id, CB_SETCURSEL, index, 0);
}
unsafe fn settings(hwnd: HWND) {
    if BUSY.load(Acquire) {
        return;
    }
    let c = config();
    DRAFT.store(c.key, Relaxed);
    SetDlgItemTextW(hwnd, 201, w(&key_label(c.key)).as_ptr());
    let mut devices = vec!["Системный по умолчанию".to_string()];
    devices.extend(speech::devices());
    if !c.device.is_empty() && !devices.contains(&c.device) {
        devices.push(c.device.clone())
    }
    combo(
        hwnd,
        202,
        &devices.iter().map(String::as_str).collect::<Vec<_>>(),
        devices.iter().position(|v| *v == c.device).unwrap_or(0),
    );
    combo(
        hwnd,
        203,
        &[
            "Русский",
            "English",
            "Українська",
            "Авто (первые 2 секунды)",
        ],
        LANG.iter().position(|s| *s == c.lang).unwrap_or(0),
    );
    combo(
        hwnd,
        208,
        &["Мятный", "Голубой", "Сиреневый", "Янтарный"],
        c.color.min(3),
    );
    for (i, checked) in [c.live, c.select, c.animate, c.startup]
        .into_iter()
        .enumerate()
    {
        CheckDlgButton(hwnd, 204 + i as i32, checked as u32);
    }
    ShowWindow(hwnd, SW_RESTORE);
    SetForegroundWindow(hwnd);
}
unsafe fn startup(on: bool) -> Result<()> {
    let mut key = null_mut();
    let path = w("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    ensure!(
        RegCreateKeyW(HKEY_CURRENT_USER, path.as_ptr(), &mut key) == 0,
        "Нет доступа к автозапуску"
    );
    let name = w("TinyDict");
    let value = w(&format!("\"{}\"", std::env::current_exe()?.display()));
    let result = if on {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    } else {
        RegDeleteValueW(key, name.as_ptr())
    };
    RegCloseKey(key);
    ensure!(
        result == 0 || (!on && result == ERROR_FILE_NOT_FOUND),
        "Не удалось изменить автозапуск"
    );
    Ok(())
}
unsafe fn save(hwnd: HWND) -> Result<()> {
    let index = |i| SendDlgItemMessageW(hwnd, i, CB_GETCURSEL, 0, 0).max(0) as usize;
    let mut buf = [0; 512];
    let size = GetDlgItemTextW(hwnd, 202, buf.as_mut_ptr(), 512);
    let check = |i| IsDlgButtonChecked(hwnd, i) != 0;
    let c = Config {
        key: DRAFT.load(Relaxed),
        device: if index(202) == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..size as usize])
        },
        lang: LANG[index(203)].into(),
        live: check(204),
        select: check(205),
        animate: check(206),
        startup: check(207),
        color: index(208),
    };
    let file = config_file();
    std::fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, toml::to_string_pretty(&c)?)?;
    if config().startup != c.startup {
        startup(c.startup)?
    }
    std::fs::rename(tmp, file)?;
    KEY.store(c.key, Relaxed);
    *CONFIG.get().unwrap().lock().unwrap() = c;
    tray(hwnd, NIM_MODIFY, false);
    Ok(())
}
unsafe fn menu(hwnd: HWND) {
    let m = CreatePopupMenu();
    AppendMenuW(m, MF_STRING, 1, w("Настройки…").as_ptr());
    AppendMenuW(m, MF_STRING, 2, w("Выход").as_ptr());
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    SetForegroundWindow(hwnd);
    let choice = TrackPopupMenu(
        m,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(m);
    match choice {
        1 => settings(hwnd),
        2 => {
            DestroyWindow(hwnd);
        }
        _ => (),
    }
}
unsafe fn stop(hwnd: HWND) {
    KillTimer(hwnd, 1);
    KillTimer(hwnd, 2);
    ANIM.with_borrow_mut(|a| *a = None);
    END.set(None);
}
pub unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_INITDIALOG => {
            TASKBAR.store(
                RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),
                Relaxed,
            );
            SendMessageW(
                hwnd,
                WM_SETICON,
                ICON_BIG as usize,
                LoadIconW(GetModuleHandleW(null()), 1usize as _) as isize,
            );
            tray(hwnd, NIM_ADD, false);
        }
        TRAY => match lp as u32 {
            WM_LBUTTONUP => settings(hwnd),
            WM_RBUTTONUP => menu(hwnd),
            _ => (),
        },
        STATUS => tray(hwnd, NIM_MODIFY, false),
        START => {
            stop(hwnd);
            // A suppressed key-down is not reliably observable via GetAsyncKeyState.
            // Bound capture even if a disconnected device never sends key-up.
            SetTimer(hwnd, 2, 600_000, None);
            if config().animate {
                ANIM.set(cursor::Animation::begin());
                if SetTimer(hwnd, 1, 16, None) == 0 {
                    ANIM.set(None)
                }
            }
        }
        DONE => {
            KillTimer(hwnd, 2);
            END.set(Some((Instant::now(), wp != 0)));
            if wp != 0 && ANIM.with_borrow(Option::is_none) {
                tray(hwnd, NIM_MODIFY, true)
            }
        }
        WM_TIMER if wp == 2 => {
            KillTimer(hwnd, 2);
            HELD.store(false, Release);
        }
        WM_TIMER if wp == 1 => {
            let end = END.with_borrow(|e| *e);
            if end.is_some_and(|(t, error)| {
                t.elapsed() > Duration::from_millis(if error { 1800 } else { 185 })
            }) {
                stop(hwnd)
            } else {
                let color = [0x28d7ae, 0x469fff, 0xaf81ff, 0xffae38][config().color.min(3)];
                ANIM.with_borrow_mut(|a| {
                    if let Some(a) = a {
                        let hint = if end.is_some_and(|(_, error)| error) {
                            friendly(&ERROR.lock().unwrap()).to_owned()
                        } else {
                            PREVIEW.lock().unwrap().clone()
                        };
                        a.frame(color, end, &hint)
                    }
                });
            }
        }
        WM_COMMAND => match (wp & 65535) as i32 {
            201 => {
                CAPTURE.store(true, Relaxed);
                SetDlgItemTextW(hwnd, 201, w("Нажмите клавишу…").as_ptr());
            }
            IDOK => {
                CAPTURE.store(false, Relaxed);
                if let Err(e) = save(hwnd) {
                    MessageBoxW(
                        hwnd,
                        w(&e.to_string()).as_ptr(),
                        w("TinyDict").as_ptr(),
                        MB_ICONERROR,
                    );
                } else {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
            IDCANCEL => {
                SendMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            _ => return 0,
        },
        REBIND => {
            if wp & 255 != VK_ESCAPE as usize {
                DRAFT.store(wp as u32, Relaxed)
            }
            SetDlgItemTextW(hwnd, 201, w(&key_label(DRAFT.load(Relaxed))).as_ptr());
        }
        WM_CLOSE => {
            CAPTURE.store(false, Relaxed);
            ShowWindow(hwnd, SW_HIDE);
        }
        WM_DESTROY => {
            stop(hwnd);
            tray(hwnd, NIM_DELETE, false);
            PostQuitMessage(0);
        }
        _ if msg == TASKBAR.load(Relaxed) => tray(hwnd, NIM_ADD, false),
        _ => return 0,
    }
    1
}

fn friendly(message: &str) -> &'static str {
    match message {
        "Выберите текстовое поле" | "Выберите поле для текста" => {
            "Щёлкните в поле для текста"
        }
        "Защищённое поле" => "В этом поле диктовка недоступна",
        "Поле только для чтения" => "Это поле только для чтения",
        "Не слышно речи" => "Не слышно речи. Попробуйте ещё раз",
        "Сменилось активное окно" | "Окно изменилось" | "Фокус изменился" => {
            "Фокус изменился. Диктовка остановлена"
        }
        "Отпустите Ctrl, Alt, Shift и Win" | "Отпустите лишние клавиши" => {
            "Отпустите клавиши"
        }
        s if s.contains("микрофон") || s.contains("Микрофон") || s.contains("звука") => {
            "Проверьте микрофон и доступ к нему"
        }
        s if s.contains("выделение") || s.contains("Выделение") => {
            "Проверьте выделение в поле"
        }
        _ => "Не удалось вставить текст в это поле",
    }
}

#[test]
fn hints_distinguish_focus_audio_and_silence() {
    assert_eq!(
        friendly("Выберите текстовое поле"),
        "Щёлкните в поле для текста"
    );
    assert!(friendly("Ошибка записи звука").contains("микрофон"));
    assert!(friendly("Не слышно речи").contains("ещё раз"));
}
