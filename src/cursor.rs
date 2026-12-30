use crate::*;
use std::time::Instant;
use windows_sys::Win32::Graphics::Gdi::*;

const SIZE: i32 = 32;
const ROLES: [u32; 3] = [OCR_NORMAL, OCR_IBEAM, OCR_HAND];

pub unsafe fn restore() {
    SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), 0);
}
// Restore the user's scheme even if the main process exits unexpectedly.
pub unsafe fn guard(pid: u32) {
    use windows_sys::Win32::System::Threading::*;
    let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
    if process.is_null() {
        return;
    }
    if WaitForSingleObject(process, INFINITE) == 0 {
        restore()
    }
}
pub struct Animation {
    hwnd: HWND,
    start: Instant,
    last: Instant,
    level: f32,
    child: std::process::Child,
    handles: [usize; 3],
}
impl Animation {
    pub unsafe fn begin() -> Option<Self> {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w("STATIC").as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            SIZE,
            SIZE,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let child = std::process::Command::new(std::env::current_exe().ok()?)
            .arg("--cursor-guard")
            .arg(std::process::id().to_string())
            .spawn()
            .ok()?;
        let mut a = Self {
            hwnd,
            start: Instant::now(),
            last: Instant::now(),
            level: 0.,
            child,
            handles: [0; 3],
        };
        for (i, id) in ROLES.iter().enumerate() {
            let mask = [255u8; 128];
            let clear = [0u8; 128];
            let cur = CreateCursor(
                null_mut(),
                0,
                0,
                32,
                32,
                mask.as_ptr().cast(),
                clear.as_ptr().cast(),
            );
            if cur.is_null() || SetSystemCursor(cur, *id) == 0 {
                return None;
            }
            a.handles[i] = LoadCursorW(null_mut(), *id as usize as _) as usize;
        }
        Some(a)
    }
    pub unsafe fn frame(&mut self, color: u32, end: Option<(Instant, bool)>) {
        let mut info = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        if GetCursorInfo(&mut info) == 0
            || info.flags != CURSOR_SHOWING
            || !self.handles.contains(&(info.hCursor as usize))
        {
            ShowWindow(self.hwnd, SW_HIDE);
            return;
        }
        let t = self.start.elapsed().as_secs_f32();
        let dt = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        let ending = end.map_or(0., |(time, _)| time.elapsed().as_secs_f32());
        let target = if end.is_some() {
            1.
        } else {
            LEVEL.load(Relaxed) as f32 / 100.
        };
        self.level += (target - self.level)
            * (1. - (-dt / if target > self.level { 0.044 } else { 0.16 }).exp());
        let level = 0.1 + 0.88 * self.level + 0.022 * (t * 3.).sin();
        let alpha =
            ((1. - ending / 0.18).clamp(0., 1.) * (0.6 + 0.4 * (t / 0.12).min(1.)) * 255.) as u8;
        let color = if end.is_some_and(|(_, error)| error) {
            0xff5353
        } else {
            color
        };
        let pos = info.ptScreenPos;
        let scale = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(self.hwnd).max(96) as f32 / 96.;
        let n = (SIZE as f32 * scale) as i32;
        let dc = CreateCompatibleDC(null_mut());
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: n,
                biHeight: -n,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if !data.is_null() {
            let old = SelectObject(dc, bmp);
            let zoom = scale * (0.88 + 0.12 * (t / 0.12).min(1.));
            let buf = std::slice::from_raw_parts_mut(data as *mut u32, (n * n) as usize);
            for (i, p) in buf.iter_mut().enumerate() {
                let x = (i as i32 % n - n / 2) as f32;
                let y = (i as i32 / n - n / 2) as f32;
                let mut sum = 0u32;
                for (u, v) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    sum +=
                        (pixel((x + u) / zoom, (y + v) / zoom, level, color, t) >> 2) & 0x3f3f3f3f;
                }
                *p = sum;
            }
            let point = POINT {
                x: pos.x - n / 2,
                y: pos.y - n / 2,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
                BlendFlags: 0,
            };
            if UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &point,
                &SIZE_WH { cx: n, cy: n },
                dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) == 0
            {
                restore()
            }
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            SelectObject(dc, old);
        }
        DeleteObject(bmp);
        DeleteDC(dc);
    }
}
use windows_sys::Win32::Foundation::SIZE as SIZE_WH;
fn pixel(x: f32, y: f32, level: f32, color: u32, t: f32) -> u32 {
    let body = x.hypot(((y + 4.).abs() - 4.).max(0.));
    let cradle = ((x.hypot(y.max(0.)) - 8.).abs()).max(-y - 3.);
    let stem = x.abs().max((y - 10.).abs() - 2.);
    let base = (x.abs() - 4.).max((y - 12.).abs());
    let d = cradle.min(stem).min(base);
    if body < 4.2 {
        if y > 4.2 - 16.4 * level + 0.44 * (x * 0.52 + t * 3.).sin() {
            0xff000000 | color
        } else {
            0xfffafcff
        }
    } else if body < 5.4 {
        0xff172236
    } else if d < 1. {
        0xfffafcff
    } else if d < 2. {
        0xff172236
    } else {
        0
    }
}
impl Drop for Animation {
    fn drop(&mut self) {
        unsafe {
            restore();
            DestroyWindow(self.hwnd);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn level_changes_fill_without_moving_outline() {
        let color = 0x28d7ae;
        assert_eq!(pixel(0., -4., 1., color, 0.), 0xff28d7ae);
        assert_eq!(pixel(0., -4., 0., color, 0.), 0xfffafcff);
        for x in -16..16 {
            for y in -16..16 {
                let sample = |level| pixel(x as f32, y as f32, level, color, 1.);
                assert_eq!(sample(0.) >> 24, sample(1.) >> 24);
            }
        }
    }
}
