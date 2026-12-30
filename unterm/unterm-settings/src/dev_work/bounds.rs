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

/// How large a change is, or may be. As a limit, nought lines: no limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Size {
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
        cut_off(item, vec![why], CUT_OFF, None, &console_tasks::stop)?;
    }
    Ok(())
}

/// Stop its agent and leave it to the person, with what is done kept in its
/// copy. `say`: what the agent is told when it is sent on. `changed`: how
/// many files, when that is known already; git may take its time.
fn cut_off(item: &Item, holds: Vec<Note>, say: &str, changed: Option<usize>, stop: &dyn Fn(&str) -> Result<bool>) -> Result<()> {
    match stop(&item_task(&item.id)) {
        Ok(true) => {}
        // It ended just now, or has not begun: the next pass knows more.
        Ok(false) => return Ok(()),
        Err(e) => {
            log::warn!("dev work: {} did not stop: {e:#}", item.id);
            return Ok(());
        }
    }
    let changed = changed.unwrap_or_else(|| changed_files(item));
    trace::event(&item.id, "held", json!({"ok": false, "holds": holds}));
    trace::finish(&item.id, json!({"outcome": "held"}));
    update_item(&item.id, |i| {
        if i.status != "working" {
            return;
        }
        i.status = "held".into();
        i.holds = holds;
        i.changed = changed;
        i.stuck = Stuck::default();
        i.say = say.into();
    })
}

// ---- size, while it is at work ---------------------------------------------

/// How large it was when it was sent out could not be told: this time it is
/// not stopped in the middle, the check still counts.
pub(super) const UNKNOWN: Size = Size { files: usize::MAX, lines: usize::MAX };

/// Said to an agent that is sent on after its change had grown too large.
const TOO_LARGE: &str = "You were stopped in the middle because your change had grown far larger than one piece of work may be. \
Look at what is in your folder (`git status`, `git diff`), take out what the work does not need, and keep the rest small.";

/// What goes with the person's words to an agent that was stopped for its size.
pub(super) fn why_cut_off(item: &Item) -> Option<&'static str> {
    (item.status == "held" && item.say == TOO_LARGE).then_some(TOO_LARGE)
}

/// How long after one look at the size of a change the next one is taken.
const LOOK_EVERY: Duration = Duration::from_secs(60);

/// Why it is stopped in the middle: more than twice what the check lets
/// through. One that was larger than that when it was sent out has been seen
/// by the person, and may grow by what one piece of work may have.
fn far_too_large(project: &Project, item: &Item, now: Size) -> Vec<Note> {
    if item.talk || mode::any_size(project, item) {
        return vec![];
    }
    let (most, one) = (Size::so_far(project, item), Size::of(project));
    let twice = |most: usize| most.saturating_mul(2);
    // Seen for one of the two is seen: it has its share of both.
    let seen = item.began.files > twice(most.files) || most.lines > 0 && item.began.lines > twice(most.lines);
    let over = |now: usize, most: usize, one: usize, began: usize| now > if seen { twice(most).max(began.saturating_add(one)) } else { twice(most) };
    let mut out = vec![];
    if over(now.files, most.files, one.files, item.began.files) {
        out.push(note("many_files", now.files.to_string()));
    }
    if most.lines > 0 && over(now.lines, most.lines, one.lines, item.began.lines) {
        out.push(note("many_lines", now.lines.to_string()));
    }
    out
}

struct Look {
    at: Instant,
    found: Option<Size>,
}

/// Stop who has gone far past the size a change may have, long before the
/// check would say so.
pub(super) fn keep_size(book: &Book) -> Result<()> {
    keep_size_by(book, LOOK_EVERY, &console_tasks::stop)
}

/// Git may need seconds in a large project: it is asked on a thread of its
/// own, and a later pass acts on the answer.
fn keep_size_by(book: &Book, every: Duration, stop: &dyn Fn(&str) -> Result<bool>) -> Result<()> {
    static LOOKS: Mutex<Option<HashMap<String, Look>>> = Mutex::new(None);
    let at_it: Vec<(&Item, &Project)> = book
        .items
        .iter()
        .filter(|i| i.status == "working" && !i.talk && !i.worktree.is_empty() && !is_busy(&format!("start:{}", i.id)))
        .filter_map(|i| Some((i, book.project(&i.project).ok()?)))
        .filter(|(i, p)| !mode::any_size(p, i))
        .collect();
    let mut found = vec![];
    {
        let mut looks = LOOKS.lock().unwrap_or_else(|e| e.into_inner());
        let looks = looks.get_or_insert_with(HashMap::new);
        looks.retain(|id, _| at_it.iter().any(|(i, _)| i.id == *id));
        for (item, project) in at_it {
            // Just sent out: nothing to see yet.
            let look = looks.entry(item.id.clone()).or_insert_with(|| Look { at: Instant::now(), found: None });
            if let Some(size) = look.found.take() {
                found.push((item, size.files, far_too_large(project, item, size)));
            } else if look.at.elapsed() >= every {
                let (id, dir, base) = (item.id.clone(), PathBuf::from(&item.worktree), item.base_commit.clone());
                in_background(format!("size:{id}"), move || {
                    let size = guard::size(&dir, &base).map_err(|e| log::info!("dev work: the size of {id} is not known: {e:#}")).ok();
                    if let Some(look) = LOOKS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|l| l.get_mut(&id)) {
                        *look = Look { at: Instant::now(), found: size };
                    }
                });
            }
        }
    }
    for (item, files, holds) in found.into_iter().filter(|(_, _, holds)| !holds.is_empty()) {
        cut_off(item, holds, TOO_LARGE, Some(files), stop)?;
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
    use super::super::tests::{isolated, repositories, sh};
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
    fn only_what_is_far_past_its_size_is_stopped() {
        let project = Project { most_files: Some(10), most_lines: Some(100), ..Project::default() };
        let codes = |p: &Project, i: &Item, files, lines| far_too_large(p, i, Size { files, lines }).into_iter().map(|h| h.code).collect::<Vec<_>>();
        let item = Item::default();
        assert!(codes(&project, &item, 20, 200).is_empty(), "the check says it when it is done");
        assert_eq!(codes(&project, &item, 21, 201), ["many_files", "many_lines"]);
        assert!(codes(&Project { most_lines: Some(0), ..project.clone() }, &item, 1, 1_000_000).is_empty(), "no limit");
        assert!(codes(&project, &Item { talk: true, ..Item::default() }, 99, 999).is_empty(), "the person is there");

        let step = |fresh| Item { goal: Some(goal::Goal { at: 2, fresh, ..Default::default() }), ..Item::default() };
        assert!(codes(&project, &step(false), 60, 600).is_empty(), "each step has its share");
        assert_eq!(codes(&project, &step(false), 60, 601), ["many_lines"]);
        assert!(codes(&project, &step(true), 9_999, 999_999).is_empty(), "made from nothing");

        // The person saw it at 500 lines and sent it on.
        let seen = Item { began: Size { files: 1, lines: 500 }, ..Item::default() };
        assert!(codes(&project, &seen, 1, 600).is_empty(), "not stopped again at once");
        assert_eq!(codes(&project, &seen, 1, 601), ["many_lines"]);
        // Stopped for its files, with nearly all its lines used too.
        let seen = Item { began: Size { files: 21, lines: 195 }, ..Item::default() };
        assert!(codes(&project, &seen, 31, 295).is_empty(), "a share of both");
        assert_eq!(codes(&project, &seen, 32, 296), ["many_files", "many_lines"]);
        let unknown = Item { began: UNKNOWN, ..Item::default() };
        assert!(codes(&project, &unknown, 9_999, 999_999).is_empty(), "left to the check");
    }

    #[test]
    fn an_agent_that_runs_away_is_stopped_and_its_work_is_kept() {
        let (_env, root) = isolated();
        let (_, mine) = repositories(root.path());
        let project = add_project(&json!({"path": mine.display().to_string(), "most_lines": 5})).unwrap();
        let begin = |id: &str| {
            change(|b| {
                b.items.push(Item { id: id.into(), project: project.clone(), ..Item::default() });
                Ok(())
            })
            .unwrap();
            let book = read().unwrap();
            let (dir, branch, base) = make_worktree(book.project(&project).unwrap(), book.item(id).unwrap()).unwrap();
            update_item(id, |i| (i.worktree, i.branch, i.base_commit, i.status) = (dir.clone(), branch, base, "working".into())).unwrap();
            PathBuf::from(dir)
        };
        let (wild, calm) = (begin("wild"), begin("calm"));
        for dir in [&wild, &calm] {
            std::fs::write(dir.join("a.txt"), "two\n").unwrap();
            std::fs::write(dir.join("Cargo.lock"), "x\n".repeat(400)).unwrap();
        }
        std::fs::write(wild.join("new.txt"), "x\n".repeat(9)).unwrap();
        std::fs::write(calm.join("new.txt"), "x\n".repeat(8)).unwrap();
        for dir in [&wild, &calm] {
            let base = sh(dir, &["rev-parse", "HEAD"]);
            sh(dir, &["add", "a.txt"]);
            let (size, checked) = (guard::size(dir, &base).unwrap(), guard::changes(dir, &base).unwrap());
            assert_eq!((size.files, size.lines), (checked.files.len(), checked.lines), "as the check counts");
        }

        let stopped = std::cell::RefCell::new(vec![]);
        let stop = |task: &str| {
            stopped.borrow_mut().push(task.to_string());
            Ok(true)
        };
        // Begins to follow them, sends git out, and acts on what it found.
        let pass = || {
            keep_size_by(&read().unwrap(), Duration::ZERO, &stop).unwrap();
            while is_busy("size:wild") || is_busy("size:calm") {
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        pass();
        assert!(stopped.borrow().is_empty(), "the pass itself does not wait for git");
        pass();
        pass();
        assert_eq!(*stopped.borrow(), [item_task("wild")]);
        let book = read().unwrap();
        let held = book.item("wild").unwrap();
        assert_eq!((held.status.as_str(), &held.holds, held.changed), ("held", &vec![note("many_lines", "11")], 3));
        assert!(wild.join("new.txt").exists());
        assert_eq!(book.item("calm").unwrap().status, "working");
        act(&json!({"id": "wild", "action": "revise", "say": "Only a.txt"})).unwrap();
        let sent = read().unwrap().item("wild").unwrap().clone();
        assert_eq!((sent.status.as_str(), sent.say), ("queued", format!("Only a.txt\n\n{TOO_LARGE}")), "it knows why it was stopped");
    }

    #[test]
    fn a_file_written_again_as_it_was_is_no_change() {
        let (_env, root) = isolated();
        let (_, dir) = repositories(root.path());
        for name in ["same.txt", "mode.sh"] {
            std::fs::write(dir.join(name), "x\n").unwrap();
        }
        sh(&dir, &["add", "-A"]);
        sh(&dir, &["commit", "-q", "-m", "more"]);
        let base = sh(&dir, &["rev-parse", "HEAD"]);
        std::fs::write(dir.join("same.txt"), "x\n").unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(60);
        std::fs::File::options().write(true).open(dir.join("same.txt")).unwrap().set_modified(later).unwrap();
        assert_eq!(sh(&dir, &["diff-files", "--name-only"]), "same.txt", "git's index does not know it is the same");
        assert_eq!(guard::size(&dir, &base).unwrap(), Size::default());
        assert_eq!(sh(&dir, &["diff-files", "--name-only"]), "same.txt", "the index was left alone");

        // No lines either, and changes all the same.
        std::fs::write(dir.join("empty.txt"), "").unwrap();
        sh(&dir, &["add", "empty.txt"]);
        sh(&dir, &["update-index", "--chmod=+x", "mode.sh"]);
        #[cfg(unix)]
        std::fs::set_permissions(dir.join("mode.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert_eq!(guard::size(&dir, &base).unwrap(), Size { files: 2, lines: 0 });
        assert_eq!(guard::changes(&dir, &base).unwrap().files, ["empty.txt", "mode.sh"], "as the check counts");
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
