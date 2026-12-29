//! Settings page of the statistics window: options on the left, information on the right.

use windows::Win32::Graphics::Gdi::{DT_CENTER, DT_LEFT, DT_RIGHT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

use crate::devices::Device;
use crate::statistics::{BUTTON_HEIGHT, Canvas, MARGIN, MONTHS_LEFT, PANEL_WIDTH, ROW_HEIGHT, ROWS_TOP, Target};
use crate::store::Store;
use crate::widget::SpeedUnit;
use crate::{autostart, with_app};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

// Sizes in pixels at 100 % scaling
const BACK_WIDTH: i32 = 32;
const BACK_HEIGHT: i32 = 28;
const OPTIONS_TOP: i32 = ROWS_TOP + 8;
const OPTION_HEIGHT: i32 = 56;
const BOX_SIZE: i32 = 18;
const TEXT_LEFT: i32 = 32; // next to the check box
const UNIT_TOP: i32 = OPTIONS_TOP + OPTION_HEIGHT;
const UNIT_LEFT: i32 = MARGIN + TEXT_LEFT + 100;
const UNIT_WIDTH: i32 = 60;
const ALL_BARS_TOP: i32 = UNIT_TOP + OPTION_HEIGHT + 4;
const BARS_TOP: i32 = ALL_BARS_TOP + 30;
const BAR_HEIGHT: i32 = 27;
const BARS_PER_COLUMN: usize = 13; // down to the bottom of the window
const LINK_TOP: i32 = OPTIONS_TOP + 2 * ROW_HEIGHT + 8;
const LINK_WIDTH: i32 = 300;
const FOLDER_TOP: i32 = LINK_TOP + ROW_HEIGHT + 14;
const FOLDER_WIDTH: i32 = 140;
const FOLDER_HEIGHT: i32 = 28;

const UNITS: [SpeedUnit; 2] = [SpeedUnit::Megabytes, SpeedUnit::Megabits];

/// Position and width of an entry in the list of `count` devices, below the text of the switch
/// for all bars. Many devices get two columns.
fn bar_place(index: usize, count: usize) -> (i32, i32, i32) {
    let columns = if count > BARS_PER_COLUMN { 2 } else { 1 };
    let width = (PANEL_WIDTH - TEXT_LEFT) / columns;
    (MARGIN + TEXT_LEFT + (index / BARS_PER_COLUMN) as i32 * width, BARS_TOP + (index % BARS_PER_COLUMN) as i32 * BAR_HEIGHT, width)
}

/// `devices`: number of devices in the list
pub fn target_at((x, y): (i32, i32), devices: usize) -> Option<Target> {
    let inside = |left: i32, top: i32, width: i32, height: i32| (left..left + width).contains(&x) && (top..top + height).contains(&y);
    if inside(MARGIN - 6, MARGIN - 7, BACK_WIDTH, BACK_HEIGHT) {
        return Some(Target::Back);
    }
    if inside(MONTHS_LEFT, LINK_TOP, LINK_WIDTH, ROW_HEIGHT) {
        return Some(Target::Repository);
    }
    if inside(MONTHS_LEFT, FOLDER_TOP, FOLDER_WIDTH, FOLDER_HEIGHT) {
        return Some(Target::DataFolder);
    }
    if let Some((_, unit)) = (0..).zip(UNITS).find(|(index, _)| inside(UNIT_LEFT + index * UNIT_WIDTH, UNIT_TOP, UNIT_WIDTH, BUTTON_HEIGHT)) {
        return Some(Target::Unit(unit));
    }
    if inside(MARGIN, OPTIONS_TOP, PANEL_WIDTH, OPTION_HEIGHT) {
        return Some(Target::Autostart);
    }
    if inside(MARGIN, ALL_BARS_TOP, PANEL_WIDTH, BAR_HEIGHT) {
        return Some(Target::AllBars);
    }
    (0..devices.min(2 * BARS_PER_COLUMN))
        .find(|&index| {
            let (left, top, width) = bar_place(index, devices);
            inside(left, top, width, BAR_HEIGHT)
        })
        .map(Target::Bar)
}

/// Carries out a click. The display follows with the next update, after a second at most.
pub fn apply(target: Target) {
    match target {
        Target::Bar(index) => {
            with_app(|app| {
                if let Some(device) = app.devices.get(index) {
                    app.store.toggle(&device.key);
                    app.store.save();
                }
            });
        }
        Target::AllBars => change(|store| store.show_bars = !store.show_bars),
        Target::Unit(unit) => change(|store| store.unit = unit),
        Target::Autostart => autostart::set(!autostart::is_enabled()),
        // The browser opens the page, this program has no connection of its own.
        Target::Repository => open(&HSTRING::from(REPOSITORY)),
        Target::DataFolder => {
            if let Some(folder) = std::env::current_exe().ok().as_deref().and_then(|exe| exe.parent()) {
                open(&HSTRING::from(folder.as_os_str()));
            }
        }
        _ => {}
    }
}

fn change(f: impl FnOnce(&mut Store)) {
    with_app(|app| {
        f(&mut app.store);
        app.store.save();
    });
}

fn open(target: &HSTRING) {
    unsafe { ShellExecuteW(None, w!("open"), target, None, None, SW_SHOWNORMAL) };
}

/// `hovered`: what is under the mouse
pub unsafe fn draw(canvas: &Canvas, store: &Store, devices: &[Device], hovered: Option<Target>) {
    let colors = canvas.colors;
    let color = |target| if hovered == Some(target) { colors.text } else { colors.muted };
    unsafe {
        canvas.icon(MARGIN - 6, MARGIN - 4, BACK_WIDTH, '\u{E72B}', color(Target::Back));
        canvas.heading(MARGIN + TEXT_LEFT, MARGIN - 4, PANEL_WIDTH, "Settings");
        canvas.heading(MONTHS_LEFT, MARGIN - 4, PANEL_WIDTH, "About");
        for left in [MARGIN, MONTHS_LEFT] {
            canvas.fill(left, ROWS_TOP - 24, PANEL_WIDTH, 1, colors.line);
        }

        let check_box = |left: i32, top: i32, width: i32, on: bool, name: &str, text: u32, target| {
            canvas.fill(left, top + 2, BOX_SIZE, BOX_SIZE, if on { colors.down } else { color(target) });
            if on {
                canvas.icon(left, top, BOX_SIZE, '\u{E73E}', 0xFFFFFF);
            } else {
                canvas.fill(left + 1, top + 3, BOX_SIZE - 2, BOX_SIZE - 2, colors.background);
            }
            canvas.write(left + TEXT_LEFT, top, width - TEXT_LEFT, name, text, DT_LEFT);
        };
        check_box(MARGIN, OPTIONS_TOP, PANEL_WIDTH, autostart::is_enabled(), "Start with Windows", colors.text, Target::Autostart);
        let note = "Shows the display after signing in";
        canvas.write(MARGIN + TEXT_LEFT, OPTIONS_TOP + ROW_HEIGHT - 2, PANEL_WIDTH - TEXT_LEFT, note, colors.muted, DT_LEFT);

        check_box(MARGIN, ALL_BARS_TOP, PANEL_WIDTH, store.show_bars, "Show bars in the taskbar", colors.text, Target::AllBars);
        // The selection can also be changed while the bars are hidden.
        let text = if store.show_bars { colors.text } else { colors.muted };
        for (index, device) in devices.iter().take(2 * BARS_PER_COLUMN).enumerate() {
            let (left, top, width) = bar_place(index, devices.len());
            check_box(left, top, width - 60, store.shows(&device.key), &device.name, text, Target::Bar(index));
            canvas.write(left + width - 60, top, 50, &format!("{:.0}%", device.load * 100.0), colors.muted, DT_RIGHT);
        }

        canvas.write(MARGIN + TEXT_LEFT, UNIT_TOP - 1, PANEL_WIDTH - TEXT_LEFT, "Show speed in", colors.text, DT_LEFT);
        canvas.buttons(UNIT_LEFT, UNIT_TOP, UNIT_WIDTH, UNITS.map(SpeedUnit::name), usize::from(store.unit == SpeedUnit::Megabits));
        let note = "In the taskbar, the tooltip and the speed chart";
        canvas.write(MARGIN + TEXT_LEFT, UNIT_TOP + ROW_HEIGHT, PANEL_WIDTH - TEXT_LEFT, note, colors.muted, DT_LEFT);

        let version = concat!("TaskbarGauge ", env!("CARGO_PKG_VERSION"));
        canvas.write(MONTHS_LEFT, OPTIONS_TOP, PANEL_WIDTH, version, colors.text, DT_LEFT);
        let note = "MIT License. The program itself opens no network connection.";
        canvas.write(MONTHS_LEFT, OPTIONS_TOP + ROW_HEIGHT - 2, PANEL_WIDTH, note, colors.muted, DT_LEFT);
        let link = if hovered == Some(Target::Repository) { colors.text } else { colors.down };
        canvas.write(MONTHS_LEFT, LINK_TOP, LINK_WIDTH, REPOSITORY.trim_start_matches("https://"), link, DT_LEFT);
        canvas.fill(MONTHS_LEFT, FOLDER_TOP, FOLDER_WIDTH, FOLDER_HEIGHT, colors.line);
        if hovered != Some(Target::DataFolder) {
            canvas.fill(MONTHS_LEFT + 1, FOLDER_TOP + 1, FOLDER_WIDTH - 2, FOLDER_HEIGHT - 2, colors.background);
        }
        canvas.write(MONTHS_LEFT, FOLDER_TOP + 3, FOLDER_WIDTH, "Open data folder", colors.text, DT_CENTER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statistics::HEIGHT;

    #[test]
    fn clicks_hit_the_right_option() {
        let target_at = |point| target_at(point, 3);
        assert_eq!(target_at((MARGIN, MARGIN)), Some(Target::Back));
        assert_eq!(target_at((MARGIN, OPTIONS_TOP)), Some(Target::Autostart));
        assert_eq!(target_at((MARGIN + PANEL_WIDTH - 1, OPTIONS_TOP + OPTION_HEIGHT - 1)), Some(Target::Autostart));
        assert_eq!(target_at((MARGIN, ALL_BARS_TOP)), Some(Target::AllBars));
        assert_eq!(target_at((MARGIN + TEXT_LEFT, BARS_TOP)), Some(Target::Bar(0)));
        assert_eq!(target_at((MARGIN + PANEL_WIDTH - 1, BARS_TOP + 3 * BAR_HEIGHT - 1)), Some(Target::Bar(2)));
        assert_eq!(target_at((MARGIN + TEXT_LEFT, BARS_TOP + 3 * BAR_HEIGHT)), None);
        assert_eq!(target_at((MARGIN, UNIT_TOP)), None);
        assert_eq!(target_at((UNIT_LEFT, UNIT_TOP)), Some(Target::Unit(SpeedUnit::Megabytes)));
        assert_eq!(target_at((UNIT_LEFT + UNIT_WIDTH, UNIT_TOP)), Some(Target::Unit(SpeedUnit::Megabits)));
        assert_eq!(target_at((UNIT_LEFT + 2 * UNIT_WIDTH, UNIT_TOP)), None);
        assert_eq!(target_at((MONTHS_LEFT, LINK_TOP)), Some(Target::Repository));
        assert_eq!(target_at((MONTHS_LEFT, FOLDER_TOP)), Some(Target::DataFolder));
        assert_eq!(target_at((MONTHS_LEFT, OPTIONS_TOP)), None);
    }

    #[test]
    fn many_devices_get_two_columns() {
        const SECOND_COLUMN: i32 = MARGIN + TEXT_LEFT + (PANEL_WIDTH - TEXT_LEFT) / 2;
        assert_eq!(target_at((SECOND_COLUMN, BARS_TOP), 14), Some(Target::Bar(13)));
        assert_eq!(target_at((SECOND_COLUMN, BARS_TOP), 13), Some(Target::Bar(0)));
        assert_eq!(target_at((SECOND_COLUMN, BARS_TOP + BAR_HEIGHT), 14), None);
        assert!(BARS_TOP + BARS_PER_COLUMN as i32 * BAR_HEIGHT <= HEIGHT);
    }

    #[test]
    fn repository_is_a_web_address() {
        assert!(REPOSITORY.starts_with("https://github.com/"));
    }
}
