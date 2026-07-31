use std::cell::Cell;
use std::ffi::c_void;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DEFAULT_GUI_FONT, GetMonitorInfoW, GetStockObject, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromRect,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_ZEROONFAILURE, RegGetValueW,
};
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::TextServices::{ITfComposition, ITfContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_TOPMOST, LB_ADDSTRING, LB_RESETCONTENT, LB_SETCURSEL,
    LB_SETITEMHEIGHT, LBS_HASSTRINGS, LBS_NOINTEGRALHEIGHT, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOSENDCHANGING, SendMessageW, SetWindowPos, ShowWindow, WINDOW_STYLE,
    WM_SETFONT, WS_BORDER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, Result};
use wiretype_core::EngineUpdate;
use wiretype_settings::CandidateTheme;

pub(crate) struct CandidateWindow {
    window: HWND,
    owner: HWND,
    dark_mode: Cell<bool>,
}

impl CandidateWindow {
    pub(crate) fn create(owner: HWND, module: HINSTANCE, theme: CandidateTheme) -> Result<Self> {
        let class = wide_null("LISTBOX");
        let style =
            WS_POPUP | WS_BORDER | WINDOW_STYLE((LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT) as u32);
        let extended = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let owner = (!owner.0.is_null()).then_some(owner);
        let window = unsafe {
            CreateWindowExW(
                extended,
                PCWSTR(class.as_ptr()),
                PCWSTR::null(),
                style,
                0,
                0,
                1,
                1,
                owner,
                None,
                Some(module),
                None,
            )?
        };
        let font = unsafe { GetStockObject(DEFAULT_GUI_FONT) };
        unsafe {
            SendMessageW(
                window,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
        let dark_mode = resolve_dark_mode(theme);
        apply_theme(window, dark_mode);
        Ok(Self {
            window,
            owner: owner.unwrap_or_default(),
            dark_mode: Cell::new(dark_mode),
        })
    }

    pub(crate) fn update(
        &self,
        context: &ITfContext,
        edit_cookie: u32,
        composition: Option<&ITfComposition>,
        update: &EngineUpdate,
        theme: CandidateTheme,
        show_code_hints: bool,
    ) -> Result<()> {
        let dark_mode = resolve_dark_mode(theme);
        if dark_mode != self.dark_mode.get() {
            apply_theme(self.window, dark_mode);
            self.dark_mode.set(dark_mode);
        }
        if !update.candidate_window_visible || update.candidates.is_empty() {
            self.hide();
            return Ok(());
        }

        unsafe {
            SendMessageW(self.window, LB_RESETCONTENT, None, None);
        }
        let mut longest = 0usize;
        for (index, candidate) in update.candidates.iter().enumerate() {
            let label = if show_code_hints {
                format!(
                    "{}. {}    {}",
                    index + 1,
                    candidate.text,
                    candidate.annotation
                )
            } else {
                format!("{}. {}", index + 1, candidate.text)
            };
            longest = longest.max(label.chars().count());
            let label = wide_null(&label);
            unsafe {
                SendMessageW(
                    self.window,
                    LB_ADDSTRING,
                    None,
                    Some(LPARAM(label.as_ptr() as isize)),
                );
            }
        }
        if let Some(index) = update.highlighted_index {
            unsafe {
                SendMessageW(self.window, LB_SETCURSEL, Some(WPARAM(index)), None);
            }
        }

        let anchor = anchor_rect(context, edit_cookie, composition)?;
        let dpi_window = if !self.owner.0.is_null() {
            self.owner
        } else {
            self.window
        };
        let dpi = unsafe { GetDpiForWindow(dpi_window) }.max(96);
        let row_height = scale(28, dpi).max(24);
        let width = scale((longest as i32 * 9 + 36).clamp(260, 640), dpi);
        let height = row_height * update.candidates.len() as i32 + scale(6, dpi);
        unsafe {
            SendMessageW(
                self.window,
                LB_SETITEMHEIGHT,
                Some(WPARAM(0)),
                Some(LPARAM(row_height as isize)),
            );
        }

        let (x, y) = place_near_anchor(anchor, width, height, dpi);
        unsafe {
            SetWindowPos(
                self.window,
                Some(HWND_TOPMOST),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOSENDCHANGING,
            )?;
            let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
        }
        Ok(())
    }

    pub(crate) fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
        }
    }
}

fn apply_theme(window: HWND, dark_mode: bool) {
    let theme = wide_null(if dark_mode {
        "DarkMode_Explorer"
    } else {
        "Explorer"
    });
    unsafe {
        let _ = SetWindowTheme(window, PCWSTR(theme.as_ptr()), PCWSTR::null());
    }
}

fn system_uses_dark_apps() -> bool {
    let subkey = wide_null(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = wide_null("AppsUseLightTheme");
    let mut value = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_DWORD | RRF_ZEROONFAILURE,
            None,
            Some((&mut value as *mut u32).cast::<c_void>()),
            Some(&mut size),
        )
    };
    status.0 == 0 && value == 0
}

fn resolve_dark_mode(theme: CandidateTheme) -> bool {
    match theme {
        CandidateTheme::System => system_uses_dark_apps(),
        CandidateTheme::Light => false,
        CandidateTheme::Dark => true,
    }
}

impl Drop for CandidateWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

fn anchor_rect(
    context: &ITfContext,
    edit_cookie: u32,
    composition: Option<&ITfComposition>,
) -> Result<RECT> {
    let range = match composition {
        Some(composition) => unsafe { composition.GetRange()? },
        None => crate::tsf::get_selection_range(context, edit_cookie)?,
    };
    let view = unsafe { context.GetActiveView()? };
    let mut rect = RECT::default();
    let mut clipped = false.into();
    unsafe {
        view.GetTextExt(edit_cookie, &range, &mut rect, &mut clipped)?;
    }
    Ok(rect)
}

fn place_near_anchor(anchor: RECT, width: i32, height: i32, dpi: u32) -> (i32, i32) {
    let gap = scale(4, dpi);
    let monitor = unsafe { MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    let has_monitor = unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool();
    let work = if has_monitor { info.rcWork } else { anchor };

    let mut x = anchor.left;
    let mut y = anchor.bottom + gap;
    if x + width > work.right {
        x = work.right - width;
    }
    if x < work.left {
        x = work.left;
    }
    if y + height > work.bottom {
        y = anchor.top - height - gap;
    }
    if y < work.top {
        y = work.top;
    }
    (x, y)
}

fn scale(value: i32, dpi: u32) -> i32 {
    value.saturating_mul(dpi as i32) / 96
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_flips_above_when_bottom_space_is_insufficient() {
        let anchor = RECT {
            left: 100,
            top: 900,
            right: 110,
            bottom: 920,
        };
        let (_, y) = place_near_anchor(anchor, 300, 200, 96);
        assert!(y <= anchor.top);
    }

    #[test]
    fn dpi_scaling_is_linear() {
        assert_eq!(scale(28, 96), 28);
        assert_eq!(scale(28, 192), 56);
    }
}
