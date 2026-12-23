//! Statistics window: traffic per day and month as tables with bars, below them the speed
//! of the last five minutes.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, PCWSTR, Result, w};

use crate::chart::{self, SAMPLES, Samples};
use crate::history::Row;
use crate::store::Store;
use crate::widget::{size, speed, uses_light_theme};
use crate::with_app;

const CLASS: PCWSTR = w!("TaskbarGaugeStatistics");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

const DAYS: i64 = 14;
const MONTHS: i64 = 12;

// Sizes in pixels at 100 % scaling
const MARGIN: i32 = 24;
const PANEL_GAP: i32 = 44;
const LABEL_WIDTH: i32 = 104;
const BAR_WIDTH: i32 = 120;
const VALUE_WIDTH: i32 = 82;
const PANEL_WIDTH: i32 = LABEL_WIDTH + BAR_WIDTH + 3 * VALUE_WIDTH;
const ROW_HEIGHT: i32 = 24;
const BAR_HEIGHT: i32 = 10;
const HEAD_HEIGHT: i32 = 60; // title and column headers
const WIDTH: i32 = 2 * MARGIN + 2 * PANEL_WIDTH + PANEL_GAP;
const MONTHS_LEFT: i32 = MARGIN + PANEL_WIDTH + PANEL_GAP;
const ROWS_TOP: i32 = MARGIN + HEAD_HEIGHT;
const SPEED_TOP: i32 = ROWS_TOP + DAYS as i32 * ROW_HEIGHT + 20;
const CHART_TOP: i32 = SPEED_TOP + 36;
const CHART_HEIGHT: i32 = 80;
const SAMPLE_WIDTH: i32 = 3;
const CHART_WIDTH: i32 = SAMPLES as i32 * SAMPLE_WIDTH; // the rest of the width is for the axis labels
const HINT_TOP: i32 = CHART_TOP + CHART_HEIGHT + ROW_HEIGHT + 8;
const HEIGHT: i32 = HINT_TOP + ROW_HEIGHT + 12;

/// The open window and how far each table is scrolled back in time
pub struct View {
    pub window: HWND,
    days_back: i64,
    months_back: i64,
    /// Rest of a wheel movement that is too small for a whole row (touchpads)
    wheel: i32,
}

impl View {
    fn scroll_days(&mut self, store: &Store, rows: i64) {
        self.days_back = scrolled(self.days_back, rows, store.span().0, DAYS);
    }

    fn scroll_months(&mut self, store: &Store, rows: i64) {
        self.months_back = scrolled(self.months_back, rows, store.span().1, MONTHS);
    }

    fn jump_to_month(&mut self, store: &Store, months_back: i64) {
        self.days_back = 0;
        self.scroll_days(store, store.days_since_month(months_back));
    }
}

/// New scroll position. The oldest record stays at the bottom at most.
fn scrolled(position: i64, rows: i64, recorded: i64, visible: i64) -> i64 {
    position.saturating_add(rows).clamp(0, (recorded - visible).max(0))
}

struct Colors {
    background: u32,
    text: u32,
    muted: u32,
    line: u32,
    down: u32,
    up: u32,
}

const LIGHT: Colors =
    Colors { background: 0xFFFFFF, text: 0x191919, muted: 0x666666, line: 0xE2E2E2, down: 0x257DE0, up: 0xF47230 };
const DARK: Colors =
    Colors { background: 0x191919, text: 0xEFEFEF, muted: 0x9C9C9C, line: 0x383838, down: 0x338CED, up: 0xE76624 };

pub fn register_class(instance: HINSTANCE) -> Result<()> {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: LoadIconW(Some(instance), PCWSTR(1 as _))?, // ID from build.rs
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 { Err(Error::from_thread()) } else { Ok(()) }
    }
}

/// Opens the window at the bottom right or brings the open one to the front.
pub fn open() -> Result<()> {
    unsafe {
        if let Some(window) = with_app(|app| app.statistics.as_ref().map(|view| view.window)).flatten() {
            let _ = ShowWindow(window, SW_RESTORE);
            let _ = SetForegroundWindow(window);
            return Ok(());
        }
        let dpi = GetDpiForSystem();
        let mut frame = RECT { right: WIDTH * dpi as i32 / 96, bottom: HEIGHT * dpi as i32 / 96, ..Default::default() };
        AdjustWindowRectExForDpi(&mut frame, STYLE, false, WINDOW_EX_STYLE(0), dpi)?;
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut area).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
        let (x, y) = ((area.right - width - 12).max(area.left), (area.bottom - height - 12).max(area.top));

        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0), CLASS, w!("TaskbarGauge – Statistics"), STYLE, x, y, width, height, None, None, None, None,
        )?;
        with_app(|app| app.statistics = Some(View { window, days_back: 0, months_back: 0, wheel: 0 }));
        let dark = BOOL::from(!uses_light_theme(w!("AppsUseLightTheme")));
        let _ = DwmSetWindowAttribute(
            window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), size_of::<BOOL>() as u32,
        );
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
    }
    Ok(())
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT => {
                let tables = with_view(|view, store| {
                    let days = store.last_days(view.days_back, DAYS);
                    let months = store.last_months(view.months_back, MONTHS);
                    [
                        (title(view.days_back, "Last 14 days", &days), days),
                        (title(view.months_back, "Last 12 months", &months), months),
                    ]
                });
                let mut paint = PAINTSTRUCT::default();
                let screen = BeginPaint(window, &mut paint);
                if let Some(tables) = tables {
                    with_app(|app| draw_buffered(window, screen, &tables, &app.samples));
                }
                let _ = EndPaint(window, &paint);
            }
            WM_ERASEBKGND => return LRESULT(1), // WM_PAINT fills the whole area
            WM_KEYDOWN => {
                let rows = match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_ESCAPE => {
                        let _ = DestroyWindow(window);
                        return LRESULT(0);
                    }
                    VK_UP => -1,
                    VK_DOWN => 1,
                    VK_PRIOR => -DAYS,
                    VK_NEXT => DAYS,
                    VK_HOME => i64::MIN / 2,
                    VK_END => i64::MAX / 2,
                    _ => return LRESULT(0),
                };
                with_view(|view, store| view.scroll_days(store, rows));
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_MOUSEWHEEL => {
                let over_months = mouse(window).0 >= MONTHS_LEFT - PANEL_GAP / 2;
                with_view(|view, store| {
                    view.wheel -= (wparam.0 >> 16) as i16 as i32 * 3; // three rows per notch
                    let rows = i64::from(view.wheel / WHEEL_DELTA as i32);
                    view.wheel %= WHEEL_DELTA as i32;
                    if over_months { view.scroll_months(store, rows) } else { view.scroll_days(store, rows) }
                });
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_MOUSEMOVE => {
                // Only the values under the mouse depend on its position.
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_LBUTTONDOWN => {
                if let Some(month) = month_under_mouse(window) {
                    with_view(|view, store| view.jump_to_month(store, month));
                    let _ = InvalidateRect(Some(window), None, false);
                }
            }
            WM_SETCURSOR if lparam.0 as u32 & 0xFFFF == HTCLIENT && month_under_mouse(window).is_some() => {
                if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(hand));
                }
                return LRESULT(1);
            }
            WM_DPICHANGED => {
                let frame = *(lparam.0 as *const RECT);
                let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
                let _ = SetWindowPos(window, None, frame.left, frame.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_DESTROY => {
                with_app(|app| app.statistics = None);
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

fn with_view<R>(f: impl FnOnce(&mut View, &Store) -> R) -> Option<R> {
    with_app(|app| app.statistics.as_mut().map(|view| f(view, &app.store))).flatten()
}

/// Mouse position in the window at 100 % scaling
fn mouse(window: HWND) -> (i32, i32) {
    let mut point = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut point);
        let _ = ScreenToClient(window, &mut point);
        let scale = (GetDpiForWindow(window) as i32).max(1);
        (point.x * 96 / scale, point.y * 96 / scale)
    }
}

/// The month under the mouse, counted back from the current one, if it has records.
fn month_under_mouse(window: HWND) -> Option<i64> {
    let row = month_row_at(mouse(window))?;
    with_view(|view, store| {
        let month = view.months_back + row;
        store.last_months(month, 1)[0].traffic.map(|_| month)
    })
    .flatten()
}

/// The chart column under the mouse, in seconds before now
fn second_at((x, y): (i32, i32)) -> Option<usize> {
    let inside = (MARGIN..MARGIN + CHART_WIDTH).contains(&x) && (CHART_TOP..CHART_TOP + CHART_HEIGHT).contains(&y);
    inside.then(|| ((MARGIN + CHART_WIDTH - 1 - x) / SAMPLE_WIDTH) as usize)
}

fn month_row_at((x, y): (i32, i32)) -> Option<i64> {
    let row = i64::from((y - ROWS_TOP).div_euclid(ROW_HEIGHT));
    ((MONTHS_LEFT..MONTHS_LEFT + PANEL_WIDTH).contains(&x) && (0..MONTHS).contains(&row)).then_some(row)
}

/// Heading of a table: its name, or the visible period when scrolled back.
fn title(position: i64, name: &str, rows: &[Row]) -> String {
    match (rows.first(), rows.last()) {
        (Some(newest), Some(oldest)) if position > 0 => format!("{} – {}", oldest.period, newest.period),
        _ => name.to_string(),
    }
}

/// Draws into an off-screen bitmap first, so the refresh every second does not flicker.
unsafe fn draw_buffered(window: HWND, screen: HDC, [days, months]: &[(String, Vec<Row>); 2], samples: &Samples) {
    unsafe {
        let mut area = RECT::default();
        if GetClientRect(window, &mut area).is_err() {
            return;
        }
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, area.right, area.bottom);
        let old_bitmap = SelectObject(dc, bitmap.into());
        let scale = GetDpiForWindow(window) as i32;
        let colors = if uses_light_theme(w!("AppsUseLightTheme")) { &LIGHT } else { &DARK };
        let canvas = Canvas { dc, scale, colors, text: font(scale, 13, w!("Segoe UI")), title: font(scale, 16, w!("Segoe UI Semibold")) };
        let old_font = SelectObject(dc, canvas.text.into());
        SetBkMode(dc, TRANSPARENT);

        canvas.fill(0, 0, WIDTH + 1, HEIGHT + 1, colors.background);
        canvas.panel(MARGIN, &days.0, &days.1);
        canvas.panel(MONTHS_LEFT, &months.0, &months.1);
        canvas.speeds(samples, second_at(mouse(window)));
        let hint = "Scroll to go back in time. Click a month to see its days. Home returns to today.";
        canvas.write(MARGIN, HINT_TOP, WIDTH - 2 * MARGIN, hint, colors.muted, DT_LEFT);
        let _ = BitBlt(screen, 0, 0, area.right, area.bottom, Some(dc), 0, 0, SRCCOPY);

        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(canvas.text.into());
        let _ = DeleteObject(canvas.title.into());
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
    }
}

unsafe fn font(scale: i32, height: i32, name: PCWSTR) -> HFONT {
    unsafe {
        CreateFontW(
            -height * scale / 96, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, name,
        )
    }
}

/// Drawing surface. All sizes are given for 100 % scaling and converted here.
struct Canvas {
    dc: HDC,
    scale: i32,
    colors: &'static Colors,
    text: HFONT,
    title: HFONT,
}

impl Canvas {
    unsafe fn panel(&self, x: i32, title: &str, rows: &[Row]) {
        let colors = self.colors;
        let values = x + LABEL_WIDTH + BAR_WIDTH;
        let column = |index: i32| values + index * VALUE_WIDTH;
        unsafe {
            SelectObject(self.dc, self.title.into());
            self.write(x, MARGIN - 4, PANEL_WIDTH, title, colors.text, DT_LEFT);
            SelectObject(self.dc, self.text.into());

            // The column headers double as the legend of the bars.
            let head = MARGIN + 28;
            self.write(column(0), head, VALUE_WIDTH, "Download", colors.muted, DT_RIGHT);
            self.write(column(1), head, VALUE_WIDTH, "Upload", colors.muted, DT_RIGHT);
            self.write(column(2), head, VALUE_WIDTH, "Total", colors.muted, DT_RIGHT);
            self.fill(column(1) - 72, head + 8, 8, 8, colors.down);
            self.fill(column(2) - 57, head + 8, 8, 8, colors.up);
            self.fill(x, ROWS_TOP - 4, PANEL_WIDTH, 1, colors.line);

            let largest = rows.iter().filter_map(|row| row.traffic).map(|traffic| traffic.total()).max().unwrap_or(0);
            for (index, row) in rows.iter().enumerate() {
                let y = ROWS_TOP + index as i32 * ROW_HEIGHT;
                self.write(x, y, LABEL_WIDTH, &row.label, colors.text, DT_LEFT);
                let Some(traffic) = row.traffic else {
                    self.write(column(2), y, VALUE_WIDTH, "–", colors.muted, DT_RIGHT);
                    continue;
                };
                let (down, up) = bar(traffic.down, traffic.up, largest);
                let top = y + (ROW_HEIGHT - BAR_HEIGHT) / 2;
                let gap = if down > 0 && up > 0 { 2 } else { 0 };
                self.fill(x + LABEL_WIDTH, top, down, BAR_HEIGHT, colors.down);
                self.fill(x + LABEL_WIDTH + down + gap, top, up, BAR_HEIGHT, colors.up);
                self.write(column(0), y, VALUE_WIDTH, &size(traffic.down), colors.text, DT_RIGHT);
                self.write(column(1), y, VALUE_WIDTH, &size(traffic.up), colors.text, DT_RIGHT);
                self.write(column(2), y, VALUE_WIDTH, &size(traffic.total()), colors.text, DT_RIGHT);
            }
        }
    }

    /// Stacked columns, the newest on the right. `second`: the sample under the mouse
    unsafe fn speeds(&self, samples: &Samples, second: Option<usize>) {
        let colors = self.colors;
        let (right, bottom) = (MARGIN + CHART_WIDTH, CHART_TOP + CHART_HEIGHT);
        let axis_max = samples.axis_max();
        unsafe {
            SelectObject(self.dc, self.title.into());
            self.write(MARGIN, SPEED_TOP, PANEL_WIDTH, "Speed", colors.text, DT_LEFT);
            SelectObject(self.dc, self.text.into());
            if let Some((second, sample)) = second.and_then(|second| Some((second, samples.get(second)?))) {
                let values = format!("{second} s ago: ↓ {}   ↑ {}", speed(sample.down), speed(sample.up));
                self.write(right - 400, SPEED_TOP, 400, &values, colors.text, DT_RIGHT);
            }

            for (share, value) in [(0, axis_max), (1, axis_max / 2.0), (2, 0.0)] {
                let y = CHART_TOP + share * CHART_HEIGHT / 2;
                self.fill(MARGIN, y, CHART_WIDTH, 1, colors.line);
                let label = if share == 2 { "0".to_string() } else { format!("{} MB/s", (value * 100.0).round() / 100.0) };
                self.write(right + 8, y - ROW_HEIGHT / 2, WIDTH - MARGIN - right - 8, &label, colors.muted, DT_LEFT);
            }
            for (index, sample) in samples.iter().enumerate() {
                let x = right - (index as i32 + 1) * SAMPLE_WIDTH;
                if second == Some(index) {
                    self.fill(x + 1, CHART_TOP, 1, CHART_HEIGHT, colors.muted);
                }
                let down = chart::height(sample.down, axis_max, CHART_HEIGHT);
                let total = chart::height(sample.down + sample.up, axis_max, CHART_HEIGHT);
                if down > 0 {
                    self.fill(x, bottom - down, SAMPLE_WIDTH, down, colors.down);
                }
                if total > down {
                    self.fill(x, bottom - total, SAMPLE_WIDTH, total - down, colors.up);
                }
            }
            self.write(MARGIN, bottom, 200, "5 minutes ago", colors.muted, DT_LEFT);
            self.write(right - 200, bottom, 200, "Now", colors.muted, DT_RIGHT);
        }
    }

    fn scaled(&self, value: i32) -> i32 {
        value * self.scale / 96
    }

    fn area(&self, x: i32, y: i32, width: i32, height: i32) -> RECT {
        let (left, top) = (self.scaled(x), self.scaled(y));
        RECT { left, top, right: self.scaled(x + width), bottom: top + self.scaled(height).max(1) }
    }

    unsafe fn fill(&self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            FillRect(self.dc, &self.area(x, y, width, height), brush);
            let _ = DeleteObject(brush.into());
        }
    }

    unsafe fn write(&self, x: i32, y: i32, width: i32, text: &str, color: u32, align: DRAW_TEXT_FORMAT) {
        let mut text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            SetTextColor(self.dc, colorref(color));
            let format = align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
            DrawTextW(self.dc, &mut text, &mut self.area(x, y, width, ROW_HEIGHT), format);
        }
    }
}

/// Lengths of the bar segments. The largest value fills the column except for a margin before the numbers.
fn bar(down: u64, up: u64, largest: u64) -> (i32, i32) {
    let length = |value: u64| match value {
        0 => 0,
        _ => ((value as f64 / largest as f64 * (BAR_WIDTH - 6) as f64).round() as i32).max(1),
    };
    (length(down), length(up))
}

/// Converts 0xRRGGBB to the order 0xBBGGRR that GDI expects
fn colorref(rgb: u32) -> COLORREF {
    COLORREF((rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_fit_and_small_values_stay_visible() {
        assert_eq!(bar(0, 0, 0), (0, 0));
        assert_eq!(bar(1, 0, 1_000_000), (1, 0));
        let (down, up) = bar(500, 500, 1000);
        assert_eq!((down, up), (57, 57));
        assert!(down + up + 2 <= BAR_WIDTH);
    }

    #[test]
    fn scrolling_stops_at_today_and_the_oldest_record() {
        assert_eq!(scrolled(0, -3, 100, 14), 0);
        assert_eq!(scrolled(0, 3, 100, 14), 3);
        assert_eq!(scrolled(80, i64::MAX / 2, 100, 14), 86);
        assert_eq!(scrolled(80, i64::MIN / 2, 100, 14), 0);
        assert_eq!(scrolled(0, 5, 3, 14), 0); // fewer records than rows
    }

    #[test]
    fn clicks_hit_the_right_month() {
        assert_eq!(month_row_at((MONTHS_LEFT, ROWS_TOP)), Some(0));
        assert_eq!(month_row_at((MONTHS_LEFT + 5, ROWS_TOP + 3 * ROW_HEIGHT - 1)), Some(2));
        assert_eq!(month_row_at((MONTHS_LEFT, ROWS_TOP - 1)), None);
        assert_eq!(month_row_at((MONTHS_LEFT, ROWS_TOP + 12 * ROW_HEIGHT)), None);
        assert_eq!(month_row_at((MARGIN, ROWS_TOP)), None);
    }

    #[test]
    fn mouse_finds_the_sample() {
        assert_eq!(second_at((MARGIN + CHART_WIDTH - 1, CHART_TOP)), Some(0));
        assert_eq!(second_at((MARGIN, CHART_TOP)), Some(SAMPLES - 1));
        assert_eq!(second_at((MARGIN + CHART_WIDTH, CHART_TOP)), None);
        assert_eq!(second_at((MARGIN, CHART_TOP - 1)), None);
    }

    #[test]
    fn colors_are_converted_to_bgr() {
        assert_eq!(colorref(0x257DE0).0, 0xE07D25);
    }
}
