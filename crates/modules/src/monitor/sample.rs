//! Readings from /proc and /sys, with no daemon and no dependency. A [`Sampler`]
//! keeps the last counters, so each reading holds rates since the one before.

use gtk::gio::{self, prelude::*};
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::time::Instant;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// The whole CPU, 0 to 100.
    pub cpu: f64,
    /// CPU threads, to turn a share of the whole CPU into cores.
    pub cores: usize,
    pub mem_used: u64,
    pub mem_total: u64,
    /// The CPU package, in °C. None when no sensor is known.
    pub temp: Option<f64>,
    /// The CPU slows down to cool off. None when the system does not tell
    /// (most AMD CPUs), or cannot tell yet (Intel, near TjMax, see
    /// `throttle_step`): then only the temperature counts.
    pub throttled: Option<bool>,
    /// Bytes per second, all interfaces but loopback.
    pub net_down: f64,
    pub net_up: f64,
    /// The home folder's disk.
    pub disk_free: u64,
    pub disk_total: u64,
    /// The system disk (`/`), when it is not the home folder's. Else 0.
    pub root_free: u64,
    pub root_total: u64,
    /// Watts drawn from the battery, while it discharges.
    pub battery_watts: Option<f64>,
    /// Hours left at that rate.
    pub battery_hours: Option<f64>,
    /// The user's apps, busiest first.
    pub apps: Vec<App>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The app's name, from its .desktop file when one matches.
    pub name: String,
    pub icon: Option<String>,
    /// Share of the whole CPU, 0 to 100.
    pub cpu: f64,
    pub pids: Vec<i32>,
}

pub struct Sampler {
    cpu: (u64, u64),
    procs: HashMap<i32, u64>,
    net: (u64, u64),
    /// Intel's thermal throttle counters, at the last reading.
    throttles: Option<Throttles>,
    /// The counters that throttle now, and those that may.
    throttle_state: ThrottleState,
    at: Instant,
    uid: u32,
    /// Executable name to (app name, icon), from the installed .desktop files.
    apps: HashMap<String, (String, Option<String>)>,
}

impl Sampler {
    pub fn new() -> Self {
        let uid = std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
        let mut this = Self { cpu: (0, 0), procs: HashMap::new(), net: (0, 0), throttles: None, throttle_state: ThrottleState::default(), at: Instant::now(), uid, apps: desktop_apps() };
        // A first reading sets the counters; rates start with the next one.
        this.read();
        this
    }

    pub fn read(&mut self) -> Reading {
        let secs = self.at.elapsed().as_secs_f64().max(0.001);
        self.at = Instant::now();
        let mut r = Reading::default();

        let (busy, total) = read("/proc/stat").as_deref().and_then(cpu_ticks).unwrap_or_default();
        let dt = total.saturating_sub(self.cpu.1);
        if dt > 0 {
            r.cpu = 100.0 * busy.saturating_sub(self.cpu.0) as f64 / dt as f64;
        }
        self.cpu = (busy, total);
        r.cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);

        if let Some((total, available)) = read("/proc/meminfo").as_deref().map(meminfo) {
            r.mem_total = total;
            r.mem_used = total.saturating_sub(available);
        }
        r.temp = cpu_temp();
        let counts = throttle_counts();
        r.throttled = match &counts {
            Some(now) => {
                // With no package sensor, the one CPU temperature counts.
                let offset = tcc_offset();
                let near_crit = package_near_crit(offset).unwrap_or_else(|| r.temp.is_none_or(|t| t >= CRIT - offset - COOL));
                throttle_step(self.throttles.as_ref(), now, &mut self.throttle_state, near_crit)
            }
            None => cooling_on(&cpu_cooling()),
        };
        self.throttles = counts;

        let (rx, tx) = read("/proc/net/dev").as_deref().map(net_bytes).unwrap_or_default();
        if self.net != (0, 0) {
            r.net_down = rx.saturating_sub(self.net.0) as f64 / secs;
            r.net_up = tx.saturating_sub(self.net.1) as f64 / secs;
        }
        self.net = (rx, tx);

        let home = gtk::glib::home_dir();
        (r.disk_free, r.disk_total) = disk_space(&home);
        if !same_disk(&home, "/".as_ref()) {
            (r.root_free, r.root_total) = disk_space("/".as_ref());
        }
        (r.battery_watts, r.battery_hours) = battery();
        r.apps = self.apps(dt);
        r
    }

    /// CPU per app since the last reading. Child processes count for the app
    /// that started them (Firefox's tabs, an editor's helpers).
    fn apps(&mut self, dt: u64) -> Vec<App> {
        let mut procs: HashMap<i32, (i32, String, u64)> = HashMap::new();
        for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<i32>() else { continue };
            // Only the user's own processes: the others cannot be ended anyway.
            if entry.metadata().map(|m| m.uid()).ok() != Some(self.uid) {
                continue;
            }
            let Some((comm, ppid, ticks)) = read(&format!("/proc/{pid}/stat")).as_deref().and_then(pid_stat) else { continue };
            procs.insert(pid, (ppid, comm, ticks));
        }
        let mut groups: HashMap<String, App> = HashMap::new();
        for (&pid, (_, comm, ticks)) in &procs {
            let used = ticks.saturating_sub(self.procs.get(&pid).copied().unwrap_or(*ticks));
            // The nearest ancestor that is a known app, else the process itself.
            let (mut at, mut key) = (pid, None);
            for _ in 0..32 {
                let Some((ppid, c, _)) = procs.get(&at) else { break };
                if self.apps.contains_key(&c.to_lowercase()) {
                    key = Some(c.to_lowercase());
                }
                at = *ppid;
            }
            let key = key.unwrap_or_else(|| comm.to_lowercase());
            let (name, icon) = self.apps.get(&key).cloned().unwrap_or_else(|| (comm.clone(), None));
            let app = groups.entry(key).or_insert_with(|| App { name, icon, ..App::default() });
            if dt > 0 {
                app.cpu += 100.0 * used as f64 / dt as f64;
            }
            app.pids.push(pid);
        }
        self.procs = procs.into_iter().map(|(pid, (_, _, t))| (pid, t)).collect();
        let mut apps: Vec<App> = groups.into_values().collect();
        apps.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        apps
    }
}

/// (free, total) bytes of the disk that holds `path`.
fn disk_space(path: &std::path::Path) -> (u64, u64) {
    match gio::File::for_path(path).query_filesystem_info("filesystem::free,filesystem::size", gio::Cancellable::NONE) {
        Ok(info) => (info.attribute_uint64("filesystem::free"), info.attribute_uint64("filesystem::size")),
        Err(_) => (0, 0),
    }
}

/// True when both paths are on the same disk, so it gets only one alert.
/// The device id is not enough: btrfs gives each subvolume (`@`, `@home`) its
/// own id, but they share their space. So also compare the mount source.
fn same_disk(a: &std::path::Path, b: &std::path::Path) -> bool {
    let dev = |p: &std::path::Path| std::fs::metadata(p).map(|m| m.dev()).ok();
    if dev(a).is_some() && dev(a) == dev(b) {
        return true;
    }
    let Some(mounts) = read("/proc/self/mountinfo") else { return false };
    // Follow symlinks first, like the space query does: home may point to another disk.
    let (Ok(a), Ok(b)) = (a.canonicalize(), b.canonicalize()) else { return false };
    let (a, b) = (mount_source(&mounts, &a), mount_source(&mounts, &b));
    a.is_some() && a == b
}

/// The device behind the mount that holds `path`, from /proc/self/mountinfo.
/// None when it is not a real device (tmpfs, overlay…).
fn mount_source<'a>(mounts: &'a str, path: &std::path::Path) -> Option<&'a str> {
    let mut best: Option<(usize, &str)> = None;
    for line in mounts.lines() {
        let Some((head, tail)) = line.split_once(" - ") else { continue };
        let (Some(point), Some(source)) = (head.split(' ').nth(4), tail.split(' ').nth(1)) else { continue };
        let point = point.replace("\\040", " ");
        // The deepest mount wins; for the same point, the last one.
        if path.starts_with(&point) && best.is_none_or(|(len, _)| point.len() >= len) {
            best = Some((point.len(), source));
        }
    }
    best.map(|(_, s)| s).filter(|s| s.starts_with('/'))
}

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// (busy, total) ticks of all CPUs, from /proc/stat's first line.
fn cpu_ticks(stat: &str) -> Option<(u64, u64)> {
    let v: Vec<u64> = stat.lines().next()?.split_whitespace().skip(1).take(8).filter_map(|n| n.parse().ok()).collect();
    if v.len() < 8 {
        return None;
    }
    let total: u64 = v.iter().sum();
    // idle and iowait.
    Some((total - v[3] - v[4], total))
}

/// (total, available) bytes.
fn meminfo(text: &str) -> (u64, u64) {
    let field = |name: &str| {
        text.lines().find(|l| l.starts_with(name)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) * 1024
    };
    (field("MemTotal:"), field("MemAvailable:"))
}

/// (received, sent) bytes, all interfaces but loopback.
fn net_bytes(text: &str) -> (u64, u64) {
    text.lines()
        .skip(2)
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            if name.trim() == "lo" {
                return None;
            }
            let v: Vec<u64> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            Some((*v.first()?, *v.get(8)?))
        })
        .fold((0, 0), |(a, b), (rx, tx)| (a + rx, b + tx))
}

/// (name, parent pid, CPU ticks) from /proc/<pid>/stat. The name may hold
/// spaces and parentheses, so the fields are read after the last ')'.
fn pid_stat(text: &str) -> Option<(String, i32, u64)> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let name = text[open + 1..close].to_string();
    let f: Vec<&str> = text[close + 1..].split_whitespace().collect();
    // After ')': state(0) ppid(1) … utime(11) stime(12).
    let ppid = f.get(1)?.parse().ok()?;
    let ticks = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
    Some((name, ppid, ticks))
}

/// The CPU package temperature, from the first known hwmon driver.
fn cpu_temp() -> Option<f64> {
    let dirs: Vec<_> = std::fs::read_dir("/sys/class/hwmon").ok()?.flatten().map(|e| e.path()).collect();
    for driver in ["coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz"] {
        for dir in &dirs {
            if std::fs::read_to_string(dir.join("name")).is_ok_and(|n| n.trim() == driver) {
                let milli: f64 = std::fs::read_to_string(dir.join("temp1_input")).ok()?.trim().parse().ok()?;
                return Some(milli / 1000.0);
            }
        }
    }
    None
}

/// Degrees below TjMax at which an Intel CPU starts to throttle (the TCC
/// offset). The firmware or thermald may set it. From the processor
/// thermal driver; 0 when it is not loaded. The driver may load after the
/// shell starts, so the path is kept only once found.
fn tcc_offset() -> f64 {
    static PATH: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
    let mut path = PATH.lock().unwrap_or_else(|e| e.into_inner());
    if path.as_ref().is_none_or(|p| !p.exists()) {
        *path = ["/sys/bus/pci/devices", "/sys/bus/platform/devices"]
            .iter()
            .flat_map(|bus| std::fs::read_dir(bus).into_iter().flatten().flatten())
            .map(|e| e.path().join("tcc_offset_degree_celsius"))
            .find(|p| p.exists());
    }
    path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse().ok()).unwrap_or(0.0)
}

/// True when an Intel CPU package (socket or die) is near the temperature
/// at which it throttles: TjMax minus the TCC `offset`. From coretemp: the
/// "Package id N" sensors, each with its own TjMax. None when there is no
/// such sensor.
fn package_near_crit(offset: f64) -> Option<bool> {
    let mut found = None;
    for entry in std::fs::read_dir("/sys/class/hwmon").into_iter().flatten().flatten() {
        let dir = entry.path();
        let get = |f: &str| std::fs::read_to_string(dir.join(f)).ok().map(|s| s.trim().to_string());
        if get("name").as_deref() != Some("coretemp") || !get("temp1_label").is_some_and(|l| l.starts_with("Package id ")) {
            continue;
        }
        let Some(temp) = get("temp1_input").and_then(|s| s.parse::<f64>().ok()) else { continue };
        let crit = get("temp1_crit").and_then(|s| s.parse::<f64>().ok()).map_or(CRIT, |c| c / 1000.0);
        *found.get_or_insert(false) |= temp / 1000.0 >= crit - offset - COOL;
    }
    found
}

/// Intel's thermal throttle counters, per CPU, for the core and the package:
/// (throttles started, total throttle time in ms). None on other CPUs.
type Throttles = HashMap<String, (u64, u64)>;

fn throttle_counts() -> Option<Throttles> {
    let mut map = HashMap::new();
    for entry in std::fs::read_dir("/sys/devices/system/cpu").ok()?.flatten() {
        let read = |f: &str| std::fs::read_to_string(entry.path().join(f)).ok().and_then(|s| s.trim().parse::<u64>().ok());
        for kind in ["core", "package"] {
            if let Some(count) = read(&format!("thermal_throttle/{kind}_throttle_count")) {
                let ms = read(&format!("thermal_throttle/{kind}_throttle_total_time_ms")).unwrap_or(0);
                map.insert(format!("{}/{kind}", entry.file_name().to_string_lossy()), (count, ms));
            }
        }
    }
    (!map.is_empty()).then_some(map)
}

/// Intel counts a throttle when it starts, and adds its time when it ends.
/// So a counter throttles from a new start until its time grows. A throttle
/// that starts and ends between two readings counts for one reading only.
/// A counter is unknown when it may throttle but the counters cannot tell:
/// at the start, when its CPU comes online, or when the count and the time
/// both grow and it is not clear that the last start ended (it was not off,
/// or it started more than once). An unknown counter is known again with
/// its next start or its next time growth alone.
/// The kernel does not time the throttles that start far below TjMax, so
/// all throttles end when `near_crit` is false: every package is more than
/// [`COOL`] degrees below the temperature at which it throttles. Packages are not matched to CPUs: their sensor
/// ids are not the ids in /sys/devices/system/cpu. A CPU that goes offline
/// ends its throttles. Returns None when no counter throttles and one is
/// unknown: then the temperature limit counts.
fn throttle_step(before: Option<&Throttles>, now: &Throttles, state: &mut ThrottleState, near_crit: bool) -> Option<bool> {
    let ThrottleState { ongoing, unknown } = state;
    let mut started = false;
    for (key, &(count, ms)) in now {
        let Some(&(count0, ms0)) = before.and_then(|b| b.get(key)) else {
            ongoing.remove(key);
            unknown.insert(key.clone());
            continue;
        };
        let (start, end) = (count > count0, ms > ms0);
        started |= start;
        if start && end && (ongoing.contains(key) || unknown.contains(key) || count - count0 > 1) {
            ongoing.remove(key);
            unknown.insert(key.clone());
        } else if start && !end {
            ongoing.insert(key.clone());
            unknown.remove(key);
        } else if end {
            ongoing.remove(key);
            unknown.remove(key);
        }
    }
    ongoing.retain(|key| near_crit && now.contains_key(key));
    unknown.retain(|key| near_crit && now.contains_key(key));
    if started || !ongoing.is_empty() {
        Some(true)
    } else if !unknown.is_empty() {
        None
    } else {
        Some(false)
    }
}

/// The Intel counters that throttle now, and those that may.
#[derive(Default)]
struct ThrottleState {
    /// They started and did not end yet.
    ongoing: HashSet<String>,
    /// The counters cannot tell, see [`throttle_step`].
    unknown: HashSet<String>,
}

/// Degrees below the throttle temperature (TjMax minus the TCC offset) that
/// mean an untimed throttle is over. The kernel does not time throttles that
/// start more than 10 °C below TjMax.
const COOL: f64 = 15.0;

/// TjMax when coretemp does not tell. Most Intel CPUs use 100 °C.
const CRIT: f64 = 100.0;

/// (type, cur_state) of each thermal cooling device that slows a CPU down.
/// ARM boards have one per CPU cluster ("cpufreq-cpu0").
fn cpu_cooling() -> Vec<(String, u64)> {
    let mut list = Vec::new();
    for entry in std::fs::read_dir("/sys/class/thermal").into_iter().flatten().flatten() {
        let dir = entry.path();
        let kind = std::fs::read_to_string(dir.join("type")).unwrap_or_default();
        let state = std::fs::read_to_string(dir.join("cur_state")).ok().and_then(|s| s.trim().parse().ok());
        if let Some(state) = state {
            list.push((kind.trim().to_string(), state));
        }
    }
    list
}

/// True while one CPU cooling device is on. None when there is none. Only
/// "cpufreq-*" counts: x86 also lists "Processor" devices, but the firmware
/// throttles there without telling them.
fn cooling_on(devices: &[(String, u64)]) -> Option<bool> {
    let cpu: Vec<u64> = devices.iter().filter(|(kind, _)| kind.starts_with("cpufreq-")).map(|(_, s)| *s).collect();
    (!cpu.is_empty()).then(|| cpu.iter().any(|s| *s > 0))
}

/// (watts, hours left) while a battery discharges.
fn battery() -> (Option<f64>, Option<f64>) {
    for entry in std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten() {
        let dir = entry.path();
        let get = |f: &str| std::fs::read_to_string(dir.join(f)).ok().and_then(|s| s.trim().parse::<f64>().ok());
        let kind = std::fs::read_to_string(dir.join("type")).unwrap_or_default();
        let status = std::fs::read_to_string(dir.join("status")).unwrap_or_default();
        if kind.trim() != "Battery" || status.trim() != "Discharging" {
            continue;
        }
        // power_now in µW, or current_now (µA) times voltage_now (µV).
        let watts = get("power_now").map(|p| p / 1e6).or_else(|| Some(get("current_now")? * get("voltage_now")? / 1e12));
        let hours = match (get("energy_now"), get("charge_now"), get("power_now"), get("current_now")) {
            (Some(e), _, Some(p), _) if p > 0.0 => Some(e / p),
            (_, Some(c), _, Some(i)) if i > 0.0 => Some(c / i),
            _ => None,
        };
        return (watts.filter(|w| *w > 0.0), hours);
    }
    (None, None)
}

/// Executable name (lowercase) to (app name, icon), from the .desktop files.
fn desktop_apps() -> HashMap<String, (String, Option<String>)> {
    let mut map = HashMap::new();
    for app in gio::AppInfo::all() {
        let exe = app.executable();
        let Some(base) = exe.as_ref().and_then(|e| e.file_name()) else { continue };
        let icon = app.icon().and_then(|i| i.downcast::<gio::ThemedIcon>().ok()).and_then(|t| t.names().first().map(|n| n.to_string()));
        // /proc keeps 15 characters of a name.
        let key: String = base.to_string_lossy().to_lowercase().chars().take(15).collect();
        map.entry(key).or_insert((app.name().to_string(), icon));
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_ticks_leave_out_idle_and_iowait() {
        assert_eq!(cpu_ticks("cpu  10 0 5 80 5 0 0 0 0 0\ncpu0 1 2"), Some((15, 100)));
    }

    #[test]
    fn btrfs_subvolumes_are_one_disk() {
        let t = "23 1 0:25 /@ / rw - btrfs /dev/nvme0n1p2 rw\n\
                 24 23 0:26 /@home /home rw - btrfs /dev/nvme0n1p2 rw\n\
                 25 23 0:27 / /tmp rw - tmpfs tmpfs rw\n\
                 26 23 259:3 / /data\\040disk rw - ext4 /dev/sda1 rw\n";
        let src = |p: &str| mount_source(t, p.as_ref());
        assert_eq!(src("/home/me"), Some("/dev/nvme0n1p2"));
        assert_eq!(src("/"), src("/home/me"));
        assert_eq!(src("/homework"), Some("/dev/nvme0n1p2"));
        assert_eq!(src("/data disk/x"), Some("/dev/sda1"));
        assert_eq!(src("/tmp/x"), None);
    }

    #[test]
    fn only_cpu_cooling_devices_tell_about_throttling() {
        let d = |kind: &str, state| (kind.to_string(), state);
        assert_eq!(cooling_on(&[d("Processor", 2), d("Fan", 1)]), None);
        assert_eq!(cooling_on(&[d("cpufreq-cpu0", 0), d("cpufreq-cpu4", 0)]), Some(false));
        assert_eq!(cooling_on(&[d("cpufreq-cpu0", 0), d("cpufreq-cpu4", 3)]), Some(true));
    }

    #[test]
    fn a_throttle_lasts_until_its_time_is_counted() {
        let t = |list: &[(&str, u64, u64)]| list.iter().map(|&(k, c, ms)| (k.to_string(), (c, ms))).collect::<Throttles>();
        let mut s = ThrottleState::default();
        let mut step = |a: Option<&Throttles>, b: &Throttles, near_crit: bool| throttle_step(a, b, &mut s, near_crit);
        let idle = t(&[("cpu0/core", 3, 500), ("cpu0/package", 1, 200)]);
        assert_eq!(step(None, &idle, true), None, "at the start, a throttle may go on");
        assert_eq!(step(Some(&idle), &idle, true), None);
        assert_eq!(step(Some(&idle), &idle, false), Some(false), "far below TjMax, nothing throttles");
        // It starts, and lasts with no new count.
        let hot = t(&[("cpu0/core", 4, 500), ("cpu0/package", 1, 200)]);
        assert_eq!(step(Some(&idle), &hot, true), Some(true));
        assert_eq!(step(Some(&hot), &hot, true), Some(true), "still on");
        // Its time grows: it is over.
        let done = t(&[("cpu0/core", 4, 900), ("cpu0/package", 1, 200)]);
        assert_eq!(step(Some(&hot), &done, true), Some(false));
        // A short one between two readings: on for this reading only.
        let short = t(&[("cpu0/core", 5, 950), ("cpu0/package", 1, 200)]);
        assert_eq!(step(Some(&done), &short, true), Some(true));
        assert_eq!(step(Some(&short), &short, true), Some(false));
        // One counter ends while another goes on.
        let both = t(&[("cpu0/core", 6, 950), ("cpu0/package", 2, 200)]);
        assert_eq!(step(Some(&short), &both, true), Some(true));
        let core_done = t(&[("cpu0/core", 6, 999), ("cpu0/package", 2, 200)]);
        assert_eq!(step(Some(&both), &core_done, true), Some(true), "the package still throttles");
        // A throttle the kernel does not time ends when every package is far below TjMax.
        assert_eq!(step(Some(&core_done), &core_done, false), Some(false));
    }

    #[test]
    fn the_counters_cannot_always_tell() {
        let t = |c, ms| HashMap::from([("cpu0/core".to_string(), (c, ms))]);
        let mut s = ThrottleState::default();
        assert_eq!(throttle_step(Some(&t(10, 500)), &t(11, 500), &mut s, true), Some(true));
        // The first one ends and a second one may start between two readings.
        assert_eq!(throttle_step(Some(&t(11, 500)), &t(12, 550), &mut s, true), Some(true));
        assert_eq!(throttle_step(Some(&t(12, 550)), &t(12, 550), &mut s, true), None, "the temperature counts");
        // Its time grows alone: it is over.
        assert_eq!(throttle_step(Some(&t(12, 550)), &t(12, 600), &mut s, true), Some(false));
        // Two start and the time grows: both may be over, or one may go on.
        assert_eq!(throttle_step(Some(&t(12, 600)), &t(14, 650), &mut s, true), Some(true));
        assert_eq!(throttle_step(Some(&t(14, 650)), &t(14, 650), &mut s, true), None);
        // A new start alone: it throttles again.
        assert_eq!(throttle_step(Some(&t(14, 650)), &t(15, 650), &mut s, true), Some(true));
        assert_eq!(throttle_step(Some(&t(15, 650)), &t(15, 650), &mut s, true), Some(true));
    }

    #[test]
    fn a_cpu_that_comes_and_goes() {
        let mut s = ThrottleState::default();
        let one = |c| HashMap::from([("cpu0/core".to_string(), (0, 0)), ("cpu1/core".to_string(), (c, 0))]);
        let cpu0 = HashMap::from([("cpu0/core".to_string(), (0, 0))]);
        assert_eq!(throttle_step(Some(&one(1)), &one(2), &mut s, true), Some(true));
        // cpu1 goes offline: its counters are gone.
        assert_eq!(throttle_step(Some(&one(2)), &cpu0, &mut s, true), Some(false));
        // It comes back: it may already throttle, so the temperature counts.
        assert_eq!(throttle_step(Some(&cpu0), &one(2), &mut s, true), None);
        assert_eq!(throttle_step(Some(&one(2)), &one(2), &mut s, true), None);
        assert_eq!(throttle_step(Some(&one(2)), &one(3), &mut s, true), Some(true));
    }

    #[test]
    fn meminfo_reads_kilobytes() {
        assert_eq!(meminfo("MemTotal:  1000 kB\nMemFree: 1 kB\nMemAvailable:  400 kB\n"), (1_024_000, 409_600));
    }

    #[test]
    fn net_skips_loopback() {
        let t = "h1\nh2\n    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n  wlan0: 50 1 0 0 0 0 0 0 7 1 0 0 0 0 0 0\n";
        assert_eq!(net_bytes(t), (50, 7));
    }

    #[test]
    fn pid_stat_handles_odd_names() {
        let t = "42 (Web (Content)) S 7 0 0 0 0 0 0 0 0 0 30 12 0 0";
        assert_eq!(pid_stat(t), Some(("Web (Content)".into(), 7, 42)));
    }
}
