//! Statistics window: traffic per day and month as tables with bars or as charts, below
//! them the speed of the last five minutes. The gear switches to the settings (settings.rs).

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, PCWSTR, Result, w};

use crate::chart::{self, SAMPLES, Samples};
use crate::history::{self, Comparison, Row, Traffic};
use crate::settings;
use crate::store::Store;
use crate::widget::{MB, SpeedUnit, size, uses_light_theme};
use crate::{App, with_app};

const CLASS: PCWSTR = w!("TaskbarGaugeStatistics");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

const DAYS: i64 = 14;
const MONTHS: i64 = 12;

// Sizes in pixels at 100 % scaling
pub const MARGIN: i32 = 24;
const PANEL_GAP: i32 = 44;
const LABEL_WIDTH: i32 = 104;
const BAR_WIDTH: i32 = 120;
const VALUE_WIDTH: i32 = 82;
pub const PANEL_WIDTH: i32 = LABEL_WIDTH + BAR_WIDTH + 3 * VALUE_WIDTH;
pub const ROW_HEIGHT: i32 = 22;
const BAR_HEIGHT: i32 = 10;
const HEAD_HEIGHT: i32 = 60; // title and column headers
const WIDTH: i32 = 2 * MARGIN + 2 * PANEL_WIDTH + PANEL_GAP;
pub const MONTHS_LEFT: i32 = MARGIN + PANEL_WIDTH + PANEL_GAP;
pub const ROWS_TOP: i32 = MARGIN + HEAD_HEIGHT;
const BUTTON_TOP: i32 = MARGIN - 3; // "Table" and "Chart" next to the title
const BUTTON_WIDTH: i32 = 50;
pub const BUTTON_HEIGHT: i32 = 20;
const PLOT_TOP: i32 = ROWS_TOP + ROW_HEIGHT + 12; // below the values of one period
const PLOT_WIDTH: i32 = 406; // the rest of the panel is for the axis labels
const SUMMARY_GAP: i32 = 6; // between the rows and their total
const LAST_ROW: i32 = DAYS as i32 + 1; // after the days: total and average
const SPEED_TOP: i32 = ROWS_TOP + (LAST_ROW + 1) * ROW_HEIGHT + SUMMARY_GAP + 14;
const CHART_TOP: i32 = SPEED_TOP + 32;
const CHART_HEIGHT: i32 = 80;
const SAMPLE_WIDTH: i32 = 3;
const CHART_WIDTH: i32 = SAMPLES as i32 * SAMPLE_WIDTH; // the rest of the width is for the axis labels
const HINT_TOP: i32 = CHART_TOP + CHART_HEIGHT + ROW_HEIGHT + 6;
pub const HEIGHT: i32 = HINT_TOP + ROW_HEIGHT + 10;
const GEAR_SIZE: i32 = 32;
const GEAR_LEFT: i32 = WIDTH - MARGIN - GEAR_SIZE;
const GEAR_TOP: i32 = HINT_TOP - 6;

/// What a click in the window can do
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Panel (0: days, 1: months) and whether to show it as a chart
    View(usize, bool),
    /// Months before the current one
    Month(i64),
    Settings,
    Back,
    /// Shows or hides all bars at once
    AllBars,
    /// Position in the list of devices
    Bar(usize),
    Unit(SpeedUnit),
    Autostart,
    Repository,
    DataFolder,
}

/// The open window and how far each table is scrolled back in time
pub struct View {
    pub window: HWND,
    /// Shows the settings instead of the statistics
    pub settings: bool,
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

pub struct Colors {
    pub background: u32,
    pub text: u32,
    pub muted: u32,
    pub line: u32,
    pub down: u32,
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

/// Shows the settings or the statistics in the open window.
fn show_page(window: HWND, settings: bool) {
    with_view(|view, _| view.settings = settings);
    if settings {
        with_app(App::list_devices);
    }
    let title = if settings { w!("TaskbarGauge – Settings") } else { w!("TaskbarGauge – Statistics") };
    unsafe {
        let _ = SetWindowTextW(window, title);
        let _ = InvalidateRect(Some(window), None, false);
    }
}

/// Opens the window at the bottom right or brings the open one to the front.
pub fn open(settings: bool) -> Result<()> {
    unsafe {
        if let Some(window) = with_app(|app| app.statistics.as_ref().map(|view| view.window)).flatten() {
            show_page(window, settings);
            let _ = ShowWindow(window, SW_RESTORE);
            let _ = SetForegroundWindow(window);
            return Ok(());
        }
        let dpi = GetDpiForSystem();
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut area).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
        let (width, height) = window_size(dpi, &area)?;
        let (x, y) = ((area.right - width - 12).max(area.left), (area.bottom - height - 12).max(area.top));

        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0), CLASS, None, STYLE, x, y, width, height, None, None, None, None,
        )?;
        with_app(|app| app.statistics = Some(View { window, settings, days_back: 0, months_back: 0, wheel: 0 }));
        show_page(window, settings);
        let dark = BOOL::from(!uses_light_theme(w!("AppsUseLightTheme")));
        let _ = DwmSetWindowAttribute(
            window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), size_of::<BOOL>() as u32,
        );
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
    }
    Ok(())
}

/// Size of the window including its frame. If it does not fit into `area` (the screen without
/// the taskbar), everything is drawn smaller.
fn window_size(dpi: u32, area: &RECT) -> Result<(i32, i32)> {
    let mut frame = RECT::default();
    unsafe { AdjustWindowRectExForDpi(&mut frame, STYLE, false, WINDOW_EX_STYLE(0), dpi)? };
    let (frame_width, frame_height) = (frame.right - frame.left, frame.bottom - frame.top);
    let scale = scale_for(area.right - area.left - frame_width, area.bottom - area.top - frame_height, dpi);
    Ok((WIDTH * scale / 96 + frame_width, HEIGHT * scale / 96 + frame_height))
}

/// Largest scale (96 is 100 %) at which the content fits into the given size, at most `dpi`
fn scale_for(width: i32, height: i32, dpi: u32) -> i32 {
    // Inverse of `needed * scale / 96`, which is rounded down
    let fitting = |available: i32, needed: i32| ((available + 1) * 96 - 1) / needed;
    fitting(width, WIDTH).min(fitting(height, HEIGHT)).clamp(1, dpi.max(1) as i32)
}

/// Scale of the window's content, see `window_size`
fn scale(window: HWND) -> i32 {
    let mut area = RECT::default();
    unsafe {
        let _ = GetClientRect(window, &mut area);
        scale_for(area.right, area.bottom, GetDpiForWindow(window))
    }
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT => {
                let tables = with_view(|view, store| {
                    [
                        Table::new(view.days_back, "Last 14 days", "Average per day", store.last_days(view.days_back, DAYS)),
                        Table::new(view.months_back, "Last 12 months", "Average per month", store.last_months(view.months_back, MONTHS)),
                    ]
                });
                let mut paint = PAINTSTRUCT::default();
                let screen = BeginPaint(window, &mut paint);
                if let Some(tables) = tables {
                    with_app(|app| draw_buffered(window, screen, &tables, app));
                }
                let _ = EndPaint(window, &paint);
            }
            WM_ERASEBKGND => return LRESULT(1), // WM_PAINT fills the whole area
            WM_KEYDOWN => {
                let settings = shows_settings();
                let rows = match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_ESCAPE if settings => {
                        show_page(window, false);
                        return LRESULT(0);
                    }
                    _ if settings => return LRESULT(0),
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
            WM_MOUSEWHEEL if !shows_settings() => {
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
                // Values and highlights depend on the position of the mouse.
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_LBUTTONDOWN => {
                match target_under_mouse(window) {
                    Some(Target::View(panel, chart)) => {
                        with_app(|app| {
                            app.store.charts[panel] = chart;
                            app.store.save();
                        });
                    }
                    Some(Target::Month(month)) => {
                        with_view(|view, store| view.jump_to_month(store, month));
                    }
                    Some(Target::Settings) => show_page(window, true),
                    Some(Target::Back) => show_page(window, false),
                    Some(target) => settings::apply(target),
                    None => {}
                }
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_SETCURSOR if lparam.0 as u32 & 0xFFFF == HTCLIENT && target_under_mouse(window).is_some() => {
                if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(hand));
                }
                return LRESULT(1);
            }
            WM_DPICHANGED => {
                let frame = *(lparam.0 as *const RECT);
                let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(MonitorFromRect(&frame, MONITOR_DEFAULTTONEAREST), &mut monitor);
                let (width, height) = window_size(wparam.0 as u32 & 0xFFFF, &monitor.rcWork)
                    .unwrap_or((frame.right - frame.left, frame.bottom - frame.top));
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

fn shows_settings() -> bool {
    with_view(|view, _| view.settings).unwrap_or(false)
}

/// Mouse position in the window at 100 % scaling
fn mouse(window: HWND) -> (i32, i32) {
    let mut point = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut point);
        let _ = ScreenToClient(window, &mut point);
        let scale = scale(window);
        (point.x * 96 / scale, point.y * 96 / scale)
    }
}

fn target_under_mouse(window: HWND) -> Option<Target> {
    let mouse = mouse(window);
    if shows_settings() {
        return with_app(|app| settings::target_at(mouse, app.devices.len())).flatten();
    }
    with_view(|view, store| {
        if gear_at(mouse) {
            return Some(Target::Settings);
        }
        if let Some((panel, chart)) = button_at(mouse) {
            return Some(Target::View(panel, chart));
        }
        let month = view.months_back + row_at(MONTHS_LEFT, MONTHS as i32, store.charts[1], mouse)? as i64;
        store.last_months(month, 1)[0].traffic.map(|_| Target::Month(month)) // only months with records
    })
    .flatten()
}

fn gear_at((x, y): (i32, i32)) -> bool {
    (GEAR_LEFT..GEAR_LEFT + GEAR_SIZE).contains(&x) && (GEAR_TOP..GEAR_TOP + GEAR_SIZE).contains(&y)
}

/// The chart column under the mouse, in seconds before now
fn second_at((x, y): (i32, i32)) -> Option<usize> {
    let inside = (MARGIN..MARGIN + CHART_WIDTH).contains(&x) && (CHART_TOP..CHART_TOP + CHART_HEIGHT).contains(&y);
    inside.then(|| ((MARGIN + CHART_WIDTH - 1 - x) / SAMPLE_WIDTH) as usize)
}

/// The row or chart column under the mouse in the panel that starts at `left`, 0 is the newest.
fn row_at(left: i32, count: i32, chart: bool, (x, y): (i32, i32)) -> Option<usize> {
    let index = if chart {
        let (first, width) = plot_columns(left, count);
        let inside = (PLOT_TOP..plot_bottom(count) + ROW_HEIGHT).contains(&y);
        inside.then(|| count - 1 - (x - first).div_euclid(width))?
    } else {
        (left..left + PANEL_WIDTH).contains(&x).then(|| (y - ROWS_TOP).div_euclid(ROW_HEIGHT))?
    };
    (0..count).contains(&index).then_some(index as usize)
}

/// Left edge of the oldest chart column and the width of each column including the space around it
fn plot_columns(left: i32, count: i32) -> (i32, i32) {
    let width = PLOT_WIDTH / count;
    (left + (PLOT_WIDTH - count * width) / 2, width)
}

/// The chart and the labels below it take up the same space as the rows of the table.
fn plot_bottom(count: i32) -> i32 {
    ROWS_TOP + (count - 1) * ROW_HEIGHT
}

/// Left edge of the button "Table" (0) or "Chart" (1) of a panel
fn button_left(left: i32, index: i32) -> i32 {
    left + PANEL_WIDTH - (2 - index) * BUTTON_WIDTH
}

/// The panel (0: days, 1: months) of the button under the mouse and whether it stands for the chart
fn button_at((x, y): (i32, i32)) -> Option<(usize, bool)> {
    let panel = usize::from(x >= MONTHS_LEFT);
    let index = (x - button_left([MARGIN, MONTHS_LEFT][panel], 0)).div_euclid(BUTTON_WIDTH);
    let inside = (BUTTON_TOP..BUTTON_TOP + BUTTON_HEIGHT).contains(&y) && (0..2).contains(&index);
    inside.then_some((panel, index == 1))
}

/// Heading of a table: its name, or the visible period when scrolled back.
fn title(position: i64, name: &str, rows: &[Row]) -> String {
    match (rows.first(), rows.last()) {
        (Some(newest), Some(oldest)) if position > 0 => format!("{} – {}", oldest.period, newest.period),
        _ => name.to_string(),
    }
}

struct Table {
    title: String,
    rows: Vec<Row>,
    average_label: &'static str,
    average: Option<Traffic>,
}

impl Table {
    /// `position`: how far the table is scrolled back
    fn new(position: i64, name: &str, average_label: &'static str, rows: Vec<Row>) -> Self {
        // The current day or month is not complete, it would lower the average.
        let average = history::average(&rows[usize::from(position == 0)..]);
        Self { title: title(position, name, &rows), rows, average_label, average }
    }
}

/// Difference in percent, for example "+12%"
fn change(current: u64, previous: u64) -> String {
    if previous == 0 {
        return "–".to_string();
    }
    match ((current as f64 / previous as f64 - 1.0) * 100.0).round() as i64 {
        0 => "0%".to_string(),
        percent => format!("{percent:+}%"),
    }
}

/// Draws into an off-screen bitmap first, so the refresh every second does not flicker.
unsafe fn draw_buffered(window: HWND, screen: HDC, [days, months]: &[Table; 2], app: &App) {
    unsafe {
        let mut area = RECT::default();
        if GetClientRect(window, &mut area).is_err() {
            return;
        }
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, area.right, area.bottom);
        let old_bitmap = SelectObject(dc, bitmap.into());
        let scale = scale(window);
        let colors = if uses_light_theme(w!("AppsUseLightTheme")) { &LIGHT } else { &DARK };
        let canvas = Canvas {
            dc,
            scale,
            colors,
            text: font(scale, 13, w!("Segoe UI")),
            title: font(scale, 16, w!("Segoe UI Semibold")),
            icons: font(scale, 14, w!("Segoe MDL2 Assets")),
            gear: font(scale, 20, w!("Segoe MDL2 Assets")),
        };
        let old_font = SelectObject(dc, canvas.text.into());
        SetBkMode(dc, TRANSPARENT);

        let brush = CreateSolidBrush(colorref(colors.background));
        FillRect(dc, &area, brush);
        let _ = DeleteObject(brush.into());
        let mouse = mouse(window);
        if app.statistics.as_ref().is_some_and(|view| view.settings) {
            settings::draw(&canvas, &app.store, &app.devices, settings::target_at(mouse, app.devices.len()));
        } else {
            canvas.statistics(days, months, app, mouse);
        }
        let _ = BitBlt(screen, 0, 0, area.right, area.bottom, Some(dc), 0, 0, SRCCOPY);

        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(canvas.text.into());
        let _ = DeleteObject(canvas.title.into());
        let _ = DeleteObject(canvas.icons.into());
        let _ = DeleteObject(canvas.gear.into());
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
pub struct Canvas {
    dc: HDC,
    scale: i32,
    pub colors: &'static Colors,
    text: HFONT,
    title: HFONT,
    icons: HFONT,
    gear: HFONT,
}

impl Canvas {
    unsafe fn statistics(&self, days: &Table, months: &Table, app: &App, mouse: (i32, i32)) {
        unsafe {
            for (left, table, chart) in [(MARGIN, days, app.store.charts[0]), (MONTHS_LEFT, months, app.store.charts[1])] {
                self.panel(left, table, chart);
                if chart {
                    self.columns(left, &table.rows, row_at(left, table.rows.len() as i32, true, mouse));
                } else {
                    self.rows(left, &table.rows);
                }
            }
            if let Some(comparison) = app.store.month_comparison() {
                self.comparison(&comparison);
            }
            self.speeds(&app.samples, app.store.unit, second_at(mouse));
            let hint = "Scroll to go back in time. Click a month to see its days. Home returns to today.";
            self.write(MARGIN, HINT_TOP, GEAR_LEFT - MARGIN, hint, self.colors.muted, DT_LEFT);
            self.fill(GEAR_LEFT, GEAR_TOP, GEAR_SIZE, GEAR_SIZE, self.colors.line);
            if !gear_at(mouse) {
                self.fill(GEAR_LEFT + 1, GEAR_TOP + 1, GEAR_SIZE - 2, GEAR_SIZE - 2, self.colors.background);
            }
            SelectObject(self.dc, self.gear.into());
            self.write(GEAR_LEFT, GEAR_TOP + (GEAR_SIZE - ROW_HEIGHT) / 2, GEAR_SIZE, "\u{E713}", self.colors.text, DT_CENTER);
            SelectObject(self.dc, self.text.into());
        }
    }

    /// Everything that the table and the chart have in common
    unsafe fn panel(&self, x: i32, table: &Table, chart: bool) {
        let (colors, rows) = (self.colors, &table.rows);
        let column = |index| value_column(x, index);
        unsafe {
            self.heading(x, MARGIN - 4, PANEL_WIDTH, &table.title);
            self.buttons(button_left(x, 0), BUTTON_TOP, BUTTON_WIDTH, ["Table", "Chart"], usize::from(chart));

            // The column headers double as the legend of the bars.
            let head = MARGIN + 28;
            self.write(column(0), head, VALUE_WIDTH, "Download", colors.muted, DT_RIGHT);
            self.write(column(1), head, VALUE_WIDTH, "Upload", colors.muted, DT_RIGHT);
            self.write(column(2), head, VALUE_WIDTH, "Total", colors.muted, DT_RIGHT);
            self.fill(column(1) - 72, head + 8, 8, 8, colors.down);
            self.fill(column(2) - 57, head + 8, 8, 8, colors.up);
            self.fill(x, ROWS_TOP - 4, PANEL_WIDTH, 1, colors.line);

            let end = ROWS_TOP + rows.len() as i32 * ROW_HEIGHT + SUMMARY_GAP;
            self.fill(x, end - SUMMARY_GAP / 2, PANEL_WIDTH, 1, colors.line);
            for (index, (label, traffic)) in [("Total", history::total(rows)), (table.average_label, table.average)].into_iter().enumerate() {
                let y = end + index as i32 * ROW_HEIGHT;
                self.write(x, y, LABEL_WIDTH + BAR_WIDTH, label, colors.muted, DT_LEFT);
                self.values(x, y, traffic);
            }
        }
    }

    unsafe fn rows(&self, x: i32, rows: &[Row]) {
        let colors = self.colors;
        let largest = largest(rows);
        for (index, row) in rows.iter().enumerate() {
            let y = ROWS_TOP + index as i32 * ROW_HEIGHT;
            unsafe {
                self.write(x, y, LABEL_WIDTH, &row.label, colors.text, DT_LEFT);
                let Some(traffic) = row.traffic else {
                    self.write(value_column(x, 2), y, VALUE_WIDTH, "–", colors.muted, DT_RIGHT);
                    continue;
                };
                let (down, up) = bar(traffic.down, traffic.up, largest);
                let top = y + (ROW_HEIGHT - BAR_HEIGHT) / 2;
                let gap = if down > 0 && up > 0 { 2 } else { 0 };
                self.fill(x + LABEL_WIDTH, top, down, BAR_HEIGHT, colors.down);
                self.fill(x + LABEL_WIDTH + down + gap, top, up, BAR_HEIGHT, colors.up);
                self.values(x, y, Some(traffic));
            }
        }
    }

    /// The same as a chart with the newest period on the right. Above it are the values of the
    /// period under the mouse, otherwise of the newest one.
    unsafe fn columns(&self, x: i32, rows: &[Row], hovered: Option<usize>) {
        let colors = self.colors;
        let count = rows.len() as i32;
        let ((first, width), bottom) = (plot_columns(x, count), plot_bottom(count));
        let height = bottom - PLOT_TOP;
        let (unit, bytes) = if largest(rows) as f64 >= 1024.0 * MB { ("GB", 1024.0 * MB) } else { ("MB", MB) };
        let axis_max = chart::round_up(largest(rows) as f64 / bytes);
        unsafe {
            let shown = &rows[hovered.unwrap_or(0)];
            self.write(x, ROWS_TOP, LABEL_WIDTH + BAR_WIDTH, &shown.label, colors.text, DT_LEFT);
            self.values(x, ROWS_TOP, shown.traffic);

            for (share, value) in [(0, axis_max), (1, axis_max / 2.0), (2, 0.0)] {
                let y = PLOT_TOP + share * height / 2;
                self.fill(x, y, PLOT_WIDTH, 1, colors.line);
                let label = chart::axis_label(value, unit);
                self.write(x + PLOT_WIDTH + 8, y - ROW_HEIGHT / 2, PANEL_WIDTH - PLOT_WIDTH - 8, &label, colors.muted, DT_LEFT);
            }
            for (index, row) in rows.iter().enumerate() {
                let left = first + (count - 1 - index as i32) * width;
                let color = if hovered == Some(index) { colors.text } else { colors.muted };
                self.write(left, bottom, width, &row.short, color, DT_CENTER);
                let Some(traffic) = row.traffic else {
                    self.write(left, bottom - ROW_HEIGHT, width, "–", colors.muted, DT_CENTER);
                    continue;
                };
                if hovered == Some(index) {
                    self.fill(left, PLOT_TOP, width, height, colors.line);
                }
                let pixels = |value: u64| match value {
                    0 => 0,
                    _ => chart::height(value as f64 / bytes, axis_max, height).max(1),
                };
                let (down, up) = (pixels(traffic.down), pixels(traffic.up));
                let gap = if down > 0 && up > 0 { 2 } else { 0 };
                if down > 0 {
                    self.fill(left + 5, bottom - down, width - 10, down, colors.down);
                }
                if up > 0 {
                    self.fill(left + 5, bottom - down - gap - up, width - 10, up, colors.up);
                }
            }
        }
    }

    unsafe fn values(&self, x: i32, y: i32, traffic: Option<Traffic>) {
        let values = traffic.map(|traffic| [traffic.down, traffic.up, traffic.total()]);
        for index in 0..3 {
            let text = values.map_or("–".to_string(), |values| size(values[index]));
            unsafe { self.write(value_column(x, index as i32), y, VALUE_WIDTH, &text, self.colors.text, DT_RIGHT) };
        }
    }

    /// Below the months, level with the last row of the days
    unsafe fn comparison(&self, Comparison { label, current, previous }: &Comparison) {
        let y = ROWS_TOP + LAST_ROW * ROW_HEIGHT + SUMMARY_GAP;
        let changes = [(current.down, previous.down), (current.up, previous.up), (current.total(), previous.total())];
        unsafe {
            self.write(MONTHS_LEFT, y, LABEL_WIDTH + BAR_WIDTH, label, self.colors.muted, DT_LEFT);
            for (index, (current, previous)) in changes.into_iter().enumerate() {
                let x = value_column(MONTHS_LEFT, index as i32);
                self.write(x, y, VALUE_WIDTH, &change(current, previous), self.colors.text, DT_RIGHT);
            }
        }
    }

    /// Stacked columns, the newest on the right. `second`: the sample under the mouse
    unsafe fn speeds(&self, samples: &Samples, unit: SpeedUnit, second: Option<usize>) {
        let colors = self.colors;
        let (right, bottom) = (MARGIN + CHART_WIDTH, CHART_TOP + CHART_HEIGHT);
        let axis_max = samples.axis_max(unit);
        unsafe {
            self.heading(MARGIN, SPEED_TOP, PANEL_WIDTH, "Speed");
            if let Some((second, sample)) = second.and_then(|second| Some((second, samples.get(second)?))) {
                let values = match sample {
                    Some(speed) => format!("{second} s ago: ↓ {}   ↑ {}", unit.format(speed.down), unit.format(speed.up)),
                    None => format!("{second} s ago: no data"),
                };
                self.write(right - 400, SPEED_TOP, 400, &values, colors.text, DT_RIGHT);
            }

            for (share, value) in [(0, axis_max), (1, axis_max / 2.0), (2, 0.0)] {
                let y = CHART_TOP + share * CHART_HEIGHT / 2;
                self.fill(MARGIN, y, CHART_WIDTH, 1, colors.line);
                let label = chart::axis_label(value, unit.name());
                self.write(right + 8, y - ROW_HEIGHT / 2, WIDTH - MARGIN - right - 8, &label, colors.muted, DT_LEFT);
            }
            for (index, sample) in samples.iter().enumerate() {
                let x = right - (index as i32 + 1) * SAMPLE_WIDTH;
                if second == Some(index) {
                    self.fill(x + 1, CHART_TOP, 1, CHART_HEIGHT, colors.muted);
                }
                let Some(speed) = sample else {
                    self.fill(x, CHART_TOP, SAMPLE_WIDTH, CHART_HEIGHT, colors.line);
                    continue;
                };
                let down = chart::height(unit.convert(speed.down), axis_max, CHART_HEIGHT);
                let total = chart::height(unit.convert(speed.down + speed.up), axis_max, CHART_HEIGHT);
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

    /// Two buttons side by side, one of which is active
    pub unsafe fn buttons(&self, x: i32, y: i32, width: i32, names: [&str; 2], active: usize) {
        let colors = self.colors;
        unsafe {
            self.fill(x - 1, y - 1, 2 * width + 2, BUTTON_HEIGHT + 2, colors.line);
            for (index, name) in names.into_iter().enumerate() {
                let left = x + index as i32 * width;
                if index != active {
                    self.fill(left, y, width, BUTTON_HEIGHT, colors.background);
                }
                let color = if index == active { colors.text } else { colors.muted };
                self.write(left, y - 1, width, name, color, DT_CENTER);
            }
        }
    }

    pub unsafe fn heading(&self, x: i32, y: i32, width: i32, text: &str) {
        unsafe {
            SelectObject(self.dc, self.title.into());
            self.write(x, y, width, text, self.colors.text, DT_LEFT);
            SelectObject(self.dc, self.text.into());
        }
    }

    /// `icon`: a character of the icon font of Windows
    pub unsafe fn icon(&self, x: i32, y: i32, width: i32, icon: char, color: u32) {
        unsafe {
            SelectObject(self.dc, self.icons.into());
            self.write(x, y, width, &icon.to_string(), color, DT_CENTER);
            SelectObject(self.dc, self.text.into());
        }
    }

    pub unsafe fn fill(&self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            FillRect(self.dc, &self.area(x, y, width, height), brush);
            let _ = DeleteObject(brush.into());
        }
    }

    pub unsafe fn write(&self, x: i32, y: i32, width: i32, text: &str, color: u32, align: DRAW_TEXT_FORMAT) {
        let mut text: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            SetTextColor(self.dc, colorref(color));
            let format = align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
            DrawTextW(self.dc, &mut text, &mut self.area(x, y, width, ROW_HEIGHT), format);
        }
    }
}

/// Left edge of a column with numbers in the table that starts at `x`
fn value_column(x: i32, index: i32) -> i32 {
    x + LABEL_WIDTH + BAR_WIDTH + index * VALUE_WIDTH
}

/// Total of the period with the most traffic
fn largest(rows: &[Row]) -> u64 {
    rows.iter().filter_map(|row| row.traffic).map(|traffic| traffic.total()).max().unwrap_or(0)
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
    fn content_shrinks_only_if_the_screen_is_too_small() {
        for dpi in [96, 120, 144, 168, 192] {
            let exact = (WIDTH * dpi / 96, HEIGHT * dpi / 96);
            assert_eq!(scale_for(exact.0, exact.1, dpi as u32), dpi);
            assert_eq!(scale_for(5000, 5000, dpi as u32), dpi);
        }
        // Full HD at 175 % without the taskbar and the title bar
        let scale = scale_for(1900, 940, 168);
        assert!(scale < 168 && HEIGHT * scale / 96 <= 940 && HEIGHT * (scale + 1) / 96 > 940);
    }

    #[test]
    fn changes_are_given_in_percent() {
        let texts = [(112, 100), (50, 100), (1000, 1001), (5, 0)].map(|(current, previous)| change(current, previous));
        assert_eq!(texts, ["+12%", "-50%", "0%", "–"]);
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
        let row_at = |x, y| row_at(MONTHS_LEFT, 12, false, (x, y));
        assert_eq!(row_at(MONTHS_LEFT, ROWS_TOP), Some(0));
        assert_eq!(row_at(MONTHS_LEFT + 5, ROWS_TOP + 3 * ROW_HEIGHT - 1), Some(2));
        assert_eq!(row_at(MONTHS_LEFT, ROWS_TOP - 1), None);
        assert_eq!(row_at(MONTHS_LEFT, ROWS_TOP + 12 * ROW_HEIGHT), None);
        assert_eq!(row_at(MARGIN, ROWS_TOP), None);
    }

    #[test]
    fn clicks_hit_the_right_chart_column() {
        for (left, count) in [(MARGIN, DAYS as i32), (MONTHS_LEFT, MONTHS as i32)] {
            let (first, width) = plot_columns(left, count);
            let row_at = |x, y| row_at(left, count, true, (x, y));
            assert_eq!(row_at(first, PLOT_TOP), Some(count as usize - 1)); // the oldest
            assert_eq!(row_at(first + count * width - 1, plot_bottom(count)), Some(0));
            assert_eq!(row_at(first - 1, PLOT_TOP), None);
            assert_eq!(row_at(first + count * width, PLOT_TOP), None);
            assert_eq!(row_at(first, PLOT_TOP - 1), None);
            assert!(first + count * width <= left + PLOT_WIDTH);
        }
    }

    #[test]
    fn buttons_switch_their_own_panel() {
        for (panel, left) in [MARGIN, MONTHS_LEFT].into_iter().enumerate() {
            assert_eq!(button_at((button_left(left, 0), BUTTON_TOP)), Some((panel, false)));
            assert_eq!(button_at((button_left(left, 1), BUTTON_TOP)), Some((panel, true)));
            assert_eq!(button_at((left + PANEL_WIDTH, BUTTON_TOP)), None);
            assert_eq!(button_at((left, BUTTON_TOP)), None);
        }
        assert_eq!(button_at((button_left(MARGIN, 0), BUTTON_TOP - 1)), None);
    }

    #[test]
    fn gear_overlaps_nothing_else() {
        assert!(gear_at((GEAR_LEFT, GEAR_TOP)) && !gear_at((GEAR_LEFT - 1, GEAR_TOP)));
        assert!(GEAR_TOP >= CHART_TOP + CHART_HEIGHT && GEAR_TOP + GEAR_SIZE <= HEIGHT);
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
