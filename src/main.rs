//! TaskbarGauge: shows upload, download, today's total traffic, CPU and RAM load in the taskbar.
//!
//! The program opens no network connection, it only reads the byte counters and
//! load figures of Windows.
//! It writes taskbar-gauge.txt and taskbar-gauge-history.csv next to the EXE and, only with
//! autostart enabled, an entry under HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
#![windows_subsystem = "windows"]

mod autostart;
mod chart;
mod devices;
mod files;
mod history;
mod load;
mod meter;
mod settings;
mod statistics;
mod store;
mod tooltip;
mod widget;

use std::cell::RefCell;
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use chart::{Samples, Speed};
use devices::{Device, Monitor};
use meter::Meter;
use statistics::View;
use store::Store;
use widget::Widget;

const MENU_STATISTICS: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_QUIT: usize = 3;
const MENU_BARS: usize = 4;

/// Development builds run alongside the installed display.
const INSTANCE_NAME: PCWSTR = if cfg!(debug_assertions) { w!("TaskbarGaugeDevelopment") } else { w!("TaskbarGauge") };

/// Left mouse button held down on the display
struct Press {
    start: POINT,
    /// Offset of the display at the start
    offset: i32,
    /// The mouse has moved far enough to be a drag instead of a click.
    dragging: bool,
}

struct App {
    /// Invisible window for the timer and the menu. It survives a restart of Explorer.
    controller: HWND,
    meter: Meter,
    monitor: Monitor,
    /// The selected devices, while the settings are open all of them
    devices: Vec<Device>,
    samples: Samples,
    store: Store,
    last_tick: Instant,
    ticks: u32,
    widget: Option<Widget>,
    press: Option<Press>,
    /// The statistics window while it is open
    statistics: Option<View>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` with the program state. If the state is already in use (Windows also calls
/// window procedures recursively), the call is skipped.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    fn tick(&mut self) {
        let seconds = self.last_tick.elapsed().as_secs_f64().max(0.001);
        self.last_tick = Instant::now();
        let (up, down) = self.meter.read();
        self.store.add(up, down);
        let speed = Speed { up: up as f64 / seconds, down: down as f64 / seconds };
        self.store.add_speed(speed, seconds);
        self.samples.push(speed, seconds);
        let all = self.statistics.as_ref().is_some_and(|view| view.settings);
        self.devices = self.monitor.read(self.store.visible_bars(), all);
        self.ticks += 1;
        if self.ticks.is_multiple_of(60) {
            self.store.save();
        }
        if let Some(view) = &self.statistics {
            let _ = unsafe { InvalidateRect(Some(view.window), None, false) };
        }
        self.show(speed);
    }

    fn show(&mut self, speed: Speed) {
        let Some(taskbar) = widget::find_taskbar() else {
            self.widget = None; // Explorer is restarting
            return;
        };
        if self.widget.as_ref().is_some_and(|w| !w.is_alive_in(taskbar)) {
            self.widget = None;
        }
        if self.widget.is_none() {
            self.widget = Widget::new(taskbar).ok();
        }
        if let Some(widget) = &mut self.widget {
            let shown = self.devices.iter().filter(|device| self.store.visible_bars().contains(&device.key));
            let loads: Vec<_> = shown.map(|device| (device.label.as_str(), device.load)).collect();
            widget.render(speed, &loads, &self.store);
            let month = self.store.last_months(0, 1)[0].traffic.unwrap_or_default();
            let (peak, unit) = (self.store.peak, self.store.unit);
            let mut text = format!(
                "{}\nPeak today: ↑ {}   ↓ {}\nThis month: {}",
                today_text(&self.store), unit.format(peak.up), unit.format(peak.down), widget::size(month.total()),
            );
            if let Some(warning) = save_warning(&self.store) {
                text += &format!("\n{warning}");
            }
            widget.set_tooltip(text);
        }
    }

    /// Lists all devices right away when the settings open.
    fn list_devices(&mut self) {
        self.devices.retain(|device| [devices::CPU, devices::MEMORY].contains(&device.key.as_str()));
        self.devices.extend(self.monitor.gpus_and_disks(self.store.visible_bars(), true));
    }
}

fn main() -> Result<()> {
    unsafe {
        // Allow a single instance. Windows releases the mutex when the program ends.
        let _mutex = CreateMutexW(None, true, INSTANCE_NAME)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }

        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(controller_proc),
            hInstance: instance,
            lpszClassName: w!("TaskbarGaugeController"),
            ..Default::default()
        };
        RegisterClassW(&class);
        widget::register_class(instance, widget_proc)?;
        statistics::register_class(instance)?;

        let controller = CreateWindowExW(
            WS_EX_TOOLWINDOW, class.lpszClassName, w!("TaskbarGauge"), WS_POPUP,
            0, 0, 0, 0, None, None, Some(instance), None,
        )?;

        let mut monitor = Monitor::default();
        monitor.read(&[], false); // the CPU load is an average since the previous call
        let mut meter = Meter::default();
        meter.read(); // remember the initial counters
        let store = Store::load();
        let devices = monitor.read(&[], false);
        let app = App {
            controller,
            meter,
            monitor,
            devices,
            samples: Samples::default(),
            store,
            last_tick: Instant::now(),
            ticks: 0,
            widget: None,
            press: None,
            statistics: None,
        };
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        SetTimer(Some(controller), 1, 1000, None);
        with_app(|app| {
            // Opening the counters for GPUs takes most of a second. Show the rest before that.
            app.show(Speed { up: 0.0, down: 0.0 });
            app.monitor.gpus_and_disks(app.store.visible_bars(), false);
        });

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }

        // Take the state out of the cell first: destroying the window calls widget_proc.
        let app = APP.with(|cell| cell.borrow_mut().take());
        if let Some(mut app) = app {
            app.store.save();
        }
    }
    Ok(())
}

extern "system" fn controller_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_TIMER => {
            with_app(App::tick);
        }
        // Sign-out or shutdown
        WM_ENDSESSION if wparam.0 != 0 => {
            with_app(|app| app.store.save());
        }
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// Left mouse button: click for the statistics, drag sideways. Right mouse button: menu.
extern "system" fn widget_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_LBUTTONDOWN => {
            with_app(|app| app.press = Some(Press { start: cursor(), offset: app.store.offset, dragging: false }));
            unsafe { SetCapture(window) };
        }
        WM_MOUSEMOVE => {
            with_app(|app| {
                if let (Some(press), Some(widget)) = (&mut app.press, &app.widget) {
                    let now = cursor();
                    press.dragging |= is_drag(press.start, now);
                    if press.dragging {
                        app.store.offset = (press.offset + press.start.x - now.x).max(0);
                        widget.place(&app.store);
                    }
                }
            });
        }
        WM_LBUTTONUP => {
            let press = with_app(|app| {
                let press = app.press.take();
                if press.as_ref().is_some_and(|press| press.dragging) {
                    app.store.save();
                }
                press
            });
            let _ = unsafe { ReleaseCapture() };
            // The state is no longer borrowed here, the new window needs it.
            if press.flatten().is_some_and(|press| !press.dragging) {
                let _ = statistics::open(false);
            }
        }
        WM_CAPTURECHANGED => {
            with_app(|app| app.press = None);
        }
        WM_RBUTTONUP => show_menu(),
        WM_NOTIFY if tooltip::place_above(window, lparam) => return LRESULT(1),
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// Small movements still count as a click, with the tolerance set in Windows.
fn is_drag(start: POINT, now: POINT) -> bool {
    let (x, y) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
    (now.x - start.x).abs() > x || (now.y - start.y).abs() > y
}

/// Shown until saving works again
fn save_warning(store: &Store) -> Option<String> {
    store.unsaved.as_ref().map(|file| format!("Not saved: cannot write {file}"))
}

fn today_text(store: &Store) -> String {
    format!("Today: ↑ {}   ↓ {}", widget::size(store.today.up), widget::size(store.today.down))
}

fn show_menu() {
    let state = with_app(|app| {
        // Without a selected device there is nothing to show.
        let bars = if app.store.bars.is_empty() {
            MF_GRAYED
        } else if app.store.show_bars {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        (app.controller, today_text(&app.store), save_warning(&app.store), bars)
    });
    let Some((controller, today, warning, bars)) = state else { return };
    // The state is no longer borrowed here, so the display keeps updating while the menu is open.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(today));
        if let Some(warning) = warning {
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(warning));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING | bars, MENU_BARS, w!("Show bars"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_STATISTICS, w!("Statistics"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS, w!("Settings"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit"));

        // Without a foreground window the menu would not close when clicking elsewhere.
        let _ = SetForegroundWindow(controller);
        let at = cursor();
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        let choice = TrackPopupMenu(menu, flags, at.x, at.y, None, controller, None);
        let _ = DestroyMenu(menu);
        match choice.0 as usize {
            choice @ (MENU_STATISTICS | MENU_SETTINGS) => {
                let _ = statistics::open(choice == MENU_SETTINGS);
            }
            MENU_BARS => settings::apply(statistics::Target::AllBars),
            MENU_QUIT => PostQuitMessage(0),
            _ => {}
        }
    }
}

fn cursor() -> POINT {
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    point
}
