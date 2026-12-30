use anyhow::{Result, ensure};
use std::{mem::size_of, thread::sleep, time::Duration};
use windows::Win32::{System::Com::*, UI::Accessibility::*};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const MARKER: usize = 0x54444943;

pub fn automation() -> windows::core::Result<IUIAutomation> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    }
}

pub struct Target<'a> {
    ui: &'a IUIAutomation,
    element: IUIAutomationElement,
    window: HWND,
    original: String,
    current: String,
    anchor: Option<IUIAutomationTextRange>,
    start: Option<IUIAutomationTextRange>,
    changed: bool,
}

unsafe fn selection(el: &IUIAutomationElement) -> Option<IUIAutomationTextRange> {
    let pattern: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
    let ranges = pattern.GetSelection().ok()?;
    if ranges.Length().ok()? != 1 {
        return None;
    }
    ranges.GetElement(0).ok()
}
fn clean(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}
use windows::Win32::UI::Accessibility::{
    TextPatternRangeEndpoint_End as END, TextPatternRangeEndpoint_Start as START,
};

fn changed_tail<'a>(old: &'a str, new: &'a str) -> (&'a str, &'a str) {
    let keep = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    (&old[keep..], &new[keep..])
}

// Some UIA providers move both endpoints of an empty range on insertion.
// Reconstruct from the caret only if the entire expected text matches.
unsafe fn preceding(
    caret: &IUIAutomationTextRange,
    expected: &str,
) -> Result<IUIAutomationTextRange> {
    let range = caret.Clone()?;
    let count = expected.chars().count() as i32;
    ensure!(
        range.MoveEndpointByUnit(START, TextUnit_Character, -count)? == -count
            && clean(&range.GetText(-1)?.to_string()) == expected,
        "Выделение изменилось"
    );
    Ok(range)
}

impl<'a> Target<'a> {
    pub fn capture(ui: &'a IUIAutomation, window: HWND) -> Result<Self> {
        unsafe {
            let element = ui.GetFocusedElement()?;
            ensure!(
                !window.is_null() && GetForegroundWindow() == window,
                "Фокус изменился"
            );
            ensure!(
                !element.CurrentIsPassword()?.as_bool()
                    && element.CurrentHasKeyboardFocus()?.as_bool(),
                "Защищённое поле"
            );
            let kind = element.CurrentControlType()?;
            ensure!(
                kind == UIA_EditControlTypeId
                    || kind == UIA_DocumentControlTypeId
                    || kind == UIA_ComboBoxControlTypeId,
                "Выберите текстовое поле"
            );
            if let Ok(value) =
                element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            {
                ensure!(
                    !value.CurrentIsReadOnly()?.as_bool(),
                    "Поле только для чтения"
                );
            }
            let anchor = selection(&element);
            let start = anchor.as_ref().and_then(|r| {
                let point = r.Clone().ok()?;
                point.MoveEndpointByRange(END, r, START).ok()?;
                Some(point)
            });
            let original = match &anchor {
                Some(r) => clean(&r.GetText(8193)?.to_string()),
                None => String::new(),
            };
            ensure!(
                original.encode_utf16().count() <= 8192,
                "Слишком большое выделение"
            );
            Ok(Self {
                ui,
                element,
                window,
                anchor,
                start,
                current: original.clone(),
                original,
                changed: false,
            })
        }
    }
    pub fn live(&self) -> bool {
        self.anchor.is_some()
    }
    fn check(&self) -> Result<()> {
        unsafe {
            let now = self.ui.GetFocusedElement()?;
            ensure!(
                self.ui.CompareElements(&self.element, &now)?.as_bool()
                    && !now.CurrentIsPassword()?.as_bool(),
                "Фокус изменился"
            );
            if let Some(old) = &self.anchor {
                let new = selection(&now).ok_or_else(|| anyhow::anyhow!("Потеряно выделение"))?;
                ensure!(
                    new.Compare(old)?.as_bool()
                        && clean(&new.GetText(-1)?.to_string())
                            == if self.changed {
                                ""
                            } else {
                                self.original.as_str()
                            },
                    "Выделение изменилось"
                );
                if self.changed {
                    self.span(&new, &self.current)?;
                }
            }
            ensure!(GetForegroundWindow() == self.window, "Окно изменилось");
            Ok(())
        }
    }
    unsafe fn span(
        &self,
        caret: &IUIAutomationTextRange,
        text: &str,
    ) -> Result<IUIAutomationTextRange> {
        ensure!(
            caret.CompareEndpoints(START, caret, END)? == 0,
            "Выделение изменилось"
        );
        if let Some(start) = &self.start {
            let range = caret.Clone()?;
            if range.MoveEndpointByRange(START, start, START).is_ok()
                && range
                    .GetText(-1)
                    .is_ok_and(|s| clean(&s.to_string()) == text)
            {
                return Ok(range);
            }
        }
        preceding(caret, text)
    }
    pub fn update(&mut self, text: &str, selected: bool) -> Result<()> {
        if text.is_empty() && !self.changed {
            return Ok(());
        }
        self.check()?;
        let (remove, insert) = if self.changed {
            changed_tail(&self.current, text)
        } else {
            ("", text)
        };
        // Avoid transient selection for plain speech. Complex characters can
        // take a different number of Backspaces in different editors.
        let plain = remove
            .chars()
            .all(|c| c.is_ascii_graphic() || c == ' ' || ('\u{0400}'..='\u{045f}').contains(&c));
        let deletes = if plain {
            remove.chars().count()
        } else {
            usize::from(insert.is_empty())
        };
        let keys = events(insert, selected && !self.live(), deletes);
        ensure!(keys.len() < 65536, "Слишком длинная фраза");
        if !remove.is_empty() {
            let caret = self
                .anchor
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Потеряно выделение"))?;
            let tail = unsafe { preceding(caret, remove)? };
            if !plain {
                unsafe {
                    tail.Select()?;
                    ensure!(
                        selection(&self.element)
                            .is_some_and(|s| s.Compare(&tail).is_ok_and(|same| same.as_bool())),
                        "Выделение изменилось"
                    );
                }
            }
        }
        ensure!(
            unsafe { GetForegroundWindow() } == self.window,
            "Окно изменилось"
        );
        if !keys.is_empty() {
            send(&keys)?;
        }
        if !self.live() {
            return Ok(());
        }
        self.changed = true;
        self.current = text.to_owned();
        // Wait for the editor to consume the batch before reading the caret.
        for delay in [10, 20, 40, 70, 120] {
            sleep(Duration::from_millis(delay));
            if let Some(caret) = unsafe { selection(&self.element) }
                && let Ok(span) = unsafe { self.span(&caret, text) }
            {
                self.anchor = Some(caret);
                self.check()?;
                if selected && !text.is_empty() {
                    ensure!(
                        !crate::INTERRUPTED.load(std::sync::atomic::Ordering::Acquire),
                        "Ручной ввод"
                    );
                    unsafe {
                        span.Select()?;
                    }
                }
                return Ok(());
            }
        }
        anyhow::bail!("Редактор не подтвердил выделение. Отключите потоковый ввод.")
    }
    pub fn cancel(&mut self) -> Result<()> {
        if self.changed {
            self.update(&self.original.clone(), true)?
        }
        Ok(())
    }
}
fn events(text: &str, select: bool, deletes: usize) -> Vec<INPUT> {
    let mut keys = Vec::new();
    let mut key = |vk, scan, flags| {
        keys.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    dwExtraInfo: MARKER,
                    ..Default::default()
                },
            },
        });
    };
    for _ in 0..deletes {
        key(VK_BACK, 0, 0);
        key(VK_BACK, 0, KEYEVENTF_KEYUP);
    }
    for code in text.encode_utf16() {
        key(0, code, KEYEVENTF_UNICODE);
        key(0, code, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
    }
    if select && !text.is_empty() {
        key(VK_SHIFT, 0, 0);
        for _ in text.chars() {
            key(VK_LEFT, 0, KEYEVENTF_EXTENDEDKEY);
            key(VK_LEFT, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP);
        }
        key(VK_SHIFT, 0, KEYEVENTF_KEYUP);
    }
    keys
}
pub fn modifiers() -> u32 {
    unsafe {
        [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .into_iter()
            .enumerate()
            .fold(0, |bits, (i, v)| {
                bits | if GetAsyncKeyState(v as i32) < 0 {
                    1 << i.min(3)
                } else {
                    0
                }
            })
    }
}
fn allowed(binding: u32, mods: u32) -> bool {
    mods == 0 || (binding == crate::CTRL_RIGHT_ALT && mods == 1)
}
pub fn can_type() -> bool {
    allowed(
        crate::KEY.load(std::sync::atomic::Ordering::Relaxed),
        modifiers(),
    )
}
fn control_up(vk: u16) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: KEYEVENTF_KEYUP
                    | if vk == VK_RCONTROL {
                        KEYEVENTF_EXTENDEDKEY
                    } else {
                        0
                    },
                dwExtraInfo: MARKER,
                ..Default::default()
            },
        },
    }
}
fn send(keys: &[INPUT]) -> Result<()> {
    ensure!(
        !crate::INTERRUPTED.load(std::sync::atomic::Ordering::Acquire),
        "Ручной ввод"
    );
    let mods = modifiers();
    ensure!(
        allowed(crate::KEY.load(std::sync::atomic::Ordering::Relaxed), mods),
        "Отпустите Ctrl, Alt, Shift и Win"
    );
    // Right Alt was swallowed by the hook. Release the already forwarded
    // Ctrl in the same input batch so Shift+Left selects characters, not words.
    // The real key-up still reaches the hook and ends capture.
    let mut batch = Vec::new();
    let keys = if mods == 1 {
        for vk in [VK_LCONTROL, VK_RCONTROL] {
            if unsafe { GetAsyncKeyState(vk as i32) } < 0 {
                batch.push(control_up(vk))
            }
        }
        ensure!(batch.len() == 1, "Отпустите лишние клавиши");
        batch.extend_from_slice(keys);
        &batch[..]
    } else {
        keys
    };
    ensure!(
        unsafe { SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32) }
            == keys.len() as u32,
        "Windows отклонила ввод"
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_only_replace_the_revised_suffix() {
        assert_eq!(changed_tail("Привет", "Привет мир"), ("", " мир"));
        assert_eq!(
            changed_tail("Привет мир", "Привет, мир!"),
            (" мир", ", мир!")
        );
        assert_eq!(changed_tail("Я дома.", "Я дома"), (".", ""));
        assert_eq!(changed_tail("🔥", "🔥"), ("", ""));
        assert_eq!(changed_tail("Черновик", ""), ("Черновик", ""));
    }
    #[test]
    fn ctrl_does_not_block_live_updates() {
        assert!(allowed(crate::CTRL_RIGHT_ALT, 1));
        assert!(!allowed(crate::CTRL_RIGHT_ALT, 3));
        assert!(!allowed(VK_F13 as u32, 1));
        let k = unsafe { control_up(VK_RCONTROL).Anonymous.ki };
        assert_eq!(k.dwExtraInfo, MARKER);
        assert_eq!(k.dwFlags, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY);
    }
    #[test]
    fn unicode_keys() {
        let k = events("Я🦀", true, 0);
        assert_eq!(k.len(), 12);
        unsafe {
            assert_eq!(k[0].Anonymous.ki.wScan, 1071);
            assert_eq!(k[11].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP)
        }
    }
    #[test]
    fn preview_leaves_caret_after_the_inserted_suffix() {
        let keys = events("да", false, 1);
        assert_eq!(keys.len(), 6);
        assert_eq!(unsafe { keys[0].Anonymous.ki.wVk }, VK_BACK);
        assert!(
            keys.iter()
                .all(|k| unsafe { k.Anonymous.ki.wVk != VK_SHIFT })
        );
        assert!(events("", false, 0).is_empty());
    }
}
