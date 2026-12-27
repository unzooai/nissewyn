//! What is going on with a piece of work this very moment: which check runs,
//! since when, and what it has printed so far. Kept in memory only; the
//! record of a finished run is in `trace`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};

use super::{goal, now, tail, Item};

/// Read from the end of each output file.
const SHOWN: u64 = 12_000;

#[derive(Clone, Default)]
struct Stage {
    /// test | gate | step | review | verify | commit | push
    what: &'static str,
    name: String,
    command: String,
    started_at: String,
    files: Vec<PathBuf>,
}

#[derive(Default)]
struct Watched {
    running: Option<Stage>,
    /// The last command that failed, until one passes or the work moves on.
    failed: Option<Value>,
}

fn all() -> std::sync::MutexGuard<'static, HashMap<String, Watched>> {
    static ALL: OnceLock<Mutex<HashMap<String, Watched>>> = OnceLock::new();
    ALL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

thread_local! {
    /// The item whose command this thread is running.
    static WATCHING: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Whatever way the stage ends, it is over.
struct Over(String);

impl Drop for Over {
    fn drop(&mut self) {
        WATCHING.with(|w| w.borrow_mut().take());
        if let Some(watched) = all().get_mut(&self.0) {
            watched.running = None;
        }
    }
}

/// Do `f` as a stage of the item: people can see that it runs, and what the
/// commands it starts print.
pub(super) fn during<T>(item: &str, what: &'static str, name: &str, command: &str, f: impl FnOnce() -> T) -> T {
    let stage = Stage { what, name: name.into(), command: command.into(), started_at: now(), files: vec![] };
    all().entry(item.into()).or_default().running = Some(stage);
    WATCHING.with(|w| *w.borrow_mut() = Some(item.into()));
    let _over = Over(item.into());
    f()
}

/// A command of this thread writes here.
pub(super) fn writes_to(out: &Path, err: &Path) {
    WATCHING.with(|w| {
        if let Some(item) = w.borrow().as_ref() {
            if let Some(stage) = all().get_mut(item).and_then(|x| x.running.as_mut()) {
                stage.files = vec![out.into(), err.into()];
            }
        }
    });
}

/// How a command ended.
pub(super) fn ended(item: &str, what: &str, name: &str, command: &str, ok: bool, output: &str) {
    let mut all = all();
    let watched = all.entry(item.into()).or_default();
    if !ok {
        watched.failed = Some(json!({"what": what, "name": name, "command": command, "text": plain(output), "at": now()}));
    } else if watched.failed.as_ref().is_some_and(|f| f["command"] == command) {
        watched.failed = None;
    }
}

/// The checks begin again, on something new.
pub(super) fn fresh(item: &str) {
    if let Some(watched) = all().get_mut(item) {
        watched.failed = None;
    }
}

pub(super) fn forget(item: &str) {
    all().remove(item);
}

fn end_of(path: &Path) -> Option<(std::time::SystemTime, String)> {
    let mut file = std::fs::File::open(path).ok()?;
    let about = file.metadata().ok()?;
    file.seek(SeekFrom::Start(about.len().saturating_sub(SHOWN))).ok()?;
    let mut bytes = Vec::new();
    file.take(SHOWN).read_to_end(&mut bytes).ok()?;
    Some((about.modified().ok()?, String::from_utf8_lossy(&bytes).into_owned()))
}

/// Without colours and cursor movements; of a line drawn over again and
/// again, the last.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            c if c == '\n' || c == '\t' || c == '\r' || !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out.split('\n').map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or("")).collect::<Vec<_>>().join("\n")
}

/// The short of it, for the list: no output.
pub(super) fn brief(item: &Item) -> Value {
    let running = all().get(&item.id).and_then(|w| w.running.clone());
    let stage = match running {
        Some(s) => json!({"what": s.what, "name": s.name, "command": s.command, "started_at": s.started_at}),
        None => Value::Null,
    };
    let (step, steps) = match item.goal.as_ref() {
        Some(g) if g.state == "going" => (g.at + 1, g.steps.len()),
        _ => (0, 0),
    };
    json!({
        "stage": stage,
        "step": step,
        "steps": steps,
        "step_title": item.goal.as_ref().filter(|_| step > 0).and_then(goal::Goal::current).map(|s| s.title.clone()),
        "planning": item.goal.as_ref().is_some_and(|g| g.state == "planning"),
        "repairs": if item.repairs == super::check::BY_CODE { 0 } else { item.repairs },
    })
}

/// All of it, for whoever has it open.
pub(super) fn view(item: &Item) -> Value {
    let mut v = brief(item);
    let (files, failed) = match all().get(&item.id) {
        Some(w) => (w.running.as_ref().map(|s| s.files.clone()).unwrap_or_default(), w.failed.clone()),
        None => Default::default(),
    };
    let mut parts: Vec<_> = files.iter().filter_map(|p| end_of(p)).filter(|(_, t)| !t.trim().is_empty()).collect();
    // The one written to last goes last: that is where things happen.
    parts.sort_by_key(|(at, _)| *at);
    let text = parts.iter().map(|(_, t)| plain(t).trim().to_string()).collect::<Vec<_>>().join("\n");
    v["text"] = json!(tail(&text, SHOWN as usize));
    v["failed"] = json!(failed);
    v
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::super::{exec, shell};
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn what_a_check_prints_is_seen_while_it_runs_and_is_gone_after() {
        let (_env, _dir) = isolated();
        let item = Item { id: "live1".into(), ..Item::default() };
        let words = if cfg!(windows) { "echo first&& ping -n 4 127.0.0.1 >nul&& echo second" } else { "echo first; sleep 3; echo second" };
        let id = item.id.clone();
        let run = std::thread::spawn(move || during(&id, "test", "", words, || exec(shell(words), Duration::from_secs(30)).unwrap().out));
        let started = Instant::now();
        let seen = loop {
            let v = view(&item);
            if v["text"].as_str().unwrap().contains("first") {
                break v;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "{v}");
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(!seen["text"].as_str().unwrap().contains("second"), "seen before it ended");
        assert_eq!((seen["stage"]["what"].as_str(), seen["stage"]["command"].as_str()), (Some("test"), Some(words)));
        assert!(run.join().unwrap().contains("second"));
        let after = view(&item);
        assert!(after["stage"].is_null() && after["text"] == "");
    }

    #[test]
    fn a_failure_stays_until_the_same_command_passes_and_a_panic_ends_the_stage() {
        let item = Item { id: "live2".into(), ..Item::default() };
        ended(&item.id, "test", "", "t", false, "\u{1b}[31mboom\u{1b}[0m\r\n10%\r20%\n");
        ended(&item.id, "gate", "lint", "l", true, "");
        assert_eq!(view(&item)["failed"]["text"], "boom\n20%\n");
        ended(&item.id, "test", "", "t", true, "");
        assert!(view(&item)["failed"].is_null());
        let _ = std::panic::catch_unwind(|| during("live2", "test", "", "t", || panic!("on purpose")));
        assert!(view(&item)["stage"].is_null());
    }
}
