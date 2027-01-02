//! When work may begin by itself on this computer: not on battery, not while
//! the person is busy at it (if they ask for that), not while they said to
//! leave it. Only what starts by itself is held back; what the person starts
//! starts. Also what keeps the machine fit for it: disk, memory, old copies,
//! proxies that are gone.

#[cfg(unix)]
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Wait while the computer runs on battery.
    pub power_only: bool,
    /// Wait until nobody has touched it for this many minutes. Nought: do
    /// not wait.
    pub idle_minutes: u64,
    pub paused_until: Option<String>,
    /// `HH:MM`, for one message a day about what was done; empty: none.
    pub digest_at: String,
    pub digest_sent: String,
    /// Less free than this, in gigabytes, and nothing begins by itself.
    pub disk_gb: u64,
    /// `HH:MM`: nothing new begins by itself before the one or from the
    /// other on. Over midnight too. Empty: that end is open.
    pub from: String,
    pub until: String,
    /// Master daily switch: run one automatic round across all eligible projects each day.
    pub daily_round_enabled: bool,
    /// `HH:MM` local time when the daily round runs automatically.
    pub daily_round_at: String,
    /// `YYYY-MM-DD` local date when the daily round last ran automatically.
    pub daily_round_last: String,
    /// Max listed bugs packed into one batch per project during a round (1..=10).
    pub daily_round_batch: u64,
    /// Project IDs excluded from daily/master rounds.
    pub daily_exclude: Vec<String>,
    /// RFC3339 timestamp of the last completed manual or automatic master round.
    pub last_round_at: String,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            power_only: true,
            idle_minutes: 0,
            paused_until: None,
            digest_at: String::new(),
            digest_sent: String::new(),
            disk_gb: 5,
            from: String::new(),
            until: String::new(),
            daily_round_enabled: false,
            daily_round_at: "09:00".into(),
            daily_round_last: String::new(),
            daily_round_batch: 5,
            daily_exclude: Vec::new(),
            last_round_at: String::new(),
        }
    }
}

/// Some seconds old is good enough for everything asked here.
fn remembered<T: Clone + Send + 'static>(cell: &'static Mutex<Option<(Instant, T)>>, age: u64, ask: impl FnOnce() -> T) -> T {
    let mut kept = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, value)) = kept.as_ref() {
        if at.elapsed() < Duration::from_secs(age) {
            return value.clone();
        }
    }
    let value = ask();
    *kept = Some((Instant::now(), value.clone()));
    value
}

fn on_battery() -> bool {
    static KEPT: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    remembered(&KEPT, 30, || {
        #[cfg(windows)]
        {
            let mut status: winapi::um::winbase::SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
            unsafe { winapi::um::winbase::GetSystemPowerStatus(&mut status) != 0 && status.ACLineStatus == 0 }
        }
        #[cfg(target_os = "macos")]
        {
            Command::new("pmset").args(["-g", "batt"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("'Battery Power'"))
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let supplies: Vec<_> = std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().map(|e| e.path()).collect();
            let says = |file: &str, word: &str| supplies.iter().any(|p| std::fs::read_to_string(p.join(file)).is_ok_and(|t| t.trim() == word));
            says("status", "Discharging") && !says("online", "1")
        }
    })
}

/// Seconds since a key or the mouse was touched, where that can be told.
fn idle_seconds() -> Option<u64> {
    #[cfg(windows)]
    {
        use winapi::um::{sysinfoapi::GetTickCount, winuser::{GetLastInputInfo, LASTINPUTINFO}};
        let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        (unsafe { GetLastInputInfo(&mut last) } != 0).then(|| u64::from(unsafe { GetTickCount() }.wrapping_sub(last.dwTime)) / 1000)
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("ioreg").args(["-c", "IOHIDSystem", "-d", "4", "-r"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let nanos: u64 = text.lines().find(|l| l.contains("\"HIDIdleTime\""))?.rsplit('=').next()?.trim().parse().ok()?;
        Some(nanos / 1_000_000_000)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        None
    }
}

static FREE_GB_KEPT: Mutex<Option<(Instant, Option<u64>)>> = Mutex::new(None);

/// Clear cached free disk space after deleting worktrees or build caches.
pub(super) fn invalidate_free_gb() {
    if let Ok(mut kept) = FREE_GB_KEPT.lock() {
        *kept = None;
    }
}

/// Free space where the copies are, in gigabytes.
fn free_gb() -> Option<u64> {
    remembered(&FREE_GB_KEPT, 60, || {
        let dir = state("dev").ok()?;
        let dir = dir.ancestors().find(|d| d.exists())?.to_path_buf();
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
            let mut free: winapi::um::winnt::ULARGE_INTEGER = unsafe { std::mem::zeroed() };
            let told = unsafe { winapi::um::fileapi::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
            (told != 0).then(|| unsafe { *free.QuadPart() } >> 30)
        }
        #[cfg(unix)]
        {
            let out = Command::new("df").arg("-Pk").arg(&dir).output().ok()?;
            let kb: u64 = String::from_utf8_lossy(&out.stdout).lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
            Some(kb >> 20)
        }
    })
}

/// Less memory to be had than this, in bytes, and nothing begins by itself:
/// 2 GB, counted in 1024s as the disk is.
const LEAST_MEMORY: u64 = 2 << 30;

/// Memory programs can still have, in bytes, where that can be told.
fn free_memory() -> Option<u64> {
    static KEPT: Mutex<Option<(Instant, Option<u64>)>> = Mutex::new(None);
    remembered(&KEPT, 30, || {
        #[cfg(windows)]
        {
            use winapi::um::sysinfoapi::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
            let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
            status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullAvailPhys)
        }
        #[cfg(target_os = "macos")]
        {
            let out = Command::new("vm_stat").output().ok()?;
            from_vm_stat(&String::from_utf8_lossy(&out.stdout))
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            from_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
        }
    })
}

/// Bytes to be had, as macOS tells it: what is free and what it gives back
/// when asked, which are cached files and what programs marked purgeable.
/// Those two share no page: file-backed counts the pages of objects that are
/// not `internal` (`vm_page_pageable_external_count` in XNU), and only
/// anonymous memory, which is `internal`, is ever made purgeable.
/// Not the inactive pages: they overlap with both, and would count twice.
/// The speculative ones are cached files too.
#[cfg(any(test, target_os = "macos"))]
fn from_vm_stat(text: &str) -> Option<u64> {
    let page: u64 = text.split_once("page size of ")?.1.split_whitespace().next()?.parse().ok()?;
    let pages = |name: &str| text.lines().find_map(|l| l.trim_start().strip_prefix(name)?.trim().trim_end_matches('.').parse::<u64>().ok());
    Some((pages("Pages free:")? + pages("File-backed pages:")? + pages("Pages purgeable:")?) * page)
}

/// Bytes to be had, as Linux tells it.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn from_meminfo(text: &str) -> Option<u64> {
    let kb: u64 = text.lines().find_map(|l| l.trim_start().strip_prefix("MemAvailable:"))?.split_whitespace().next()?.parse().ok()?;
    Some(kb << 10)
}

pub(super) fn paused(rules: &Rules) -> bool {
    rules.paused_until.as_deref().and_then(time).is_some_and(|t| t.to_utc() > chrono::Utc::now())
}

/// Whether new work may begin at this time of day.
fn within(from: &str, until: &str, now: chrono::NaiveTime) -> bool {
    let at = |t: &str| chrono::NaiveTime::parse_from_str(t, "%H:%M").ok();
    match (at(from), at(until)) {
        (Some(from), Some(until)) if from < until => from <= now && now < until,
        (Some(from), Some(until)) if from > until => now >= from || now < until,
        (Some(from), None) => now >= from,
        (None, Some(until)) => now < until,
        _ => true,
    }
}

/// The hours are for new work: what is begun is finished.
pub(super) fn keeps_back(why: &str, item: &Item) -> bool {
    why != "hours" || item.worktree.is_empty()
}

/// Why nothing begins by itself just now.
pub(super) fn waits(rules: &Rules) -> Option<&'static str> {
    waits_with(rules, free_memory())
}

fn waits_with(rules: &Rules, memory: Option<u64>) -> Option<&'static str> {
    if paused(rules) {
        Some("paused")
    } else if rules.disk_gb > 0 && free_gb().is_some_and(|gb| gb < rules.disk_gb) {
        Some("disk")
    } else if memory.is_some_and(|bytes| bytes < LEAST_MEMORY) {
        Some("memory")
    } else if rules.power_only && on_battery() {
        Some("battery")
    } else if rules.idle_minutes > 0 && idle_seconds().is_some_and(|s| s < rules.idle_minutes * 60) {
        Some("in_use")
    } else if !within(&rules.from, &rules.until, chrono::Local::now().time()) {
        // Last: the others hold back more.
        Some("hours")
    } else {
        None
    }
}

/// The next eight in the morning: after midnight that is the same day's.
fn next_morning(now: chrono::NaiveDateTime) -> chrono::NaiveDateTime {
    let eight = chrono::NaiveTime::from_hms_opt(8, 0, 0).expect("a time of day");
    let day = if now.time() < eight { now.date() } else { now.date() + chrono::Duration::days(1) };
    day.and_time(eight)
}

/// `2h`, `tomorrow` (the next morning), or nothing to go on.
pub(super) fn pause(body: &Value) -> Result<()> {
    let until = match body.get("for").and_then(Value::as_str).unwrap_or("") {
        "" => None,
        "2h" => Some(chrono::Utc::now() + chrono::Duration::hours(2)),
        "tomorrow" => {
            let morning = next_morning(chrono::Local::now().naive_local());
            Some(morning.and_local_timezone(chrono::Local).earliest().context("no such time")?.to_utc())
        }
        other => bail!("for how long? {other}"),
    };
    change(|b| {
        b.worker.paused_until = until.map(|t| t.to_rfc3339());
        Ok(())
    })
}

pub(super) fn set(body: &Value) -> Result<()> {
    change(|b| {
        let mut rules = b.worker.clone();
        if let Some(on) = body.get("power_only").and_then(Value::as_bool) {
            rules.power_only = on;
        }
        if let Some(n) = body.get("idle_minutes").and_then(Value::as_u64) {
            rules.idle_minutes = n.min(240);
        }
        if let Some(n) = body.get("disk_gb").and_then(Value::as_u64) {
            rules.disk_gb = n.min(500);
        }
        for (key, to) in [
            ("digest_at", &mut rules.digest_at),
            ("from", &mut rules.from),
            ("until", &mut rules.until),
            ("daily_round_at", &mut rules.daily_round_at),
        ] {
            if let Some(at) = body.get(key).and_then(Value::as_str) {
                if !at.is_empty() && chrono::NaiveTime::parse_from_str(at, "%H:%M").is_err() {
                    bail!("not a time: {at}");
                }
                *to = at.into();
            }
        }
        if let Some(on) = body.get("daily_round_enabled").and_then(Value::as_bool) {
            rules.daily_round_enabled = on;
        }
        if let Some(n) = body.get("daily_round_batch").and_then(Value::as_u64) {
            rules.daily_round_batch = n.clamp(1, 10);
        }
        if let Some(arr) = body.get("daily_exclude").and_then(Value::as_array) {
            rules.daily_exclude = arr.iter().filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)).collect();
        }
        b.worker = rules;
        Ok(())
    })
}

/// Whether the master daily round should fire automatically at `local`.
pub(super) fn daily_round_due(rules: &Rules, local: chrono::DateTime<chrono::Local>) -> bool {
    if !rules.daily_round_enabled {
        return false;
    }
    let Ok(at) = chrono::NaiveTime::parse_from_str(&rules.daily_round_at, "%H:%M") else {
        return false;
    };
    let today = local.date_naive().to_string();
    rules.daily_round_last != today && local.time() >= at
}

/// Settings that point at a proxy on this computer which no longer answers:
/// everything through them would fail, and it is not the network's fault.
pub(super) fn dead_proxies() -> Vec<String> {
    static KEPT: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
    remembered(&KEPT, 30, || {
        std::env::vars()
            .filter(|(name, _)| matches!(name.to_ascii_lowercase().as_str(), "http_proxy" | "https_proxy" | "all_proxy"))
            .filter(|(_, address)| dead(address))
            .map(|(name, _)| name)
            .collect()
    })
}

fn dead(address: &str) -> bool {
    let whole = if address.contains("://") { address.to_string() } else { format!("http://{address}") };
    let Ok(url) = url::Url::parse(&whole) else { return false };
    if !matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")) {
        return false;
    }
    let Some(port) = url.port_or_known_default() else { return false };
    let at = std::net::SocketAddr::from((if url.host_str() == Some("[::1]") { std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST) } else { std::net::Ipv4Addr::LOCALHOST.into() }, port));
    std::net::TcpStream::connect_timeout(&at, Duration::from_millis(400)).is_err()
}

// ---- room on the disk -----------------------------------------------------

/// Staging batches larger than this are unlinked on a background thread so
/// `POST /api/dev/clean` never blocks HTTP clients for tens of seconds.
const ASYNC_DELETE_BYTES: u64 = 16 * 1024 * 1024;

fn size(dir: &Path) -> u64 {
    size_excluding(dir, &[])
}

fn size_excluding(dir: &Path, skip: &[PathBuf]) -> u64 {
    let mut all = 0;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if skip.iter().any(|s| s == &path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        all += if meta.is_dir() && !entry.file_type().is_ok_and(|t| t.is_symlink()) {
            size_excluding(&path, skip)
        } else {
            meta.len()
        };
    }
    all
}

/// Remove leftover background-delete batches from `dev/trash` older than 10 minutes
/// (for example if the process exited before a previous background unlink finished).
fn sweep_old_trash(trash_root: &Path) {
    let Ok(entries) = std::fs::read_dir(trash_root) else { return };
    let cutoff = std::time::SystemTime::now().checked_sub(Duration::from_secs(10 * 60));
    for entry in entries.flatten() {
        let path = entry.path();
        let old = cutoff.is_none_or(|c| entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < c));
        if old {
            let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        }
    }
}

/// A copy nobody needs: its work ended, and all of it is on GitHub.
fn unneeded(item: &Item) -> bool {
    let age = time(&item.updated_at).map(|t| chrono::Utc::now() - t.to_utc());
    let old = match item.status.as_str() {
        "dismissed" => age.is_some_and(|d| d > chrono::Duration::minutes(5)),
        "done" => age.is_some_and(|d| d > chrono::Duration::hours(12)),
        _ => false,
    };
    !item.worktree.is_empty() && old && Path::new(&item.worktree).is_dir()
}

/// What cargo built in a copy: a folder git ignores, with cargo's own mark
/// in it. Gigabytes each, and made again when needed.
fn built(copy: &Path) -> Vec<PathBuf> {
    let listed = git(copy, &["ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z"]).unwrap_or_default();
    listed
        .split('\0')
        .filter_map(|f| f.strip_suffix('/'))
        .map(|f| copy.join(f))
        .filter(|dir| std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !m.is_symlink()))
        .filter(|dir| guard::made_by_cargo(dir))
        .collect()
}

/// Is the item's copy one of ours? The file may say anything.
fn our_copy(item: &Item) -> Option<&Path> {
    let dir = Path::new(&item.worktree);
    (!item.worktree.is_empty() && dir.is_dir() && state("dev/w").is_ok_and(|root| dir.parent() == Some(root.as_path()))).then_some(dir)
}

/// Nobody works on it, and it does not go on in a moment.
fn rests(book: &Book, item: &Item) -> bool {
    let quiet = time(&item.updated_at).is_none_or(|t| chrono::Utc::now() - t.to_utc() > chrono::Duration::hours(2));
    match item.status.as_str() {
        "pr" | "done" | "dismissed" => true,
        // The person may be about to say something to it.
        "held" | "failed" | "branch" | "talking" => quiet && tries_again(book, item).is_none() && !alone::will_go_on(book, item),
        _ => false,
    }
}

/// Take away what was built in a copy, staging into `aside`. Moved aside first,
/// in one go: one that is in use stays whole, and work that begins meanwhile
/// finds nothing half gone. Returns exact bytes moved aside (counted once).
fn drop_builds_into(item: &Item, aside: &Path) -> Result<u64> {
    let Some(copy) = our_copy(item) else { return Ok(0) };
    let dirs = built(copy);
    if dirs.is_empty() {
        return Ok(0);
    }
    std::fs::create_dir_all(aside)?;
    let mut freed = 0u64;
    for dir in dirs {
        let bytes = size(&dir);
        if let Err(e) = std::fs::rename(&dir, aside.join(uuid::Uuid::new_v4().simple().to_string())) {
            log::info!("dev work: {} is in use and stays: {e}", dir.display());
        } else {
            freed = freed.saturating_add(bytes);
        }
    }
    Ok(freed)
}

fn drop_builds(item: &Item) -> Result<u64> {
    drop_builds_into(item, &state("dev/cache")?)
}

/// Automatically reclaim resting worktree build caches when disk drops below `disk_gb`.
/// Rate-limited to at most once every 15 minutes so it never thrashes disk I/O.
pub(super) fn auto_reclaim_if_low(book: &Book) {
    static LAST_RECLAIM: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let last = LAST_RECLAIM.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(15 * 60)) {
            return;
        }
    }
    let item_ids: Vec<String> = book
        .items
        .iter()
        .filter(|i| !i.worktree.is_empty() && !matches!(i.status.as_str(), "working" | "checking"))
        .map(|i| i.id.clone())
        .collect();
    let cache_dir = state("dev/cache").ok();
    let trash_dir = state("dev/trash").ok();
    let started = in_background("room".into(), move || {
        let mut freed = 0u64;
        if let Some(dir) = cache_dir.as_ref().filter(|d| d.exists()) {
            freed = freed.saturating_add(size(dir));
            let _ = std::fs::remove_dir_all(dir);
        }
        for id in &item_ids {
            let Ok(fresh) = read() else { break };
            let Ok(item) = fresh.item(id) else { continue };
            if matches!(item.status.as_str(), "working" | "checking") {
                continue;
            }
            if let Ok(n) = drop_builds(item) {
                freed = freed.saturating_add(n);
            }
        }
        if let Some(dir) = cache_dir.as_ref().filter(|d| d.exists()) {
            let _ = std::fs::remove_dir_all(dir);
        }
        if let Some(trash) = trash_dir.as_ref() {
            sweep_old_trash(trash);
        }
        invalidate_free_gb();
        if freed > 0 {
            log::info!("dev work: auto-reclaimed {} MB of resting build caches on low disk", freed / (1024 * 1024));
        }
    });
    if started {
        *LAST_RECLAIM.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// Give back the room of what rests: what was built there, and the whole
/// copy once it is unneeded and holds nothing that is not on record. Each
/// one is looked at once, until it changes.
pub(super) fn tidy_up(book: &Book) {
    static SEEN: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);
    let due: Vec<Item> = {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let first = seen.is_none();
        let seen = seen.get_or_insert_with(Default::default);
        let due: Vec<Item> = book
            .items
            .iter()
            .filter(|i| !i.worktree.is_empty() && rests(book, i) && seen.insert(format!("{} {} {}", i.id, i.updated_at, unneeded(i))))
            .cloned()
            .collect();
        if due.is_empty() && !first {
            return;
        }
        due
    };
    let trash_dir = state("dev/trash").ok();
    in_background("room".into(), move || {
        for item in &due {
            if let Err(e) = tidy_one(&item.id) {
                log::warn!("dev work: giving back the room of {}: {e:#}", item.id);
            }
        }
        // What was moved there, and the store all copies built into before 0.1.31.
        if let Some(dir) = state("dev/cache").ok().filter(|d| d.exists()) {
            if let Err(e) = std::fs::remove_dir_all(&dir) {
                log::warn!("dev work: {} was not cleared: {e}", dir.display());
            }
        }
        if let Some(trash) = trash_dir.as_ref() {
            sweep_old_trash(trash);
        }
        invalidate_free_gb();
    });
}

fn tidy_one(id: &str) -> Result<()> {
    // It may have been taken up again since.
    let book = read()?;
    let item = book.item(id)?;
    if !rests(&book, item) {
        return Ok(());
    }
    drop_builds(item)?;
    let kept = our_copy(item).is_some_and(|dir| git(dir, &["status", "--porcelain"]).is_ok_and(|s| s.is_empty()));
    if item.status == "done" && unneeded(item) && kept {
        clear_worktree(book.project(&item.project).ok(), item);
        update_item(id, |i| i.worktree.clear())?;
    }
    Ok(())
}

/// What the work takes up. Counting takes a while: asked for, not shown by
/// itself.
pub(super) fn room() -> Result<Value> {
    let book = read()?;
    let root = state("dev")?;
    let mut builds = size(&root.join("cache"));
    let mut copies = Vec::new();
    for i in book.items.iter().filter(|i| !i.worktree.is_empty() && Path::new(&i.worktree).is_dir()) {
        let copy = Path::new(&i.worktree);
        let made_dirs = built(copy);
        let made: u64 = made_dirs.iter().map(|d| size(d)).sum();
        builds += made;
        let copy_bytes = size_excluding(copy, &made_dirs);
        copies.push(json!({"item": i.id, "title": i.title, "status": i.status, "bytes": copy_bytes, "unneeded": unneeded(i)}));
    }
    Ok(json!({"free_gb": free_gb(), "copies": copies, "cache_bytes": builds, "records_bytes": size(&root.join("runs"))}))
}

/// Remove the copies nobody needs and, when asked, what builds can make
/// again. Active (`working`/`checking`) worktrees are skipped cleanly so a
/// user can free gigabytes of resting build cache even while another task runs.
/// Large build directories are moved aside in O(1) and unlinked asynchronously
/// so the HTTP endpoint never blocks or times out.
pub(super) fn clean(cache: bool) -> Result<Value> {
    clean_inner(cache, ASYNC_DELETE_BYTES)
}

fn clean_inner(cache: bool, async_threshold: u64) -> Result<Value> {
    let book = read()?;
    let trash_root = state("dev/trash")?;
    let batch_dir = trash_root.join(uuid::Uuid::new_v4().simple().to_string());
    let mut gone = 0usize;
    let mut freed = 0u64;
    let mut staged_bytes = 0u64;
    let mut cleared_ids = std::collections::HashSet::new();

    for item in book.items.iter().filter(|i| {
        !i.worktree.is_empty()
            && Path::new(&i.worktree).is_dir()
            && (unneeded(i)
                || (cache
                    && matches!(i.status.as_str(), "done" | "dismissed")
                    && our_copy(i).is_some_and(|dir| git(dir, &["status", "--porcelain"]).is_ok_and(|s| s.is_empty()))))
    }) {
        // Move Cargo build artifacts aside first so `git worktree remove` does not block unlinking GBs.
        let moved = drop_builds_into(item, &batch_dir)?;
        freed = freed.saturating_add(moved);
        staged_bytes = staged_bytes.saturating_add(moved);
        freed = freed.saturating_add(size(Path::new(&item.worktree)));
        clear_worktree(book.project(&item.project).ok(), item);
        update_item(&item.id, |i| i.worktree.clear())?;
        cleared_ids.insert(item.id.clone());
        gone += 1;
    }

    if cache {
        // Stage any pre-existing `dev/cache` once (before moving new builds) so nothing is double-counted.
        let legacy = state("dev/cache")?;
        if legacy.exists() {
            let bytes = size(&legacy);
            std::fs::create_dir_all(&batch_dir)?;
            if std::fs::rename(&legacy, batch_dir.join("legacy-cache")).is_ok() {
                freed = freed.saturating_add(bytes);
                staged_bytes = staged_bytes.saturating_add(bytes);
            } else {
                std::fs::remove_dir_all(&legacy)?;
                freed = freed.saturating_add(bytes);
            }
        }
        for item in book
            .items
            .iter()
            .filter(|i| !cleared_ids.contains(&i.id) && !matches!(i.status.as_str(), "working" | "checking"))
        {
            let moved = drop_builds_into(item, &batch_dir)?;
            freed = freed.saturating_add(moved);
            staged_bytes = staged_bytes.saturating_add(moved);
        }
    }

    let mut reclaiming = false;
    if batch_dir.exists() {
        if staged_bytes >= async_threshold {
            reclaiming = true;
            let to_delete = batch_dir.clone();
            let mb = staged_bytes / (1024 * 1024);
            let _ = std::thread::Builder::new().name("dev-work-trash".into()).spawn(move || {
                if let Err(e) = std::fs::remove_dir_all(&to_delete) {
                    log::warn!("dev work: background cache delete {} failed: {e}", to_delete.display());
                } else {
                    log::info!("dev work: background cache delete freed ~{mb} MB");
                }
                invalidate_free_gb();
            });
        } else {
            let _ = std::fs::remove_dir_all(&batch_dir);
        }
    }

    invalidate_free_gb();
    Ok(json!({
        "removed": gone,
        "freed_bytes": freed,
        "free_gb": free_gb(),
        "reclaiming": reclaiming,
    }))
}

// ---- what was done --------------------------------------------------------

/// The last day in numbers, and what waits for the person: not what goes on
/// by itself, at its time or in a moment.
pub(super) fn digest(book: &Book) -> Value {
    let since = chrono::Utc::now() - chrono::Duration::hours(24);
    let lately = |i: &&Item| time(&i.updated_at).is_some_and(|t| t.to_utc() > since);
    let count = |states: &[&str]| book.items.iter().filter(lately).filter(|i| states.contains(&i.status.as_str())).count();
    // One whose time has just come is being sent out: it does not wait either.
    let waits = |i: &&Item| tries_again(book, i).is_none() && !alone::will_go_on(book, i);
    json!({
        "done": count(&["done"]),
        "pulls": count(&["pr", "branch"]),
        // However long ago: it waits until the person has looked.
        "held": book.items.iter().filter(|i| i.status == "held" && !design::drawing(i)).filter(waits).count(),
        "failed": book.items.iter().filter(lately).filter(|i| i.status == "failed").filter(waits).count(),
        "tokens": ledger::view(None)["today"],
    })
}

/// Once a day, at the time the person set, if there is anything to say.
pub(super) fn tell_digest(book: &Book) -> Result<()> {
    let rules = &book.worker;
    let Ok(at) = chrono::NaiveTime::parse_from_str(&rules.digest_at, "%H:%M") else { return Ok(()) };
    let local = chrono::Local::now();
    let today = local.date_naive().to_string();
    if rules.digest_sent == today || local.time() < at {
        return Ok(());
    }
    change(|b| {
        b.worker.digest_sent = today;
        Ok(())
    })?;
    let told = digest(book);
    let n = |k: &str| told[k].as_u64().unwrap_or(0);
    if n("done") + n("pulls") + n("held") + n("failed") > 0 {
        super::super::push::digest(n("done"), n("pulls"), n("held") + n("failed"));
    }
    Ok(())
}

// ---- the person's own workbench -------------------------------------------

fn benches() -> std::sync::MutexGuard<'static, terminals::Terminals> {
    static OPEN: OnceLock<Mutex<terminals::Terminals>> = OnceLock::new();
    OPEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Start the project's development server in a terminal of its own, in the
/// person's folder, where it stays until they stop it.
pub(super) fn serve(handler: &McpHandler, id: &str, on: bool) -> Result<Value> {
    let project = read()?.project(id)?.clone();
    let mut open = benches();
    if !open.close(handler, id) {
        // It still runs: a second one beside it would find its port taken.
        bail!("still_open");
    }
    if !on {
        return Ok(json!({"session": null}));
    }
    if project.serve.is_empty() {
        bail!("no_serve");
    }
    let made = console_tasks::terminal_create(handler, Some(&project.path), 120, 32)?;
    let session = match &made["session_id"] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    console_tasks::terminal_input(handler, &session, &format!("{}\r", project.serve))?;
    open.started(id, &session);
    Ok(json!({"session": session}))
}

/// The project goes, and its development server with it.
pub(super) fn close(handler: &McpHandler, id: &str) {
    benches().close(handler, id);
}

/// Those that did not close when they were to.
pub(super) fn close_again(handler: &McpHandler) {
    benches().try_again(handler);
}

pub(super) fn bench_of(handler: &McpHandler, id: &str) -> Option<String> {
    benches().of(handler, id)
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::*;

    #[test]
    fn it_waits_while_told_to_and_goes_on_after() {
        let (_env, _dir) = isolated();
        let free = Rules { power_only: false, disk_gb: 0, ..Rules::default() };
        // Not asked of this computer: it may be short of memory just now.
        let waits = |rules: &Rules| waits_with(rules, None);
        assert_eq!(waits(&free), None);
        pause(&json!({"for": "2h"})).unwrap();
        let rules = Rules { paused_until: read().unwrap().worker.paused_until, ..free.clone() };
        assert_eq!(waits(&rules), Some("paused"));
        assert_eq!(waits(&Rules { paused_until: Some("2020-01-01T00:00:00Z".into()), ..free.clone() }), None);
        pause(&json!({"for": "tomorrow"})).unwrap();
        pause(&json!({})).unwrap();
        assert_eq!(read().unwrap().worker.paused_until, None);
        assert!(pause(&json!({"for": "ever"})).is_err());
        assert_eq!(waits(&Rules { disk_gb: 10_000_000, ..free }), Some("disk"));
        assert!(set(&json!({"digest_at": "25:00"})).is_err());
        assert!(set(&json!({"until": "8"})).is_err());
        set(&json!({"from": "22:00", "until": "07:30"})).unwrap();
        assert_eq!(read().unwrap().worker.until, "07:30");

        // Master daily round switch validation and schedule check.
        assert!(set(&json!({"daily_round_at": "99:99"})).is_err());
        set(&json!({
            "daily_round_enabled": true,
            "daily_round_at": "08:30",
            "daily_round_batch": 6,
            "daily_exclude": ["p1", "p2"]
        }))
        .unwrap();
        let w = read().unwrap().worker;
        assert!(w.daily_round_enabled);
        assert_eq!(w.daily_round_at, "08:30");
        assert_eq!(w.daily_round_batch, 6);
        assert_eq!(w.daily_exclude, ["p1", "p2"]);
        let now_local = chrono::Local::now();
        let past = (now_local.time() - chrono::Duration::minutes(1)).format("%H:%M").to_string();
        let mut due_rules = w.clone();
        due_rules.daily_round_at = past;
        due_rules.daily_round_last = String::new();
        if now_local.time() >= chrono::NaiveTime::from_hms_opt(0, 1, 0).unwrap() {
            assert!(daily_round_due(&due_rules, now_local));
            due_rules.daily_round_last = now_local.date_naive().to_string();
            assert!(!daily_round_due(&due_rules, now_local));
        }
    }

    #[test]
    fn until_morning_is_the_next_eight_o_clock() {
        let at = |t: &str| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S").unwrap();
        for (now, until) in [
            ("2026-12-30 00:00:00", "2026-12-30 08:00:00"),
            ("2026-12-30 00:30:00", "2026-12-30 08:00:00"),
            ("2026-12-30 07:59:59", "2026-12-30 08:00:00"),
            ("2026-12-30 08:00:00", "2026-12-31 08:00:00"),
            ("2026-12-30 14:00:00", "2026-12-31 08:00:00"),
            ("2026-12-31 23:59:59", "2027-01-01 08:00:00"),
        ] {
            assert_eq!(next_morning(at(now)), at(until), "asked at {now}");
        }
    }

    #[test]
    fn what_was_built_goes_when_the_work_rests_and_nothing_else_does() {
        use super::super::tests::{repositories, with_copy};
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        let project = add_project(&json!({"path": mine.display().to_string()})).unwrap();
        let item = with_copy(&project);
        let copy = PathBuf::from(&item.worktree);
        std::fs::write(copy.join(".gitignore"), "target/\nout/\nnode_modules/\n").unwrap();
        for (dir, tag) in [("app/target", "Signature: x\n# This file is a cache directory tag created by cargo.\n"), ("out", ""), ("node_modules", ""), ("kept", "created by cargo")] {
            std::fs::create_dir_all(copy.join(dir)).unwrap();
            std::fs::write(copy.join(dir).join("made"), "x").unwrap();
            std::fs::write(copy.join(dir).join("CACHEDIR.TAG"), tag).unwrap();
        }
        let there = || ["app/target", "out", "node_modules", "kept"].map(|d| copy.join(d).join("made").exists());
        let set = |status: &str, hours: i64| {
            update_item(&item.id, |i| i.status = status.into()).unwrap();
            // After: saving sets the time.
            change(|b| {
                b.item_mut(&item.id)?.updated_at = (chrono::Utc::now() - chrono::Duration::hours(hours)).to_rfc3339();
                Ok(())
            })
            .unwrap();
            tidy_one(&item.id).unwrap();
        };
        for (status, hours) in [("working", 90), ("checking", 90), ("queued", 90), ("held", 1), ("talking", 1)] {
            set(status, hours);
            assert_eq!(there(), [true; 4], "{status}");
        }
        set("pr", 0);
        assert_eq!(there(), [false, true, true, true], "only what cargo made and git ignores");
        // Done days ago, but something in it is written down nowhere else.
        set("done", 90);
        assert!(copy.join("kept").exists());
        std::fs::remove_dir_all(copy.join("kept")).unwrap();
        std::fs::remove_file(copy.join(".gitignore")).unwrap();
        for dir in ["app", "out", "node_modules"] {
            std::fs::remove_dir_all(copy.join(dir)).unwrap();
        }
        set("done", 1);
        assert!(copy.is_dir(), "not yet");
        set("done", 90);
        assert!(!copy.exists() && read().unwrap().item(&item.id).unwrap().worktree.is_empty());
    }

    #[test]
    fn the_digest_leaves_out_what_goes_on_by_itself() {
        let (_env, _dir) = isolated();
        who::pretend(&["claude-code", "agy"]);
        let item = |status: &str, code: &str| Item {
            project: "p".into(),
            status: status.into(),
            updated_at: now(),
            by: "agy".into(),
            holds: if status == "held" { vec![note(code, "")] } else { vec![] },
            error: (status == "failed").then(|| note(code, "")),
            goal: Some(goal::Goal { fresh: true, state: "going".into(), ..Default::default() }),
            ..Item::default()
        };
        let mut book = Book { projects: vec![Project { id: "p".into(), mode: "go".into(), ..Project::default() }], ..Book::default() };
        book.google_accepted = true;
        let told = |book: &Book| {
            let d = digest(book);
            ["done", "pulls", "held", "failed"].map(|k| d[k].as_u64().unwrap())
        };
        book.items = vec![item("done", ""), item("pr", ""), item("branch", ""), item("held", "secret"), item("failed", "stopped")];
        assert_eq!(told(&book), [1, 2, 1, 1], "these wait for the person");
        // Another agent takes these over in a moment.
        book.items.extend([item("held", "test"), item("failed", "agent")]);
        assert!(book.items[5..].iter().all(|i| alone::will_go_on(&book, i)));
        assert_eq!(told(&book), [1, 2, 1, 1]);
        // Its time to try again is set, or has just come.
        let at = |minutes: i64| (chrono::Utc::now() + chrono::Duration::minutes(minutes)).to_rfc3339();
        book.items.extend([10, -1].map(|m| Item { not_before: at(m), ..item("failed", "stopped") }));
        assert_eq!(told(&book), [1, 2, 1, 1]);
        // Asked at each step, nothing is taken over; what has its time still is.
        book.projects[0].mode = "step".into();
        assert_eq!(told(&book), [1, 2, 2, 2]);
        // In this mode nothing is sent out again, whatever time was set before,
        // unless the schedule began it.
        book.projects[0].mode = "usual".into();
        assert_eq!(told(&book), [1, 2, 2, 4]);
        book.items[7].auto = true;
        assert_eq!(told(&book), [1, 2, 2, 3]);
        book.items[7].failures = 4;
        assert_eq!(told(&book), [1, 2, 2, 4], "not for ever");
        // Days later, only what still waits for the person is told.
        book.items.iter_mut().for_each(|i| i.updated_at = "2020-01-01T00:00:00Z".into());
        assert_eq!(told(&book), [0, 0, 2, 0]);
        who::pretend(&[]);
    }

    #[test]
    fn it_waits_while_short_of_memory() {
        let (_env, _dir) = isolated();
        let free = Rules { power_only: false, disk_gb: 0, ..Rules::default() };
        for short in [0, 1_999_999_999, 2_000_000_000, 2 * 1024 * 1024 * 1024 - 1] {
            assert_eq!(waits_with(&free, Some(short)), Some("memory"), "{short} bytes");
        }
        assert_eq!(waits_with(&free, Some(2 * 1024 * 1024 * 1024)), None);
        assert_eq!(waits_with(&free, None), None, "what cannot be told holds nothing back");
        let begun = Item { worktree: "w".into(), ..Item::default() };
        assert!(keeps_back("memory", &Item::default()) && keeps_back("memory", &begun));
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        assert!(free_memory().is_some());
    }

    #[test]
    fn memory_is_read_from_what_each_system_says() {
        let mac = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free:                               10000.\nPages active:                            500000.\nPages inactive:                           20000.\nPages speculative:                         1000.\nPages purgeable:                           3000.\nFile-backed pages:                        40000.\nAnonymous pages:                         481000.\n";
        assert_eq!(from_vm_stat(mac), Some(53_000 * 16_384), "free, cached files and purgeable, each once");
        assert_eq!(from_vm_stat("nothing of use"), None);
        let linux = "MemTotal:       16000000 kB\nMemFree:          500000 kB\nMemAvailable:    3000000 kB\n";
        assert_eq!(from_meminfo(linux), Some(3_000_000 * 1024));
        assert_eq!(from_meminfo("MemTotal: 16000000 kB\n"), None);
        let indented = |text: &str| text.replace('\n', "\n   ");
        assert_eq!(from_vm_stat(&indented(mac)), from_vm_stat(mac));
        assert_eq!(from_meminfo(&indented(linux)), from_meminfo(linux));
        // Lined up with spaces, as the kernel writes it, however long the number.
        let (_env, _dir) = isolated();
        let free = Rules { power_only: false, disk_gb: 0, ..Rules::default() };
        for (line, why) in [("MemAvailable:     812344 kB", Some("memory")), ("MemAvailable:   12345678 kB", None)] {
            let told = from_meminfo(&format!("MemTotal:       16303428 kB\nMemFree:          212340 kB\n{line}\nBuffers:           90112 kB\n"));
            assert!(told.is_some(), "{line}");
            assert_eq!(waits_with(&free, told), why, "{line}");
        }
    }

    #[test]
    fn new_work_begins_only_in_its_hours() {
        let at = |t: &str| chrono::NaiveTime::parse_from_str(t, "%H:%M").unwrap();
        for (from, until, now, may) in [
            ("22:00", "07:30", "23:00", true),
            ("22:00", "07:30", "07:29", true),
            ("22:00", "07:30", "07:30", false),
            ("09:00", "18:00", "08:59", false),
            ("09:00", "18:00", "09:00", true),
            ("", "23:00", "23:00", false),
            ("22:00", "", "21:00", false),
            ("", "", "03:00", true),
            ("08:00", "08:00", "03:00", true),
        ] {
            assert_eq!(within(from, until, at(now)), may, "{from}-{until} at {now}");
        }
        let begun = Item { worktree: "w".into(), ..Item::default() };
        assert!(keeps_back("hours", &Item::default()) && !keeps_back("hours", &begun) && keeps_back("battery", &begun));
    }

    #[test]
    fn a_proxy_that_is_gone_is_told_from_one_that_is_there() {
        let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = there.local_addr().unwrap().port();
        assert!(!dead(&format!("http://127.0.0.1:{port}")));
        drop(there);
        assert!(dead(&format!("127.0.0.1:{port}")));
        assert!(!dead("http://proxy.example.com:3128"), "somebody else's is not judged");
    }

    #[test]
    fn clean_cache_reclaims_resting_builds_while_skipping_working_items() {
        use super::super::tests::{repositories, with_copy};
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        let project = add_project(&json!({"path": mine.display().to_string()})).unwrap();
        let active = with_copy(&project);
        let resting = with_copy(&project);
        for item in [&active, &resting] {
            let copy = PathBuf::from(&item.worktree);
            std::fs::write(copy.join(".gitignore"), "target/\n").unwrap();
            std::fs::create_dir_all(copy.join("target")).unwrap();
            std::fs::write(copy.join("target/CACHEDIR.TAG"), "Signature: x\n# This file is a cache directory tag created by cargo.\n").unwrap();
            std::fs::write(copy.join("target/blob"), vec![b'a'; 4096]).unwrap();
        }
        update_item(&active.id, |i| i.status = "working".into()).unwrap();
        update_item(&resting.id, |i| i.status = "pr".into()).unwrap();

        // Verify room() separates cache_bytes from copy bytes without overlap.
        let before = room().unwrap();
        assert!(before["cache_bytes"].as_u64().unwrap_or(0) >= 8192, "{before}");
        for copy in before["copies"].as_array().unwrap() {
            assert!(copy["bytes"].as_u64().unwrap_or(u64::MAX) < 4096, "target/ must not be included in copy bytes: {copy}");
        }

        // Exact size check: must not double-count freed_bytes (< 8192 for one 4096B blob + tiny tag).
        let res = clean(true).unwrap();
        let freed = res["freed_bytes"].as_u64().unwrap_or(0);
        assert!((4096..8192).contains(&freed), "freed_bytes should be counted once: {res}");
        assert_eq!(res["reclaiming"], json!(false), "{res}");
        assert!(PathBuf::from(&active.worktree).join("target/blob").exists(), "active worktree target stays intact");
        assert!(!PathBuf::from(&resting.worktree).join("target/blob").exists(), "resting PR target reclaimed");
    }

    #[test]
    fn clean_large_cache_stages_and_unlinks_in_background() {
        use super::super::tests::{repositories, with_copy};
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        let project = add_project(&json!({"path": mine.display().to_string()})).unwrap();
        let resting = with_copy(&project);
        let copy = PathBuf::from(&resting.worktree);
        std::fs::write(copy.join(".gitignore"), "target/\n").unwrap();
        std::fs::create_dir_all(copy.join("target")).unwrap();
        std::fs::write(copy.join("target/CACHEDIR.TAG"), "Signature: x\n# This file is a cache directory tag created by cargo.\n").unwrap();
        std::fs::write(copy.join("target/blob"), vec![b'b'; 8192]).unwrap();
        update_item(&resting.id, |i| i.status = "pr".into()).unwrap();

        let res = clean_inner(true, 4096).unwrap();
        let freed = res["freed_bytes"].as_u64().unwrap_or(0);
        assert!((8192..16384).contains(&freed), "freed_bytes counted once: {res}");
        assert_eq!(res["reclaiming"], json!(true), "{res}");
        // Detached from worktree immediately before background unlink completes.
        assert!(!copy.join("target/blob").exists(), "target detached in O(1)");
        // Wait briefly for background thread to unlink the tiny 8KB batch before TempDir drops.
        let trash = state("dev/trash").unwrap();
        for _ in 0..50 {
            if std::fs::read_dir(&trash).map_or(true, |mut d| d.next().is_none()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(std::fs::read_dir(&trash).map_or(true, |mut d| d.next().is_none()), "background thread cleared trash batch");
    }
}
