//! Where a piece of work stops although it is not finished: it has had its
//! time, or the change has grown too large. And what the person is told then:
//! what was tried, what is in the way, and the one thing to decide.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::*;

/// More lines than this, added and removed, is held unless the project says
/// otherwise.
const MANY_LINES: usize = 1_500;
/// Minutes an agent may be at one item, or at one step of a goal.
const MINUTES: u64 = 120;

/// How large a change may be. Nought lines: no limit.
#[derive(Clone, Copy, Debug)]
pub(super) struct Size {
    pub files: usize,
    pub lines: usize,
}

impl Size {
    pub(super) fn of(project: &Project) -> Self {
        Self { files: project.most_files.unwrap_or(MANY_FILES), lines: project.most_lines.unwrap_or(MANY_LINES) }
    }

    /// The change of a goal is looked at from its beginning, so each step
    /// adds what one piece of work may have.
    pub(super) fn so_far(project: &Project, item: &Item) -> Self {
        // Software that begins from nothing is all new lines.
        let steps = item.goal.as_ref().map_or(1, |g| (g.at + 1) * if g.fresh { 3 } else { 1 });
        let one = Self::of(project);
        Self { files: one.files.saturating_mul(steps), lines: one.lines.saturating_mul(steps) }
    }
}

/// Written by a tool: its length says nothing about the change.
pub(super) fn generated(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    matches!(name, "package-lock.json" | "npm-shrinkwrap.json" | "pnpm-lock.yaml" | "go.sum" | "packages.lock.json")
        || [".lock", ".min.js", ".min.css", ".map", ".snap"].iter().any(|e| name.ends_with(e))
}

/// Lines added and removed, from `git diff --numstat -z --no-renames`.
pub(super) fn lines(numstat: &str) -> usize {
    numstat
        .split('\0')
        .filter_map(|entry| {
            let mut parts = entry.trim_start().splitn(3, '\t');
            let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
            // `-` for what is not text.
            (!generated(path)).then(|| added.parse::<usize>().unwrap_or(0) + removed.parse::<usize>().unwrap_or(0))
        })
        .sum()
}

// ---- time ------------------------------------------------------------------

/// Said to an agent that is sent on after its time ran out.
const CUT_OFF: &str = "You were stopped because the time for this was up, and the person has given you more. \
Look at what is already done in your folder, and finish it. If one way did not work for long, take another.";

/// What it has worked, in seconds, that is not written down yet.
#[derive(Default)]
struct Clock {
    last: Option<Instant>,
    owed: HashMap<String, Duration>,
}

impl Clock {
    /// `at_it`: the items an agent or a check is busy with. Gives back what
    /// is worth writing down.
    fn pass(&mut self, now: Instant, at_it: &[String]) -> Vec<(String, u64)> {
        // A long gap is a computer that slept, not work.
        let since = self.last.map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        self.last = Some(now);
        if since < Duration::from_secs(60) {
            for id in at_it {
                *self.owed.entry(id.clone()).or_default() += since;
            }
        }
        let ready: Vec<String> = self.owed.iter().filter(|(id, d)| d.as_secs() >= 30 || !at_it.contains(id)).map(|(id, _)| id.clone()).collect();
        ready.into_iter().filter_map(|id| self.owed.remove(&id).map(|d| (id, d.as_secs()))).filter(|(_, s)| *s > 0).collect()
    }
}

fn limit(project: Option<&Project>) -> u64 {
    project.map_or(0, |p| p.item_minutes.unwrap_or(MINUTES))
}

/// Whether it has had its time. What is developed in conversation has none:
/// the person is there.
pub(super) fn out_of_time(book: &Book, item: &Item) -> Option<Note> {
    let minutes = limit(book.projects.iter().find(|p| p.id == item.project));
    (!item.talk && minutes > 0 && item.worked >= minutes * 60).then(|| note("time", minutes.to_string()))
}

/// Count the time, and stop who has had theirs. A check that runs is let
/// finish: it has a limit of its own.
pub(super) fn keep_time(book: &Book) -> Result<()> {
    static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
    let waits = |i: &Item| console_tasks::latest_turn(&item_task(&i.id)).ok().flatten().is_some_and(|t| t["waiting"] == true);
    let at_it: Vec<String> = book
        .items
        .iter()
        .filter(|i| !i.talk && (i.status == "checking" || i.status == "working" && !waits(i)))
        .map(|i| i.id.clone())
        .collect();
    let worked = CLOCK.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Clock::default).pass(Instant::now(), &at_it);
    if !worked.is_empty() {
        change(|b| {
            for (id, seconds) in &worked {
                if let Ok(item) = b.item_mut(id) {
                    item.worked += seconds;
                }
            }
            Ok(())
        })?;
    }
    for item in book.items.iter().filter(|i| i.status == "working" && !is_busy(&format!("start:{}", i.id))) {
        let Some(why) = out_of_time(book, item) else { continue };
        match console_tasks::stop(&item_task(&item.id)) {
            Ok(true) => {}
            // It ended just now, or has not begun: the next pass knows more.
            Ok(false) => continue,
            Err(e) => {
                log::warn!("dev work: {} did not stop: {e:#}", item.id);
                continue;
            }
        }
        let changed = changed_files(item);
        trace::event(&item.id, "held", json!({"ok": false, "holds": [why]}));
        trace::finish(&item.id, json!({"outcome": "held"}));
        update_item(&item.id, |i| {
            if i.status != "working" {
                return;
            }
            i.status = "held".into();
            i.holds = vec![why];
            i.changed = changed;
            i.stuck = Stuck::default();
            i.say = CUT_OFF.into();
        })?;
    }
    Ok(())
}

// ---- what the person is told ------------------------------------------------

/// Asked of every agent that works on its own.
pub(super) const SAY_WHY: &str = "

Whenever you leave it unsettled (you changed nothing, you miss an answer, you are blocked, or only part is done), your last reply has to end with \
exactly these three lines, labels in English as written here, even if you said the same above. They are read by a program and put before the person:
Tried: what you tried, in a sentence or two
Stuck on: the one thing in the way
Decide: the one question only the person can answer, with the choices there are and the one you would take";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stuck {
    #[serde(default)]
    pub tried: String,
    #[serde(default)]
    pub on: String,
    #[serde(default)]
    pub decide: String,
}

/// The label a line begins with, and what comes after it.
fn labelled(line: &str) -> Option<(usize, &str)> {
    let line = line.trim_start_matches(|c: char| c.is_whitespace() || "-*#>_".contains(c));
    // An agent may put the labels in the language of the rest.
    [(0, "tried"), (1, "stuck on"), (2, "decide"), (0, "试过"), (1, "卡在"), (2, "要你定")].into_iter().find_map(|(at, label)| {
        let start = line.get(..label.len()).filter(|s| s.eq_ignore_ascii_case(label))?;
        let rest = line[start.len()..].trim_start_matches(['*', '_', ' ']);
        let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix('：'))?;
        Some((at, rest.trim_start_matches(['*', '_']).trim()))
    })
}

/// Take the three lines off the end of a reply.
pub(super) fn why_it_stopped(reply: &str) -> (String, Stuck) {
    let all: Vec<&str> = reply.lines().collect();
    let last = |label: usize| all.iter().rposition(|l| labelled(l).is_some_and(|(at, _)| at == label));
    let Some(from) = last(0).or_else(|| last(1)).or_else(|| last(2)) else { return (reply.into(), Stuck::default()) };
    let mut said = [String::new(), String::new(), String::new()];
    let mut at = 0;
    for line in &all[from..] {
        let words = match labelled(line) {
            Some((label, words)) => {
                at = label;
                words
            }
            None => line.trim(),
        };
        if !words.is_empty() {
            if !said[at].is_empty() {
                said[at].push('\n');
            }
            said[at].push_str(words);
        }
    }
    let [tried, on, decide] = said.map(|s| clip(&s, 1_000));
    if on.is_empty() && decide.is_empty() {
        return (reply.into(), Stuck::default());
    }
    (all[..from].join("\n").trim_end().to_string(), Stuck { tried, on, decide })
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::*;

    #[test]
    fn lines_are_counted_without_what_a_tool_wrote() {
        assert_eq!(lines("3\t2\tsrc/a.rs\0900\t0\tCargo.lock\0-\t-\tlogo.png\0400\t1\tweb/package-lock.json\01\t0\ta b.md\0"), 6);
        assert_eq!(lines(""), 0);
    }

    #[test]
    fn each_step_of_a_goal_may_add_its_share() {
        let project = Project { most_files: Some(10), most_lines: Some(100), ..Project::default() };
        let mut item = Item::default();
        assert_eq!(Size::so_far(&project, &item).lines, 100);
        item.goal = Some(goal::Goal { at: 2, ..Default::default() });
        assert_eq!((Size::so_far(&project, &item).lines, Size::so_far(&project, &item).files), (300, 30));
    }

    #[test]
    fn only_time_at_work_counts() {
        let mut clock = Clock::default();
        let start = Instant::now();
        let on = vec!["a".to_string()];
        let at = |s: u64| start + Duration::from_secs(s);
        assert!(clock.pass(at(0), &on).is_empty());
        assert!(clock.pass(at(20), &on).is_empty(), "kept until it is worth writing");
        assert_eq!(clock.pass(at(35), &on), [("a".into(), 35)]);
        assert!(clock.pass(at(8 * 3600), &on).is_empty(), "the computer slept");
        assert!(clock.pass(at(8 * 3600 + 10), &on).is_empty());
        assert_eq!(clock.pass(at(8 * 3600 + 20), &[]), [("a".into(), 10)], "the rest when it stops, without the wait");
    }

    #[test]
    fn who_has_had_their_time_waits_for_the_person() {
        let (_env, _dir) = isolated();
        change(|b| {
            b.projects.push(Project { id: "p".into(), item_minutes: Some(10), ..Project::default() });
            b.items.push(Item { id: "a".into(), project: "p".into(), status: "held".into(), worked: 600, holds: vec![note("time", "10")], ..Item::default() });
            Ok(())
        })
        .unwrap();
        let mut book = read().unwrap();
        assert_eq!(out_of_time(&book, &book.items[0]).unwrap().code, "time");
        book.items[0].talk = true;
        assert!(out_of_time(&book, &book.items[0]).is_none(), "in conversation");
        book.items[0].talk = false;
        book.projects[0].item_minutes = Some(0);
        assert!(out_of_time(&book, &book.items[0]).is_none());
        act(&json!({"id": "a", "action": "start"})).unwrap();
        let again = read().unwrap();
        assert_eq!((again.items[0].status.as_str(), again.items[0].worked), ("queued", 0), "it has its time again");
    }

    #[test]
    fn what_to_decide_is_read_from_the_end_of_the_reply() {
        let (rest, why) = why_it_stopped("I looked.\nTried: nothing yet, just a word\n\nMore text.\n\n**Tried:** a cache\nand a lock\n- **Stuck on**: the API has no paging\nDecide：分页还是一次取完？我会选分页\n");
        assert_eq!(rest, "I looked.\nTried: nothing yet, just a word\n\nMore text.");
        assert_eq!((why.tried.as_str(), why.on.as_str(), why.decide.as_str()), ("a cache\nand a lock", "the API has no paging", "分页还是一次取完？我会选分页"));
        assert_eq!(why_it_stopped("看了。\n试过：找号码\n卡在：没有号码\n要你定：号码是多少？").1.decide, "号码是多少？");
        for plain in ["Done.", "Tried: it, and it works", "I decided: nothing", ""] {
            assert_eq!(why_it_stopped(plain), (plain.to_string(), Stuck::default()), "{plain}");
        }
    }
}
