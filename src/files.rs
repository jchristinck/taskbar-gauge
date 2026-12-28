//! Reads and replaces the program's files without losing data.

use std::fs::{self, File};
use std::io::{ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

/// A missing file counts as empty. Another program may lock the file for a moment, for
/// example a virus scanner or a backup, so this tries for up to a second.
pub fn read_file(path: &Path) -> Result<String> {
    for _ in 0..10 {
        match fs::read_to_string(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(String::new()),
            Err(error) if error.kind() != ErrorKind::InvalidData => sleep(Duration::from_millis(100)),
            result => return result,
        }
    }
    fs::read_to_string(path)
}

/// Writes a complete temporary file first and then swaps it in, so the file is never left
/// half-written. The version before is kept, see `previous_version`.
pub fn replace_file(path: &Path, text: &str) -> bool {
    let temp = path.with_extension("tmp");
    let write = || {
        let mut file = File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        // Without this, a crash or power failure can leave a file of zeros under the new name.
        file.sync_all()?;
        drop(file);
        match fs::rename(path, previous_version(path)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        fs::rename(&temp, path)
    };
    write().is_ok()
}

/// Where `replace_file` keeps the version before the current one. It is needed if the file
/// is damaged, or missing because the computer failed between the two renames.
pub fn previous_version(path: &Path) -> PathBuf {
    path.with_extension("bak")
}

/// Renames the file. Returns `false` if it is still in the way.
pub fn keep_as_backup(path: &Path) -> bool {
    match fs::rename(path, unused_backup_path(path)) {
        Ok(()) => true,
        Err(error) => error.kind() == ErrorKind::NotFound,
    }
}

/// First free name like `taskbar-gauge-history-backup-1.csv`
fn unused_backup_path(path: &Path) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    (1..)
        .map(|number| path.with_file_name(format!("{name}-backup-{number}.{extension}")))
        .find(|backup| !backup.exists())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;

    #[test]
    fn waits_for_a_locked_file() {
        let path = std::env::temp_dir().join(format!("taskbar-gauge-lock-test-{}.txt", std::process::id()));
        assert_eq!(read_file(&path).unwrap(), ""); // missing
        assert!(keep_as_backup(&path)); // nothing to keep
        fs::write(&path, "content").unwrap();

        let lock = || fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let locked = lock();
        assert!(read_file(&path).is_err());
        assert!(!keep_as_backup(&path));
        drop(locked);

        let locked = lock();
        let release = std::thread::spawn(move || {
            sleep(Duration::from_millis(300));
            drop(locked);
        });
        assert_eq!(read_file(&path).unwrap(), "content");
        release.join().unwrap();
        fs::remove_file(&path).unwrap();
    }
}
