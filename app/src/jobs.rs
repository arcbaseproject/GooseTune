//! Background work: authorized helper runs, command-line tools, benchmarks and hardware scans.
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::system;

/// The polkit helper. Status: 0 idle, 1 running, 2 done, -1 failed, -2 authorization declined.
#[derive(Default)]
pub struct Privileged {
    child: Option<Child>,
    pub detail: String,
}

impl Privileged {
    fn authorize(&mut self, args: &[&str]) -> i32 {
        if self.child.is_some() {
            return -1;
        }
        self.detail.clear();
        match Command::new("/usr/bin/pkexec")
            .arg("/usr/libexec/goosetune-helper")
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => {
                self.child = Some(child);
                1
            }
            Err(e) => {
                self.detail = format!("Cannot start pkexec: {e}");
                -1
            }
        }
    }

    /// 0 powersave, 1 performance, 2 restore the last change.
    pub fn apply_governor(&mut self, which: usize) -> i32 {
        match ["powersave", "performance", "restore"].get(which) {
            Some(mode) => self.authorize(&[mode]),
            None => -1,
        }
    }

    pub fn sysctl(&mut self, key: usize, value: &str, persistent: bool) -> i32 {
        if key == 2 {
            return self.authorize(&["restore-sysctl"]);
        }
        if key > 1 || value.is_empty() || value.len() > 3 || !value.bytes().all(|b| b.is_ascii_digit()) {
            return -1;
        }
        let name = if key == 1 { "vm.vfs_cache_pressure" } else { "vm.swappiness" };
        let scope = if persistent { "persistent" } else { "temporary" };
        self.authorize(&["sysctl", name, value, scope])
    }

    pub fn progress(&mut self) -> i32 {
        let Some(child) = self.child.as_mut() else { return 0 };
        let status = match child.try_wait() {
            Ok(None) => return 1,
            Ok(Some(status)) => Some(status),
            Err(_) => None,
        };
        let mut child = self.child.take().unwrap();
        let mut errors = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let _ = stderr.read_to_string(&mut errors);
        }
        self.detail = errors.lines().next().unwrap_or("").to_string();
        match status.and_then(|s| s.code()) {
            Some(0) => 2,
            Some(126 | 127) => -2,
            _ => -1,
        }
    }
}

/// (tool, verb, argument count) for each command offered on the tools pages.
pub const OPERATIONS: [(&str, &str, usize); 22] = [
    ("profile", "list", 0), ("profile", "preview", 1), ("profile", "create", 2),
    ("profile", "edit", 2), ("profile", "duplicate", 2), ("profile", "import", 1),
    ("profile", "export", 2), ("profile", "apply", 1), ("device", "history", 0),
    ("device", "backup", 1), ("diagnostics", "startup", 0), ("diagnostics", "trim", 0),
    ("diagnostics", "connections", 0), ("diagnostics", "filesystems", 0),
    ("diagnostics", "health", 1), ("diagnostics", "graphics", 0),
    ("diagnostics", "latency", 1), ("diagnostics", "gamemode", 0), ("diagnostics", "providers", 0),
    ("device", "inspect", 2), ("device", "apply", 3), ("device", "restore", 0),
];
const REPORT_LIMIT: usize = 8191;

/// One `goosetune-<tool>` run. Status: 0 idle, 1 running, 2 success, -1 cannot start, -2 failed.
#[derive(Default)]
pub struct Commands {
    job: Option<(Child, mpsc::Receiver<()>)>,
    output: Arc<Mutex<(Vec<u8>, bool)>>,
}

impl Commands {
    pub fn start(&mut self, which: usize, args: [&str; 3]) -> i32 {
        if self.job.is_some() {
            return -1;
        }
        *self.output.lock().unwrap() = (Vec::new(), false);
        let Some(&(tool, verb, count)) = OPERATIONS.get(which) else { return -1 };
        let Ok(exe) = std::env::current_exe() else { return -1 };
        let exe = exe.with_file_name(format!("goosetune-{tool}"));
        let mut command = Command::new(exe);
        command.arg(verb);
        if count > 0 {
            command.arg("--");
        }
        for value in &args[..count] {
            if value.is_empty() || value.len() >= 1024 || value.contains('\0') {
                return -1;
            }
            command.arg(value);
        }
        let Ok((mut reader, writer)) = std::io::pipe() else { return -1 };
        let Ok(stdout) = writer.try_clone() else { return -1 };
        command.stdin(Stdio::piped()).stdout(stdout).stderr(writer);
        let Ok(mut child) = command.spawn() else { return -1 };
        drop(command); // Close the parent's write ends so the reader sees EOF.
        let mut stdin = child.stdin.take();
        // Only the GUI's confirmed Apply and Restore actions supply an affirmative answer.
        if matches!(which, 7 | 20 | 21) && stdin.as_mut().is_none_or(|s| s.write_all(b"y\n").is_err()) {
            let _ = child.kill();
            let _ = child.wait();
            return -1;
        }
        drop(stdin);
        let (done, finished) = mpsc::channel();
        let output = self.output.clone();
        thread::spawn(move || {
            let mut chunk = [0u8; 1024];
            while let Ok(n @ 1..) = reader.read(&mut chunk) {
                let (report, truncated) = &mut *output.lock().unwrap();
                let room = REPORT_LIMIT - report.len();
                report.extend_from_slice(&chunk[..n.min(room)]);
                *truncated |= n > room;
            }
            let _ = done.send(());
        });
        self.job = Some((child, finished));
        1
    }

    pub fn poll(&mut self) -> i32 {
        let Some((child, _)) = self.job.as_mut() else { return 0 };
        let status = match child.try_wait() {
            Ok(None) => return 1,
            Ok(Some(status)) => status.success(),
            Err(_) => false,
        };
        let (_, finished) = self.job.take().unwrap();
        // A lingering grandchild may hold the pipe open; don't wait for it indefinitely.
        let _ = finished.recv_timeout(Duration::from_millis(500));
        if status { 2 } else { -2 }
    }

    pub fn report(&self) -> Vec<String> {
        let (report, truncated) = &*self.output.lock().unwrap();
        let text = String::from_utf8_lossy(report);
        let mut lines: Vec<String> = text
            .split('\n')
            .map(|l| if l.is_empty() { " ".to_string() } else { l.to_string() })
            .collect();
        if text.is_empty() || text.ends_with('\n') {
            lines.pop();
        }
        if *truncated {
            lines.push("Further output omitted".into());
        }
        lines
    }
}

pub const WORKLOADS: [&str; 4] =
    ["Integer arithmetic", "Cached memory copy", "Temporary storage write", "Timer responsiveness"];

#[derive(Default)]
pub struct Bench {
    worker: Option<(usize, JoinHandle<String>)>,
    cancel: Arc<AtomicBool>,
    previous: [Option<String>; 4],
}

impl Bench {
    pub fn start(&mut self, kind: usize) -> bool {
        if self.worker.is_some() || kind > 3 {
            return false;
        }
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        self.worker = Some((kind, thread::spawn(move || measure(kind, &cancel))));
        true
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn running(&self) -> bool {
        self.worker.is_some()
    }

    /// The finished run's text with the previous result, or `None` while it is running.
    pub fn result(&mut self) -> Option<String> {
        if !self.worker.as_ref()?.1.is_finished() {
            return None;
        }
        let (kind, handle) = self.worker.take().unwrap();
        let result = handle.join().unwrap_or_else(|_| "Measurement failed".into());
        let measured = !self.cancel.load(Ordering::Relaxed) && result != "Measurement failed";
        let dir = system::state_dir();
        let name = format!("benchmark-{kind}");
        if let Some(saved) = dir.as_ref().and_then(|d| system::read_private(d, &name, 159)) {
            self.previous[kind] = Some(saved);
        }
        let saved = !measured || dir.is_some_and(|d| system::atomic_write(&d, &name, result.as_bytes()));
        let text = format!(
            "{result}{}   |   Previous: {}",
            if saved { "" } else { " (could not save)" },
            self.previous[kind].as_deref().unwrap_or("No result")
        );
        if measured {
            self.previous[kind] = Some(result);
        }
        Some(text)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.cancel();
        if let Some((_, handle)) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn temporary_file() -> std::io::Result<fs::File> {
    let path = std::env::temp_dir().join(format!("goosetune-bench-{}", std::process::id()));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)?;
    fs::remove_file(&path)?;
    Ok(file)
}

fn measure(kind: usize, cancel: &AtomicBool) -> String {
    const CHUNK: usize = 1024 * 1024;
    let mut a = vec![0u8; CHUNK];
    let mut b = vec![0u8; CHUNK];
    let mut file = if kind == 2 { temporary_file().ok() } else { None };
    let mut ok = kind != 2 || file.is_some();
    let start = Instant::now();
    let (mut hash, mut worst, mut steps) = (1u64, 0f64, 0u32);
    let limit = if kind == 2 { 16 } else { 128 };
    while ok && steps < limit && !cancel.load(Ordering::Relaxed) && start.elapsed().as_secs_f64() < 3.0 {
        match kind {
            0 => {
                for _ in 0..100_000 {
                    hash = hash.wrapping_mul(6364136223846793005).wrapping_add(1);
                }
            }
            1 => {
                a[steps as usize] = steps as u8 + 1;
                b.copy_from_slice(&a);
                std::hint::black_box(&b);
            }
            2 => ok = file.as_mut().unwrap().write_all(&a).is_ok(),
            _ => {
                let t = Instant::now();
                thread::sleep(Duration::from_millis(2));
                worst = worst.max(t.elapsed().as_secs_f64() - 0.002);
            }
        }
        steps += 1;
    }
    if let Some(f) = file {
        ok = ok && f.sync_all().is_ok();
    }
    let seconds = start.elapsed().as_secs_f64();
    std::hint::black_box(hash);
    if cancel.load(Ordering::Relaxed) {
        "Cancelled".into()
    } else if !ok || seconds <= 0.0 {
        "Measurement failed".into()
    } else if kind == 0 {
        format!("{:.1} million integer iterations/s", steps as f64 * 0.1 / seconds)
    } else if kind == 3 {
        format!("{:.2} ms maximum wake-up delay", worst * 1000.0)
    } else {
        format!("{:.1} MiB/s", steps as f64 / seconds)
    }
}

/// Glob patterns for each inventory page. 1 (kernel parameters) and 5 (services) are generated.
const SOURCES: [&[&str]; 5] = [
    &["/sys/class/drm/card[0-9]*/device/vendor", "/sys/class/drm/card[0-9]*/device/device",
      "/sys/class/drm/card[0-9]*/device/gpu_busy_percent", "/sys/class/drm/card[0-9]*/device/mem_info_vram_used",
      "/sys/class/drm/card[0-9]*/device/power_dpm_force_performance_level",
      "/sys/class/drm/card[0-9]*/device/hwmon/hwmon*/temp1_input", "/sys/class/drm/card[0-9]*/device/hwmon/hwmon*/power1_average"],
    &[],
    &["/sys/block/*/device/model", "/sys/block/*/queue/scheduler", "/sys/block/*/queue/discard_max_bytes",
      "/sys/block/*/size", "/sys/block/*/*/partition", "/sys/block/zram*/mm_stat"],
    &["/sys/class/net/*/operstate", "/sys/class/net/*/mtu", "/sys/class/net/*/statistics/rx_bytes",
      "/sys/class/net/*/statistics/tx_bytes", "/sys/class/net/*/statistics/rx_errors", "/sys/class/net/*/statistics/tx_errors"],
    &["/sys/devices/system/cpu/cpufreq/policy*/scaling_cur_freq", "/sys/devices/system/cpu/cpufreq/policy*/energy_performance_preference",
      "/sys/devices/system/cpu/cpufreq/boost", "/sys/devices/system/cpu/intel_pstate/no_turbo",
      "/sys/devices/system/cpu/cpu0/topology/physical_package_id", "/sys/devices/system/cpu/cpu0/topology/thread_siblings_list",
      "/sys/devices/system/cpu/cpu0/cpuidle/state*/name", "/sys/devices/system/cpu/cpu0/cpuidle/state*/time",
      "/sys/class/hwmon/hwmon*/name", "/sys/class/hwmon/hwmon*/temp*_input"],
];
pub const MAX_ROWS: usize = 4096;

#[derive(Default)]
pub struct Scan {
    pub rows: Vec<String>,
    pub truncated: bool,
}

/// Kinds: 0 graphics, 1 kernel parameters, 2 block devices, 3 interfaces, 4 sensors, 5 services.
pub fn scan(kind: usize) -> JoinHandle<Scan> {
    thread::spawn(move || {
        let mut scan = Scan::default();
        match kind {
            1 => {
                sysctls("/proc/sys", 0, &mut scan);
                scan.rows.sort();
            }
            5 => service_status(&mut scan),
            _ => {
                for pattern in SOURCES[kind] {
                    for path in glob(pattern) {
                        if scan.rows.len() == MAX_ROWS {
                            scan.truncated = true;
                            break;
                        }
                        let value = fs::read_to_string(&path).ok();
                        let value = value.as_deref().and_then(|v| v.lines().next()).filter(|v| !v.is_empty());
                        scan.rows.push(format!("{path}    {}", value.unwrap_or("Unavailable")));
                    }
                }
            }
        }
        scan
    })
}

fn sysctls(directory: &str, depth: u32, scan: &mut Scan) {
    let Ok(entries) = fs::read_dir(directory) else { return };
    if depth > 12 {
        return;
    }
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if scan.rows.len() == MAX_ROWS {
            scan.truncated = true;
            break;
        }
        let path = format!("{directory}/{name}");
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if meta.is_dir() {
            sysctls(&path, depth + 1, scan);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let key = path["/proc/sys/".len()..].replace('/', ".");
        use std::os::unix::fs::PermissionsExt;
        // Reading stat_refresh initiates work inside the kernel.
        let value = if key == "vm.stat_refresh" || meta.permissions().mode() & 0o444 == 0 {
            "Action interface".to_string()
        } else {
            let mut buffer = [0u8; 109];
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&path)
                .and_then(|mut f| f.read(&mut buffer))
                .ok()
                .filter(|&n| n > 0)
                .map_or("Unavailable".into(), |n| {
                    String::from_utf8_lossy(&buffer[..n]).split(['\r', '\n']).next().unwrap_or("").to_string()
                })
        };
        scan.rows.push(format!("{key}    {value}"));
    }
}

/// Only fixed, unprivileged status queries. timeout also bounds shutdown.
fn service_status(scan: &mut Scan) {
    let systemd = std::path::Path::new("/run/systemd/system").exists();
    let args: &[&str] = if systemd {
        &["4", "/usr/bin/systemctl", "--no-pager", "--plain", "--no-legend", "list-units", "--type=service", "--all"]
    } else {
        &["4", "/sbin/rc-status", "--all", "--nocolor"]
    };
    if !std::path::Path::new(args[1]).exists() || !std::path::Path::new("/usr/bin/timeout").exists() {
        scan.rows.push("Service status provider unavailable".into());
        return;
    }
    let output = Command::new("/usr/bin/timeout").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output();
    match output {
        Ok(out) if out.status.success() => {
            for line in String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.is_empty()) {
                if scan.rows.len() < MAX_ROWS {
                    scan.rows.push(line.to_string());
                } else {
                    scan.truncated = true;
                }
            }
        }
        _ => scan.rows = vec!["Service manager status query failed".into()],
    }
}

/// Sorted absolute paths matching a pattern whose components may use `*` and `[a-b]`.
pub fn glob(pattern: &str) -> Vec<String> {
    let mut found = vec![String::new()];
    for part in pattern.split('/').skip(1) {
        let mut next = Vec::new();
        for base in &found {
            if !part.contains(['*', '[']) {
                let path = format!("{base}/{part}");
                if fs::symlink_metadata(&path).is_ok() {
                    next.push(path);
                }
                continue;
            }
            let dir = if base.is_empty() { "/" } else { base };
            let Ok(entries) = fs::read_dir(dir) else { continue };
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.') && wildcard(part.as_bytes(), n.as_bytes()))
                .collect();
            names.sort();
            next.extend(names.into_iter().map(|n| format!("{base}/{n}")));
        }
        found = next;
    }
    found.retain(|p| !p.is_empty());
    found
}

fn wildcard(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.first() {
        None => name.is_empty(),
        Some(b'*') => (0..=name.len()).any(|i| wildcard(&pattern[1..], &name[i..])),
        Some(b'[') if pattern.len() >= 5 && pattern[2] == b'-' && pattern[4] == b']' => {
            name.first().is_some_and(|c| (pattern[1]..=pattern[3]).contains(c)) && wildcard(&pattern[5..], &name[1..])
        }
        Some(c) => name.first() == Some(c) && wildcard(&pattern[1..], &name[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards() {
        assert!(wildcard(b"card[0-9]*", b"card0") && wildcard(b"card[0-9]*", b"card12"));
        assert!(!wildcard(b"card[0-9]*", b"cardX") && !wildcard(b"card[0-9]*", b"renderD128"));
        assert!(wildcard(b"temp*_input", b"temp1_input") && !wildcard(b"temp*_input", b"temp1_max"));
        assert!(!glob("/proc/self/stat*").is_empty() && glob("/nonexistent/*").is_empty());
    }

    #[test]
    fn benchmark_runs_and_rejects_overlap() {
        let state = std::env::temp_dir().join(format!("goosetune-bench-state-{}", std::process::id()));
        // Only this test reads XDG_STATE_HOME, so changing it cannot race another test.
        unsafe { std::env::set_var("XDG_STATE_HOME", &state) };
        let mut bench = Bench::default();
        assert!(bench.start(3) && !bench.start(3));
        let started = Instant::now();
        let text = loop {
            if let Some(text) = bench.result() {
                break text;
            }
            assert!(started.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(20));
        };
        assert!(text.contains("ms maximum wake-up delay") && text.contains("Previous: No result"), "{text}");
        assert!(state.join("goosetune/benchmark-3").exists());
        fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn missing_tool_cannot_start() {
        let mut commands = Commands::default();
        assert_eq!(commands.start(99, ["", "", ""]), -1);
        assert_eq!(commands.start(1, ["", "", ""]), -1); // Missing required argument.
        assert_eq!(commands.poll(), 0);
    }

    #[test]
    fn private_files_round_trip() {
        let dir = std::env::temp_dir().join(format!("goosetune-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(system::atomic_write(&dir, "preferences", b"v2 7\n"));
        assert_eq!(system::read_private(&dir, "preferences", 15).as_deref(), Some("v2 7\n"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
