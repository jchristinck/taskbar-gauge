//! The window inside the taskbar, with a transparent background.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, PCWSTR, Result, w};

use crate::chart::Speed;
use crate::store::Store;
use crate::tooltip::Tooltip;

// Sizes in pixels at 100 % scaling
const TOTAL_WIDTH: i32 = 76;
const LINE_HEIGHT: i32 = 18;
const ROW_HEIGHT: i32 = 24; // half of the taskbar in Windows 11, less if it is lower
const FONT_SIZE: i32 = 13;
const LOAD_WIDTH: i32 = 78; // two devices, one above the other, to the left of the speeds
const LOAD_BAR: i32 = 66; // below name and percentage
const LOAD_BAR_TOP: i32 = 16;
const LOAD_BAR_HEIGHT: i32 = 4;

// Brightness is opacity here, see `blend`.
const BAR_EMPTY: u32 = 0x0050_5050;
const BAR_FILLED: u32 = 0x00E6_E6E6;

// From this percentage on a bar is yellow or red.
const HIGH_LOAD: f64 = 70.0;
const VERY_HIGH_LOAD: f64 = 90.0;

pub struct Widget {
    window: HWND,
    taskbar: HWND,
    tooltip: Option<Tooltip>,
    /// Number of columns with bars
    columns: i32,
}

pub fn find_taskbar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok() }
}

pub fn register_class(
    instance: HINSTANCE,
    procedure: extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
) -> Result<()> {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("TaskbarGauge"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 { Err(Error::from_thread()) } else { Ok(()) }
    }
}

impl Widget {
    pub fn new(taskbar: HWND) -> Result<Self> {
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE, w!("TaskbarGauge"), None, WS_CHILD | WS_VISIBLE,
                0, 0, 0, 0, Some(taskbar), None, None, None,
            )?
        };
        Ok(Self { window, taskbar, tooltip: Tooltip::new(window).ok(), columns: 0 })
    }

    pub fn set_tooltip(&mut self, text: String) {
        if let Some(tooltip) = &mut self.tooltip {
            tooltip.set_text(text);
        }
    }

    pub fn is_alive_in(&self, taskbar: HWND) -> bool {
        self.taskbar == taskbar && unsafe { IsWindow(Some(self.window)).as_bool() }
    }

    fn scaled(&self, value: i32) -> i32 {
        value * unsafe { GetDpiForWindow(self.taskbar) } as i32 / 96
    }

    fn width(&self, store: &Store) -> i32 {
        self.scaled(self.columns * LOAD_WIDTH + store.unit.column_width() + TOTAL_WIDTH)
    }

    /// Places the display to the left of the notification area (arrow, icons, clock).
    pub fn place(&self, store: &Store) {
        let Some(bar) = rect(self.taskbar) else { return };
        let tray = unsafe { FindWindowExW(Some(self.taskbar), None, w!("TrayNotifyWnd"), None) };
        let edge = tray.ok().and_then(rect).map_or(bar.right, |tray| tray.left) - bar.left;
        let width = self.width(store);
        let x = (edge - width - store.offset).max(0);
        unsafe {
            let _ = SetWindowPos(self.window, Some(HWND_TOP), x, 0, width, bar.bottom - bar.top, SWP_NOACTIVATE);
        }
    }

    /// `loads`: name and value of each bar, from 0.0 to 1.0
    pub fn render(&mut self, speeds: Speed, loads: &[(&str, f64)], store: &Store) {
        self.columns = (loads.len() as i32 + 1) / 2;
        let Some(bar) = rect(self.taskbar) else { return };
        let (width, height) = (self.width(store), bar.bottom - bar.top);
        if width <= 0 || height <= 0 {
            return;
        }
        let line = self.scaled(LINE_HEIGHT);
        let split = width - self.scaled(TOTAL_WIDTH);
        let left = split - self.scaled(store.unit.column_width());
        let row_height = (height / 2).clamp(line, self.scaled(ROW_HEIGHT));
        // Without bars the text is in the middle of its row.
        let top = height / 2 - row_height + if loads.is_empty() { (row_height - line) / 2 } else { 0 };
        let cell = |left, right, row| RECT { left, right, top: top + row * row_height, bottom: top + row * row_height + line };
        let mut texts = vec![
            (format!("↑: {}", store.unit.format(speeds.up)), cell(left, split, 0), DT_LEFT),
            (format!("↓: {}", store.unit.format(speeds.down)), cell(left, split, 1), DT_LEFT),
            ("Total traffic:".to_string(), cell(split, width, 0), DT_CENTER),
            (size(store.today.total()), cell(split, width, 1), DT_CENTER),
        ];
        let dark_text = uses_light_theme(w!("SystemUsesLightTheme"));
        let (mut bars, mut colored) = (Vec::new(), Vec::new());
        for (index, (name, load)) in (0..).zip(loads) {
            let start = self.scaled(index / 2 * LOAD_WIDTH);
            let length = self.scaled(LOAD_BAR);
            let area = cell(start, start + length, index % 2);
            texts.push((name.to_string(), area, DT_LEFT));
            texts.push((format!("{:.0}%", load * 100.0), area, DT_RIGHT));
            let top = area.top + self.scaled(LOAD_BAR_TOP);
            let bar = |width| RECT { left: start, top, right: start + width, bottom: top + self.scaled(LOAD_BAR_HEIGHT) };
            bars.push((bar(length), BAR_EMPTY));
            let filled = bar((load * f64::from(length)).round() as i32);
            match load_color(*load, dark_text) {
                Some(color) => colored.push((filled, color)),
                None => bars.push((filled, BAR_FILLED)),
            }
        }
        self.place(store);
        self.draw((width, height), dark_text, &texts, &bars, &colored);
    }

    /// `bars` have the color of the text, `colored` have their own.
    fn draw(
        &self, (width, height): (i32, i32), dark_text: bool, texts: &[(String, RECT, DRAW_TEXT_FORMAT)],
        bars: &[(RECT, u32)], colored: &[(RECT, u32)],
    ) {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // rows from top to bottom
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return;
            };
            let font = CreateFontW(
                -self.scaled(FONT_SIZE), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
            );
            let old_bitmap = SelectObject(dc, bitmap.into());
            let old_font = SelectObject(dc, font.into());

            // Draw white on black. The brightness then serves as the opacity of the text.
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            SetBkMode(dc, TRANSPARENT);
            for (text, area, align) in texts {
                let mut text: Vec<u16> = text.encode_utf16().collect();
                DrawTextW(dc, &mut text, &mut area.clone(), *align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
            }
            for (area, brightness) in bars {
                let brush = CreateSolidBrush(COLORREF(*brightness));
                FillRect(dc, area, brush);
                let _ = DeleteObject(brush.into());
            }
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (width * height) as usize);
            for pixel in pixels.iter_mut() {
                *pixel = blend(*pixel, dark_text);
            }
            for (area, color) in colored {
                for y in area.top.max(0)..area.bottom.min(height) {
                    for x in area.left.max(0)..area.right.min(width) {
                        pixels[(y * width + x) as usize] = 0xFF00_0000 | color;
                    }
                }
            }

            let mode = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let _ = UpdateLayeredWindow(
                self.window, None, None, Some(&SIZE { cx: width, cy: height }), Some(dc),
                Some(&POINT::default()), COLORREF(0), Some(&mode), ULW_ALPHA,
            );

            SelectObject(dc, old_font);
            SelectObject(dc, old_bitmap);
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }
}

impl Drop for Widget {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// Color (RGB) of a bar with a high load, matching the displayed percentage. `None`: like the text
fn load_color(load: f64, dark_text: bool) -> Option<u32> {
    let percent = (load * 100.0).round();
    let (yellow, red) = if dark_text { (0xB8_6E00, 0xC4_2B1C) } else { (0xFF_C83D, 0xFF_5A4F) };
    if percent >= VERY_HIGH_LOAD {
        Some(red)
    } else if percent >= HIGH_LOAD {
        Some(yellow)
    } else {
        None
    }
}

/// Turns a pixel's average brightness into text opacity (ClearType tints the channels
/// differently). The color is multiplied by alpha, as Windows expects. The background keeps
/// alpha 1, which is practically invisible but still receives mouse clicks.
fn blend(pixel: u32, dark_text: bool) -> u32 {
    let alpha = (((pixel >> 16 & 0xFF) + (pixel >> 8 & 0xFF) + (pixel & 0xFF)) / 3).max(1);
    let color = if dark_text || alpha == 1 { 0 } else { alpha };
    alpha << 24 | color << 16 | color << 8 | color
}

fn rect(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window, &mut rect).ok()? };
    Some(rect)
}

/// `SystemUsesLightTheme` applies to the taskbar, `AppsUseLightTheme` to windows.
pub fn uses_light_theme(name: PCWSTR) -> bool {
    let (mut value, mut bytes) = (0u32, 4u32);
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            name, RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut bytes),
        )
    };
    result.0 == 0 && value == 1
}

pub const MB: f64 = 1024.0 * 1024.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SpeedUnit {
    #[default]
    Megabytes,
    /// 1,000,000 bits, as internet providers count
    Megabits,
}

impl SpeedUnit {
    pub fn name(self) -> &'static str {
        match self {
            Self::Megabytes => "MB/s",
            Self::Megabits => "Mbit/s",
        }
    }

    pub fn convert(self, bytes: f64) -> f64 {
        match self {
            Self::Megabytes => bytes / MB,
            Self::Megabits => bytes * 8.0 / 1e6,
        }
    }

    pub fn format(self, bytes: f64) -> String {
        format!("{} {}", number(self.convert(bytes)), self.name())
    }

    /// Width of the speeds in the taskbar at 100 % scaling, just enough for the longest number
    fn column_width(self) -> i32 {
        match self {
            Self::Megabytes => 80,
            Self::Megabits => 88,
        }
    }
}

pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 { format!("{} GB", number(mb / 1024.0)) } else { format!("{} MB", number(mb)) }
}

fn number(value: f64) -> String {
    let decimals = if value < 99.995 { 2 } else if value < 999.95 { 1 } else { 0 };
    format!("{value:.decimals$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_speeds_and_sizes() {
        assert_eq!(SpeedUnit::Megabytes.format(0.38 * MB), "0.38 MB/s");
        assert_eq!(SpeedUnit::Megabytes.format(112.34 * MB), "112.3 MB/s");
        assert_eq!(SpeedUnit::Megabytes.format(1234.5 * MB), "1234 MB/s");
        assert_eq!(SpeedUnit::Megabits.format(124_990_000.0), "999.9 Mbit/s");
        assert_eq!(SpeedUnit::Megabits.format(1_250_000.0), "10.00 Mbit/s");
        assert_eq!(size(500 * 1024 * 1024), "500.0 MB");
        assert_eq!(size((8.56 * 1024.0 * MB) as u64), "8.56 GB");
    }

    #[test]
    fn high_load_is_colored() {
        assert_eq!(load_color(0.694, false), None);
        assert_eq!(load_color(0.695, false), Some(0xFF_C83D)); // displayed as 70 %
        assert_eq!(load_color(0.894, false), Some(0xFF_C83D));
        assert_eq!(load_color(0.9, false), Some(0xFF_5A4F));
        assert_ne!(load_color(1.0, true), load_color(1.0, false));
    }

    #[test]
    fn blends_text_and_background() {
        assert_eq!(blend(0, false), 0x0100_0000);
        assert_eq!(blend(0x00FF_FFFF, false), 0xFFFF_FFFF);
        assert_eq!(blend(0x0080_8080, true), 0x8000_0000);
    }
}
