//! Tooltip of the display, shown while the mouse rests on it.

use std::ffi::c_void;

use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, Result, w};

use crate::widget::uses_light_theme;

pub struct Tooltip {
    window: HWND,
    owner: HWND,
    text: String,
}

impl Tooltip {
    /// Windows destroys the tooltip together with `owner`.
    pub fn new(owner: HWND) -> Result<Self> {
        unsafe {
            let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_BAR_CLASSES };
            let _ = InitCommonControlsEx(&controls);
            let style = WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX);
            let window = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, None, style, 0, 0, 0, 0, Some(owner), None, None, None)?;
            let tooltip = Self { window, owner, text: String::new() };
            tooltip.send_text(TTM_ADDTOOLW);
            // Line breaks only work with a maximum width.
            SendMessageW(window, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(2000)));
            SendMessageW(window, TTM_SETDELAYTIME, Some(WPARAM(TTDT_AUTOPOP as usize)), Some(LPARAM(30_000)));
            Ok(tooltip)
        }
    }

    /// Also updates the tooltip while it is visible.
    pub fn set_text(&mut self, text: String) {
        if self.text != text {
            self.text = text;
            let theme = if uses_light_theme(w!("SystemUsesLightTheme")) { PCWSTR::null() } else { w!("DarkMode_Explorer") };
            let _ = unsafe { SetWindowTheme(self.window, theme, None) };
            self.send_text(TTM_UPDATETIPTEXTW);
        }
    }

    fn send_text(&self, message: u32) {
        let text = HSTRING::from(&self.text);
        let tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: self.owner,
            uId: self.owner.0 as usize,
            lpszText: PWSTR(text.as_ptr().cast_mut()), // Windows copies the text
            ..Default::default()
        };
        unsafe { SendMessageW(self.window, message, None, Some(LPARAM((&raw const tool).cast::<c_void>() as isize))) };
    }
}
