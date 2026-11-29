//! Small system queries, preferences and the private state directory.
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub fn is_root() -> bool {
    unsafe { libc::getuid() == 0 || libc::geteuid() == 0 }
}

/// Procfs and sysfs attributes may report zero size. Read the first line directly.
pub fn read_line(path: &str) -> Option<String> {
    let mut buffer = [0u8; 320];
    let n = File::open(path).ok()?.read(&mut buffer).ok()?;
    let text = String::from_utf8_lossy(&buffer[..n]);
    let line = text.split(['\r', '\n']).next().unwrap_or("");
    (!line.is_empty()).then(|| line.to_string())
}

pub fn distro() -> Option<String> {
    let text = fs::read_to_string("/etc/os-release")
        .or_else(|_| fs::read_to_string("/usr/lib/os-release"))
        .ok()?;
    let value = text.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="))?;
    let value = value.trim_matches(['"', '\'']);
    (!value.is_empty()).then(|| value.to_string())
}

pub fn desktop() -> Option<String> {
    ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()))
}

/// Case-insensitive ASCII substring match; an empty query matches everything.
pub fn matches(text: &str, query: &str) -> bool {
    text.to_ascii_lowercase().contains(&query.to_ascii_lowercase())
}

pub fn nice(pid: u32) -> Option<i32> {
    if pid == 0 || pid > i32::MAX as u32 {
        return None;
    }
    unsafe {
        *libc::__errno_location() = 0;
        let priority = libc::getpriority(libc::PRIO_PROCESS, pid);
        (*libc::__errno_location() == 0).then_some(priority)
    }
}

/// Key 0 is vm.swappiness (0–200), key 1 vm.vfs_cache_pressure (0–100), key 2 restores.
pub fn valid_sysctl(key: usize, value: &str) -> bool {
    if key == 2 {
        return true;
    }
    let bytes = value.as_bytes();
    if key > 1 || bytes.is_empty() || bytes.len() > 3 || (bytes.len() > 1 && bytes[0] == b'0') {
        return false;
    }
    if !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    value.parse::<u32>().is_ok_and(|n| n <= if key == 1 { 100 } else { 200 })
}

pub fn nixos() -> bool {
    Path::new("/etc/NIXOS").exists() || Path::new("/run/current-system/nixos-version").exists()
}

pub fn system_light() -> bool {
    if let Ok(theme) = std::env::var("GTK_THEME")
        && !theme.is_empty()
    {
        return !theme.contains("dark") && !theme.contains("Dark");
    }
    if let Ok(scheme) = std::env::var("COLORFGBG")
        && let Some((_, bg)) = scheme.rsplit_once(';')
    {
        let bg: i32 = bg.parse().unwrap_or(0);
        return bg >= 7 && bg != 8;
    }
    false
}

fn private_dir(path: &Path) -> bool {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => true,
        Err(_) => false,
    }
}

/// `goosetune` below `base`, refusing a symlink in its place.
fn goosetune_dir(base: PathBuf, create: bool) -> Option<PathBuf> {
    if create && !private_dir(&base) {
        return None;
    }
    let dir = base.join("goosetune");
    if create && !private_dir(&dir) {
        return None;
    }
    fs::symlink_metadata(&dir).ok().filter(|m| m.is_dir()).map(|_| dir)
}

fn absolute_env(key: &str) -> Option<PathBuf> {
    std::env::var(key).ok().filter(|v| v.starts_with('/')).map(PathBuf::from)
}

fn config_base() -> Option<PathBuf> {
    absolute_env("XDG_CONFIG_HOME").or_else(|| absolute_env("HOME").map(|h| h.join(".config")))
}

pub fn state_dir() -> Option<PathBuf> {
    let base = match absolute_env("XDG_STATE_HOME") {
        Some(base) => base,
        None => {
            let local = absolute_env("HOME")?.join(".local");
            // The standard default's parent may be missing in a fresh home directory.
            if !private_dir(&local) {
                return None;
            }
            local.join("state")
        }
    };
    goosetune_dir(base, true)
}

/// Write via a private temporary file and rename, so readers never see a partial file.
pub fn atomic_write(dir: &Path, name: &str, data: &[u8]) -> bool {
    let tmp = dir.join(format!(".{name}.{}", std::process::id()));
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .and_then(|mut f| {
            f.write_all(data)?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, dir.join(name)))
        .and_then(|()| File::open(dir)?.sync_all());
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written.is_ok()
}

pub fn read_private(dir: &Path, name: &str, limit: usize) -> Option<String> {
    let mut buffer = vec![0u8; limit];
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(dir.join(name))
        .ok()?;
    let n = file.read(&mut buffer).ok()?;
    Some(String::from_utf8_lossy(&buffer[..n]).into_owned())
}

/// Preference bits, `Some(0)` when none are saved yet, `None` when unreadable or malformed.
pub fn load_preferences() -> Option<u8> {
    let Some(dir) = config_base().map(|b| b.join("goosetune")) else {
        return None;
    };
    if !dir.exists() {
        return Some(0);
    }
    if !dir.join("preferences").exists() {
        return Some(0);
    }
    parse_preferences(&read_private(&dir, "preferences", 15)?)
}

pub fn parse_preferences(text: &str) -> Option<u8> {
    if let Some(number) = text.strip_prefix("v2 ").and_then(|t| t.strip_suffix('\n')) {
        return number.parse::<u8>().ok().filter(|_| number.bytes().all(|b| b.is_ascii_digit()));
    }
    // Version 1 stored a single digit for the first three settings.
    match text.as_bytes() {
        [d @ b'0'..=b'7', b'\n'] => Some(d - b'0'),
        _ => None,
    }
}

pub fn save_preferences(bits: u8) -> bool {
    config_base()
        .and_then(|base| goosetune_dir(base, true))
        .is_some_and(|dir| atomic_write(&dir, "preferences", format!("v2 {bits}\n").as_bytes()))
}

/// Append one line to the private event log, rotating it above 64 KiB.
pub fn log_event(event: i32, status: i32) -> bool {
    let Some(dir) = state_dir() else { return false };
    let log = dir.join("events.log");
    if fs::symlink_metadata(&log).is_ok_and(|m| m.is_file() && m.len() > 65536) {
        let _ = fs::rename(&log, dir.join("events.previous.log"));
    }
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&log)
        .and_then(|mut f| {
            if !f.metadata()?.is_file() {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            writeln!(f, "{time} event={event} status={status}")
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sysctl_ranges() {
        assert!(valid_sysctl(0, "200") && !valid_sysctl(0, "201"));
        assert!(valid_sysctl(1, "100") && !valid_sysctl(1, "101"));
        assert!(valid_sysctl(0, "0") && !valid_sysctl(0, "05") && !valid_sysctl(0, ""));
        assert!(!valid_sysctl(0, "1a") && !valid_sysctl(0, "1000") && valid_sysctl(2, ""));
    }

    #[test]
    fn preference_formats() {
        assert_eq!(parse_preferences("v2 255\n"), Some(255));
        assert_eq!(parse_preferences("v2 256\n"), None);
        assert_eq!(parse_preferences("v2 +1\n"), None);
        assert_eq!(parse_preferences("5\n"), Some(5));
        assert_eq!(parse_preferences("8\n"), None);
    }

    #[test]
    fn query_matching() {
        assert!(matches("Refresh interval", "INTER") && matches("x", "") && !matches("Theme", "dark"));
    }
}
