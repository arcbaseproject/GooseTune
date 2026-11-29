//! System counters from /proc and /sys, collected on a background thread.
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::process::Child;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Instant;

use crate::jobs::glob;

pub const PROCESS_CAP: usize = 4096;
pub const CORE_CAP: usize = 128;

#[derive(Clone, Default)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub threads: u32,
    /// Start time in clock ticks after boot; with the PID it identifies a process across PID reuse.
    pub birth: u64,
    pub ticks: u64,
    pub memory: u64,
    pub virt: u64,
    /// Percent of one core; zero on the first sighting, which has no interval.
    pub cpu: f64,
    pub seconds: f64,
    pub known: bool,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub processes: Vec<Process>,
    pub omitted: usize,
    pub interval: bool,
    pub cpu: f64,
    pub user_cpu: f64,
    pub system_cpu: f64,
    pub mem_used: f64,
    pub mem_total: f64,
    pub mem_free: f64,
    pub mem_cache: f64,
    pub commit_used: f64,
    pub commit_limit: f64,
    pub disk_read: f64,
    pub disk_write: f64,
    pub disk_free: f64,
    pub disk_total: f64,
    pub disk_ok: bool,
    pub net_in: f64,
    pub net_out: f64,
    pub net_ok: bool,
    pub threads: f64,
    pub uptime: f64,
    pub logical_cpus: f64,
    pub cores: Vec<(u32, Option<f64>)>,
    pub cores_omitted: usize,
    pub cores_attempted: bool,
    pub swap_used: Option<f64>,
    pub swap_total: Option<f64>,
    pub buffers: Option<f64>,
    pub huge_total: Option<f64>,
    pub huge_free: Option<f64>,
    /// "some avg10" for CPU, memory and I/O.
    pub pressure: [Option<f64>; 3],
    pub swap_in: Option<f64>,
    pub swap_out: Option<f64>,
    pub busiest_disk: Option<f64>,
    /// CPU kHz, CPU m°C, GPU busy %, GPU m°C, VRAM used, VRAM total.
    pub sensors: [Option<f64>; 6],
    pub host: String,
    pub chip: String,
    pub os: String,
}

pub struct Sampler {
    requests: Sender<bool>,
    results: Receiver<Snapshot>,
    pending: bool,
}

impl Sampler {
    pub fn open() -> Self {
        let (requests, incoming) = mpsc::channel::<bool>();
        let (outgoing, results) = mpsc::channel();
        thread::spawn(move || {
            let mut collector = Collector::new();
            while let Ok(cores) = incoming.recv() {
                collector.cores_enabled |= cores;
                if outgoing.send(collector.sample()).is_err() {
                    break;
                }
            }
        });
        Sampler { requests, results, pending: false }
    }

    /// Ask for the next sample unless one is outstanding. False if the collector has stopped.
    pub fn request(&mut self, cores: bool) -> bool {
        if !self.pending {
            self.pending = self.requests.send(cores).is_ok();
        }
        self.pending
    }

    pub fn take(&mut self) -> Result<Option<Snapshot>, ()> {
        if !self.pending {
            return Ok(None);
        }
        match self.results.try_recv() {
            Ok(snapshot) => {
                self.pending = false;
                Ok(Some(snapshot))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(()),
        }
    }
}

#[derive(Default)]
struct Core {
    user: u64,
    system: u64,
    idle: u64,
    baseline: bool,
}

struct Collector {
    last: Option<Instant>,
    hz: f64,
    page: f64,
    cpu: Option<(u64, u64, u64)>,
    disk: Option<(u64, u64)>,
    net: Option<(u64, u64)>,
    previous: HashMap<(u32, u64), u64>,
    cores_enabled: bool,
    cores: HashMap<u32, Core>,
    swap: Option<(u64, u64)>,
    busy: HashMap<(u32, u32), u64>,
    sensors: [Option<String>; 6],
    host: String,
    chip: String,
    os: String,
}

fn delta(now: u64, before: u64, elapsed: f64) -> f64 {
    if now >= before && elapsed > 0.0 { (now - before) as f64 / elapsed } else { 0.0 }
}

fn first_line(path: &str) -> Option<String> {
    fs::read_to_string(path).ok()?.lines().next().map(str::to_string)
}

impl Collector {
    fn new() -> Self {
        let chip = fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|info| {
                info.lines()
                    .find(|l| l.starts_with("model name") || l.starts_with("Hardware"))
                    .and_then(|l| l.split_once(':'))
                    .map(|(_, name)| name.trim().to_string())
            })
            .unwrap_or_else(|| "Linux processor".into());
        let release = first_line("/proc/sys/kernel/osrelease").unwrap_or_default();
        let mut collector = Collector {
            last: None,
            hz: unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64,
            page: unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as f64,
            cpu: None,
            disk: None,
            net: None,
            previous: HashMap::new(),
            cores_enabled: false,
            cores: HashMap::new(),
            swap: None,
            busy: HashMap::new(),
            sensors: Default::default(),
            host: first_line("/proc/sys/kernel/hostname").unwrap_or_default(),
            chip,
            os: format!("Linux / {release}"),
        };
        collector.detect_sensors();
        collector
    }

    fn detect_sensors(&mut self) {
        self.sensors[0] = glob("/sys/devices/system/cpu/cpufreq/policy*/scaling_cur_freq").into_iter().next();
        if let Some(vendor) = glob("/sys/class/drm/card[0-9]*/device/vendor").into_iter().next() {
            let device = &vendor[..vendor.rfind('/').unwrap()];
            let suffixes = ["gpu_busy_percent", "hwmon/hwmon*/temp1_input", "mem_info_vram_used", "mem_info_vram_total"];
            for (i, suffix) in suffixes.iter().enumerate() {
                self.sensors[i + 2] = glob(&format!("{device}/{suffix}")).into_iter().next();
            }
        }
        for name in glob("/sys/class/hwmon/hwmon*/name") {
            if matches!(first_line(&name).as_deref(), Some("coretemp" | "k10temp" | "zenpower")) {
                self.sensors[1] = Some(format!("{}/temp1_input", &name[..name.rfind('/').unwrap()]));
                break;
            }
        }
    }

    fn sample(&mut self) -> Snapshot {
        let start = Instant::now();
        let elapsed = self.last.map_or(0.0, |t| start.duration_since(t).as_secs_f64());
        self.last = Some(start);
        let mut s = Snapshot {
            interval: elapsed > 0.0,
            logical_cpus: unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) } as f64,
            host: self.host.clone(),
            chip: self.chip.clone(),
            os: self.os.clone(),
            ..Default::default()
        };
        self.stat(&mut s);
        self.memory(&mut s);
        self.storage(&mut s, elapsed);
        self.network(&mut s, elapsed);
        self.processes(&mut s, elapsed);
        self.activity(&mut s, elapsed);
        s.uptime = first_line("/proc/uptime")
            .and_then(|l| l.split_whitespace().next()?.parse().ok())
            .unwrap_or(0.0);
        for (i, path) in self.sensors.iter().enumerate() {
            s.sensors[i] = path
                .as_deref()
                .and_then(first_line)
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite());
        }
        s
    }

    fn stat(&mut self, s: &mut Snapshot) {
        let Ok(text) = fs::read_to_string("/proc/stat") else { return };
        let mut seen = Vec::new();
        for line in text.lines() {
            let mut fields = line.split_whitespace();
            let Some(label) = fields.next() else { continue };
            let n: Vec<u64> = fields.take(8).map(|f| f.parse().unwrap_or(0)).collect();
            if n.len() < 4 {
                continue;
            }
            let at = |i: usize| n.get(i).copied().unwrap_or(0);
            let (user, system, idle) = (at(0) + at(1), at(2) + at(5) + at(6) + at(7), at(3) + at(4));
            if label == "cpu" {
                if let Some((u, sy, i)) = self.cpu {
                    let (du, ds, di) = (delta(user, u, 1.0), delta(system, sy, 1.0), delta(idle, i, 1.0));
                    let total = du + ds + di;
                    if total > 0.0 {
                        s.user_cpu = du / total * 100.0;
                        s.system_cpu = ds / total * 100.0;
                        s.cpu = (du + ds) / total * 100.0;
                    }
                }
                self.cpu = Some((user, system, idle));
            } else if self.cores_enabled
                && let Some(id) = label.strip_prefix("cpu").and_then(|id| id.parse::<u32>().ok())
            {
                if !self.cores.contains_key(&id) && self.cores.len() == CORE_CAP {
                    s.cores_omitted += 1;
                    continue;
                }
                let core = self.cores.entry(id).or_default();
                let mut value = None;
                if core.baseline && user >= core.user && system >= core.system && idle >= core.idle {
                    let busy = (user - core.user + system - core.system) as f64;
                    let total = busy + (idle - core.idle) as f64;
                    if total > 0.0 {
                        value = Some((busy * 100.0 / total).min(100.0));
                    }
                }
                *core = Core { user, system, idle, baseline: true };
                seen.push((id, value));
            }
        }
        if self.cores_enabled {
            // Processors that went offline lose their baseline.
            self.cores.retain(|id, _| seen.iter().any(|(s, _)| s == id));
            seen.sort_by_key(|(id, _)| *id);
            s.cores = seen;
            s.cores_attempted = true;
        }
    }

    fn memory(&mut self, s: &mut Snapshot) {
        let Ok(text) = fs::read_to_string("/proc/meminfo") else { return };
        let (mut available, mut cached, mut reclaim) = (0.0, 0.0, 0.0);
        for line in text.lines() {
            let mut fields = line.split_whitespace();
            let (Some(key), Some(Ok(value))) = (fields.next(), fields.next().map(str::parse::<u64>)) else {
                continue;
            };
            let bytes = value as f64 * 1024.0;
            match key {
                "MemTotal:" => s.mem_total = bytes,
                "MemAvailable:" => available = bytes,
                "Cached:" => cached = bytes,
                "SReclaimable:" => reclaim = bytes,
                "Committed_AS:" => s.commit_used = bytes,
                "CommitLimit:" => s.commit_limit = bytes,
                "SwapTotal:" => s.swap_total = Some(bytes),
                "SwapFree:" => s.swap_used = Some(bytes), // Converted to used below.
                "Buffers:" => s.buffers = Some(bytes),
                "HugePages_Total:" => s.huge_total = Some(value as f64),
                "HugePages_Free:" => s.huge_free = Some(value as f64),
                _ => {}
            }
        }
        s.swap_used = match (s.swap_total, s.swap_used) {
            (Some(total), Some(free)) if total >= free => Some(total - free),
            _ => None,
        };
        s.mem_free = available;
        s.mem_used = (s.mem_total - available).max(0.0);
        s.mem_cache = cached + reclaim;
        for (i, kind) in ["cpu", "memory", "io"].iter().enumerate() {
            s.pressure[i] = fs::read_to_string(format!("/proc/pressure/{kind}")).ok().and_then(|t| pressure(&t));
        }
    }

    fn storage(&mut self, s: &mut Snapshot, elapsed: f64) {
        let mut vfs: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c"/".as_ptr(), &mut vfs) } == 0 {
            s.disk_free = vfs.f_bavail as f64 * vfs.f_frsize as f64;
            s.disk_total = vfs.f_blocks as f64 * vfs.f_frsize as f64;
        }
        let Ok(text) = fs::read_to_string("/proc/diskstats") else {
            self.disk = None;
            return;
        };
        let (mut read, mut write) = (0u64, 0u64);
        for fields in text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()) {
            // Whole physical devices only: no partitions, loopbacks, dm or md layers.
            if fields.len() < 10 || !Path::new(&format!("/sys/block/{}/device", fields[2])).exists() {
                continue;
            }
            read += fields[5].parse::<u64>().unwrap_or(0) * 512;
            write += fields[9].parse::<u64>().unwrap_or(0) * 512;
            s.disk_ok = true;
        }
        if let Some((r, w)) = self.disk {
            s.disk_read = delta(read, r, elapsed);
            s.disk_write = delta(write, w, elapsed);
        }
        self.disk = Some((read, write));
    }

    fn network(&mut self, s: &mut Snapshot, elapsed: f64) {
        let Ok(text) = fs::read_to_string("/proc/net/dev") else {
            self.net = None;
            return;
        };
        let (mut rx, mut tx) = (0u64, 0u64);
        for line in text.lines() {
            let Some((name, counters)) = line.split_once(':') else { continue };
            let name = name.trim();
            if name == "lo" || ["veth", "docker", "br-", "tun", "tap"].iter().any(|p| name.starts_with(p)) {
                continue;
            }
            let n: Vec<u64> = counters.split_whitespace().map(|f| f.parse().unwrap_or(0)).collect();
            if n.len() >= 9 {
                rx += n[0];
                tx += n[8];
            }
        }
        if let Some((r, t)) = self.net {
            s.net_in = delta(rx, r, elapsed);
            s.net_out = delta(tx, t, elapsed);
        }
        self.net = Some((rx, tx));
        s.net_ok = true;
    }

    fn processes(&mut self, s: &mut Snapshot, elapsed: f64) {
        let Ok(entries) = fs::read_dir("/proc") else { return };
        let mut seen = HashMap::new();
        for entry in entries.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let Some(mut p) = read_stat(pid, self.page) else { continue };
            if s.processes.len() == PROCESS_CAP {
                s.omitted += 1;
                continue;
            }
            s.threads += p.threads as f64;
            if p.known {
                p.seconds = p.ticks as f64 / self.hz;
                if let Some(&old) = self.previous.get(&(pid, p.birth)) {
                    p.cpu = delta(p.ticks, old, elapsed) * 100.0 / self.hz;
                }
                seen.insert((pid, p.birth), p.ticks);
            }
            s.processes.push(p);
        }
        self.previous = seen;
    }

    fn activity(&mut self, s: &mut Snapshot, elapsed: f64) {
        let vmstat = fs::read_to_string("/proc/vmstat").unwrap_or_default();
        let counter = |key: &str| {
            vmstat.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(' ')?.trim().parse::<u64>().ok())
        };
        let swap = counter("pswpin").zip(counter("pswpout"));
        if let (Some((i, o)), Some((old_i, old_o))) = (swap, self.swap)
            && elapsed > 0.0
            && i >= old_i
            && o >= old_o
        {
            s.swap_in = Some((i - old_i) as f64 * self.page / elapsed);
            s.swap_out = Some((o - old_o) as f64 * self.page / elapsed);
        }
        self.swap = swap;
        let mut busy = HashMap::new();
        for fields in fs::read_to_string("/proc/diskstats").unwrap_or_default().lines().map(|l| l.split_whitespace().collect::<Vec<_>>()) {
            if fields.len() < 13 || !Path::new(&format!("/sys/block/{}/device", fields[2])).exists() {
                continue;
            }
            let id = (fields[0].parse().unwrap_or(0), fields[1].parse().unwrap_or(0));
            let ms: u64 = fields[12].parse().unwrap_or(0);
            if let Some(&old) = self.busy.get(&id)
                && ms >= old
                && elapsed > 0.0
            {
                let percent = ((ms - old) as f64 / (elapsed * 10.0)).min(100.0);
                s.busiest_disk = Some(s.busiest_disk.unwrap_or(0.0).max(percent));
            }
            busy.insert(id, ms);
        }
        self.busy = busy;
    }
}

pub fn pressure(text: &str) -> Option<f64> {
    text.lines()
        .find_map(|l| l.strip_prefix("some avg10=")?.split_whitespace().next()?.parse::<f64>().ok())
        .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
}

fn read_stat(pid: u32, page: f64) -> Option<Process> {
    let line = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(pid, &line, page)
}

pub fn parse_stat(pid: u32, line: &str, page: f64) -> Option<Process> {
    let (first, last) = (line.find('(')?, line.rfind(')')?);
    if last <= first {
        return None;
    }
    let mut p = Process { pid, name: line[first + 1..last].to_string(), ..Default::default() };
    let mut field = 3;
    for token in line.get(last + 2..).unwrap_or("").split_whitespace() {
        match field {
            14 | 15 => p.ticks += token.parse::<u64>().unwrap_or(0),
            20 => p.threads = token.parse().unwrap_or(0),
            22 => p.birth = token.parse().unwrap_or(0),
            23 => p.virt = token.parse().unwrap_or(0),
            24 => p.memory = (token.parse::<i64>().unwrap_or(0).max(0) as f64 * page) as u64,
            _ => {}
        }
        field += 1;
    }
    p.known = field > 24;
    Some(p)
}

fn birth(pid: u32) -> u64 {
    read_stat(pid, 0.0).map_or(0, |p| p.birth)
}

/// Cumulative read and write bytes, only while the PID still names the same process.
pub fn read_io(pid: u32, start: u64) -> Option<(u64, u64)> {
    if start == 0 || birth(pid) != start {
        return None;
    }
    let text = fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
    let value = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.trim().parse::<u64>().ok());
    let io = value("read_bytes:").zip(value("write_bytes:"))?;
    (birth(pid) == start).then_some(io)
}

/// A reused PID must not attach a new executable to an old selection.
pub fn executable(pid: u32, start: u64) -> Option<String> {
    let path = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    (start != 0 && birth(pid) == start).then(|| path.to_string_lossy().into_owned())
}

pub const ACTION_OK: i32 = 1;

fn action_errno(error: i32) -> i32 {
    match error {
        libc::ESRCH | libc::ENOENT => -1,
        libc::EPERM | libc::EACCES => -2,
        libc::ENOSYS => -7,
        _ => -6,
    }
}

/// Send SIGTERM, or SIGKILL when forced, through a pidfd pinned to the verified process.
pub fn control(pid: u32, start: u64, force: bool) -> i32 {
    if pid <= 1 || pid > i32::MAX as u32 {
        return -5;
    }
    if start == 0 {
        return -4;
    }
    unsafe {
        let fd = libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) as i32;
        if fd < 0 {
            return action_errno(*libc::__errno_location());
        }
        let mut result = -1;
        if birth(pid) == start {
            let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
            result = if libc::syscall(libc::SYS_pidfd_send_signal, fd, signal, std::ptr::null::<u8>(), 0) == 0 {
                ACTION_OK
            } else {
                action_errno(*libc::__errno_location())
            };
        }
        libc::close(fd);
        result
    }
}

/// Open the folder containing `path` with xdg-open; one file manager launch at a time.
pub fn reveal(path: &str, launcher: &mut Option<Child>) -> i32 {
    if launcher.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
        return -8;
    }
    *launcher = None;
    let Some(parent) = Path::new(path).parent().filter(|_| path.starts_with('/') && path.len() > 1) else {
        return -9;
    };
    match std::process::Command::new("xdg-open").arg(parent).spawn() {
        Ok(child) => {
            *launcher = Some(child);
            ACTION_OK
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => -7,
        Err(e) => action_errno(e.raw_os_error().unwrap_or(0)),
    }
}

pub const SERIES: usize = 6;
pub const HISTORY: usize = 3600;

/// Whole-system history: CPU %, memory %, disk read, disk write, download, upload.
#[derive(Default)]
pub struct History {
    samples: VecDeque<[f32; SERIES]>,
}

impl History {
    pub fn push(&mut self, s: &Snapshot) {
        let memory = if s.mem_total > 0.0 { s.mem_used / s.mem_total * 100.0 } else { 0.0 };
        let values = [s.cpu, memory, s.disk_read, s.disk_write, s.net_in, s.net_out];
        if self.samples.len() == HISTORY {
            self.samples.pop_front();
        }
        self.samples.push_back(values.map(|v| v as f32));
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Right-aligned, averaged buckets over the last `span` samples; never invents history.
    pub fn bucket(&self, series: usize, bucket: usize, buckets: usize, span: usize) -> Option<f64> {
        if series >= SERIES || buckets == 0 || bucket >= buckets {
            return None;
        }
        let span = span.clamp(buckets, HISTORY);
        let (begin, end) = (bucket * span / buckets, (bucket + 1) * span / buckets);
        let missing = span.saturating_sub(self.samples.len());
        let readings: Vec<f32> = (begin.max(missing)..end)
            .map(|i| self.samples[self.samples.len() + i - span][series])
            .filter(|v| *v >= 0.0)
            .collect();
        (!readings.is_empty()).then(|| readings.iter().map(|&v| v as f64).sum::<f64>() / readings.len() as f64)
    }
}

/// Text for a value: 0 integer, 1 bytes, 2 bytes per second, 3 percent, 4 h:mm:ss, 5 milliseconds.
pub fn format(value: f64, style: u8) -> String {
    match style {
        1 | 2 => {
            let units = ["B", "KiB", "MiB", "GiB", "TiB"];
            let (mut v, mut u) = (value, 0);
            while v >= 1024.0 && u < 4 {
                v /= 1024.0;
                u += 1;
            }
            let rate = if style == 2 { "/s" } else { "" };
            if v >= 100.0 || u == 0 { format!("{v:.0} {}{rate}", units[u]) } else { format!("{v:.1} {}{rate}", units[u]) }
        }
        3 => format!("{value:.1}%"),
        4 => {
            let n = value.max(0.0) as u64;
            format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
        }
        5 => format!("{value:.1} ms"),
        _ => format!("{value:.0}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_with_spaces_and_parentheses_in_name() {
        let line = "42 (Web (Content) x) S 1 42 42 0 -1 4194560 1 0 0 0 150 50 0 0 20 0 7 0 12345 1000 25 18446744073709551615";
        let p = parse_stat(42, line, 4096.0).unwrap();
        assert_eq!(p.name, "Web (Content) x");
        assert_eq!((p.ticks, p.threads, p.birth, p.virt, p.memory), (200, 7, 12345, 1000, 25 * 4096));
        assert!(p.known && !parse_stat(1, "1 (short) S 0", 4096.0).unwrap().known);
    }

    #[test]
    fn pressure_parsing() {
        assert_eq!(pressure("some avg10=2.40 avg60=1.00 avg300=0.50 total=1\n"), Some(2.40));
        assert_eq!(pressure("full avg10=1.0\n"), None);
        assert_eq!(pressure("some avg10=nan\n"), None);
    }

    #[test]
    fn history_buckets_are_right_aligned() {
        let mut h = History::default();
        assert_eq!(h.bucket(0, 0, 2, 4), None);
        for cpu in [10.0, 20.0, 30.0] {
            h.push(&Snapshot { cpu, ..Default::default() });
        }
        // Span 4 with 3 samples: bucket 0 covers [missing, 10], bucket 1 covers [20, 30].
        assert_eq!(h.bucket(0, 0, 2, 4), Some(10.0));
        assert_eq!(h.bucket(0, 1, 2, 4), Some(25.0));
        assert_eq!(h.bucket(0, 0, 4, 4), None);
    }

    #[test]
    fn formats() {
        assert_eq!(format(1536.0, 1), "1.5 KiB");
        assert_eq!(format(512.0, 2), "512 B/s");
        assert_eq!(format(3725.0, 4), "1:02:05");
        assert_eq!(format(12.345, 3), "12.3%");
    }

    #[test]
    fn sampler_delivers_snapshots() {
        let mut sampler = Sampler::open();
        assert!(sampler.request(true));
        let started = Instant::now();
        let snapshot = loop {
            if let Some(s) = sampler.take().unwrap() {
                break s;
            }
            assert!(started.elapsed().as_secs() < 10);
            thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!(!snapshot.processes.is_empty() && snapshot.mem_total > 0.0 && snapshot.cores_attempted);
        assert!(snapshot.processes.iter().any(|p| p.pid == std::process::id()));
    }
}
