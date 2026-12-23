//! Autostart via the Run key of the current user.
//! Task Manager does not touch that entry, it notes in a second key that it is disabled.

use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, w};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const APPROVED_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
/// Development builds have their own entry, so they do not replace the installed display.
const NAME: PCWSTR = if cfg!(debug_assertions) { w!("TaskbarGaugeDevelopment") } else { w!("TaskbarGauge") };

fn command() -> Option<HSTRING> {
    let exe = std::env::current_exe().ok()?;
    Some(HSTRING::from(format!("\"{}\"", exe.display())))
}

pub fn is_enabled() -> bool {
    let mut buffer = [0u16; 1024];
    let mut bytes = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut bytes))
    };
    let length = (bytes as usize / 2).saturating_sub(1); // without the terminating null
    result.0 == 0 && command().is_some_and(|command| buffer[..length] == command[..]) && !disabled_by_windows()
}

/// Whether the entry was switched off in Task Manager or in the Windows settings
fn disabled_by_windows() -> bool {
    let mut state = [0u8; 64];
    let mut bytes = state.len() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, APPROVED_KEY, NAME, RRF_RT_REG_BINARY, None, Some(state.as_mut_ptr().cast()), Some(&mut bytes),
        )
    };
    result.0 == 0 && state[0] & 1 == 1 // 2 is enabled, 3 is disabled
}

pub fn set(enabled: bool) {
    unsafe {
        if !enabled {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME);
        } else if let Some(command) = command() {
            let bytes = (command.len() as u32 + 1) * 2; // with the terminating null
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(command.as_ptr().cast()), bytes);
            // Without a note the entry counts as enabled.
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, NAME);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes to the registry (entry TaskbarGaugeDevelopment) and removes it again"]
    fn respects_and_resets_the_switch_in_task_manager() {
        set(true);
        assert!(is_enabled());
        let disabled = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let result = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, NAME, REG_BINARY.0, Some(disabled.as_ptr().cast()), 12)
        };
        assert_eq!(result.0, 0);
        assert!(!is_enabled());
        set(true);
        assert!(is_enabled());
        set(false);
        assert!(!is_enabled());
    }
}
