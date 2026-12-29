//! Files an agent no longer needs. The person said it may remove what is in
//! its own copy without asking, in the mode that goes on. It does not get to
//! run deletions for that: it writes down what should go, and this looks at
//! every path before anything is removed. What is outside the copy cannot be
//! named here, and a command that deletes still asks the person.

use std::collections::HashMap;
use std::path::Component;

use unterm_services::tool_risk;

use super::*;

/// Where the agent writes it, one path a line.
const LIST: &str = ".nissewyn-remove";
const MOST: usize = 200;

/// Said with the work.
pub(super) const HOW: &str = "- Change files in place. To remove a file or folder that has to go, run no command that deletes and use no tool that does: \
write its path, relative to your folder, one a line, into the file `.nissewyn-remove` in your folder. They are gone a few seconds later, and so is that file. \
Only what is in your folder can go that way.";

const USE_THE_LIST: &str = "Not deleted, and nothing else of that command was run. For what is in your folder: write the paths, relative to it, one a line, into the file \
`.nissewyn-remove` there; they are gone a few seconds later. Then run the rest without the deletion, and go on with your work. \
What is outside your folder is not yours to remove.";

/// The place in the copy a line means, or why it is left alone.
fn inside(root: &Path, line: &str) -> Result<PathBuf> {
    let given = Path::new(line);
    let mut at = root.to_path_buf();
    let mut deep = 0;
    for part in given.components() {
        match part {
            Component::CurDir => continue,
            Component::Normal(name) => {
                // `name:stream`, and names Windows reads as another one.
                let text = name.to_string_lossy();
                if text.contains([':', '*', '?']) || text.ends_with(['.', ' ']) {
                    bail!("not a plain name: {line}");
                }
                if text.eq_ignore_ascii_case(".git") || text.to_ascii_lowercase().starts_with("git~") {
                    bail!("git's own: {line}");
                }
                // What a folder on the way leads to may be somewhere else.
                if deep > 0 && !std::fs::symlink_metadata(&at)?.is_dir() {
                    bail!("a link on the way: {line}");
                }
                at.push(name);
                deep += 1;
            }
            _ => bail!("not in the folder: {line}"),
        }
    }
    if deep == 0 {
        bail!("not a file in the folder: {line}");
    }
    let parent = at.parent().context("no folder")?.canonicalize()?;
    if !parent.starts_with(root.canonicalize()?) {
        bail!("not in the folder: {line}");
    }
    Ok(at)
}

fn remove(at: &Path) -> Result<()> {
    let is = std::fs::symlink_metadata(at)?;
    if is.is_dir() {
        std::fs::remove_dir_all(at)?;
    } else if std::fs::remove_file(at).is_err() {
        // A link to a folder, on Windows: the link goes, not the folder.
        std::fs::remove_dir(at)?;
    }
    Ok(())
}

/// Do what the list says. Gives back what went.
fn work_off(root: &Path) -> Result<Vec<String>> {
    let list = root.join(LIST);
    match std::fs::symlink_metadata(&list) {
        Ok(is) if is.is_file() && is.len() < 100_000 => {}
        _ => return Ok(vec![]),
    }
    let text = std::fs::read_to_string(&list)?;
    std::fs::remove_file(&list)?;
    let mut gone = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty()).take(MOST) {
        match inside(root, line).and_then(|at| remove(&at)) {
            Ok(()) => gone.push(line.to_string()),
            Err(e) => log::info!("dev work: not removed: {e:#}"),
        }
    }
    Ok(gone)
}

/// Only in a copy of our own making.
pub(super) fn clear_up(project: &Project, item: &Item) {
    let root = Path::new(&item.worktree);
    let ours = !item.worktree.is_empty() && state("dev/w").is_ok_and(|w| root.parent() == Some(w.as_path()));
    if !ours || !alone::goes_on(project, item) {
        return;
    }
    match work_off(root) {
        Ok(gone) if gone.is_empty() => {}
        Ok(gone) => {
            trace::event(&item.id, "removed", json!({"ok": true, "files": gone}));
            let _ = update_item(&item.id, |i| alone::tell(i, "removed", gone.join(", ")));
        }
        Err(e) => log::warn!("dev work: clearing up {}: {e:#}", item.id),
    }
}

// ---- an agent that deletes all the same --------------------------------------

/// How often in one turn it is pointed to the list before the person is asked.
const TOLD: u32 = 3;

fn deletes(tool: &str, input: &Value) -> bool {
    if tool_risk::describe(tool, input).0 == tool_risk::Verb::Delete {
        return true;
    }
    let Some(command) = tool_risk::command_of(input) else { return false };
    command
        .to_lowercase()
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')' | '{' | '}'))
        .any(|word| matches!(word, "remove-item" | "rm" | "ri" | "del" | "erase" | "rmdir" | "rd" | "unlink"))
}

/// Session and request of those answered with the way that needs no yes.
fn to_point_out(book: &Book, asked: &[Value], told: &mut HashMap<String, u32>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in asked {
        let task = e["task_id"].as_str().unwrap_or_default();
        let ours = |i: &&Item| i.status == "working" && item_task(&i.id) == task && book.project(&i.project).is_ok_and(|p| alone::goes_on(p, i));
        let (approval, call) = (&e["approval"], &e["approval"]["tool_call"]);
        if !book.items.iter().any(|i| ours(&i)) || approval.get("commit").is_some() || !deletes(call["tool"].as_str().unwrap_or_default(), &call["arguments"]) {
            continue;
        }
        let times = told.entry(format!("{} {}", e["session_id"], e["run_id"])).or_default();
        if *times < TOLD {
            *times += 1;
            out.push((text_of(e, "session_id"), text_of(approval, "request_id")));
        }
    }
    out
}

pub(super) fn point_to_the_list(book: &Book) {
    static SEEN: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);
    if !book.items.iter().any(|i| i.status == "working" && i.goal.is_some()) {
        return;
    }
    let mut told = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let asked = unterm_services::agent_session::pending_requests();
    for (session, request) in to_point_out(book, &asked, told.get_or_insert_with(HashMap::new)) {
        let _ = unterm_services::agent_session::turn_down(&session, &request, USE_THE_LIST);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::*;

    #[test]
    fn only_what_is_in_the_copy_goes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("w");
        let touch = |p: &str| {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        };
        for f in ["w/a.py", "w/sub/b.py", "w/cache/x/y.pyc", "w/keep.txt", "w/.git", "w/sub/.git/HEAD", "out.txt", "w2/z.txt"] {
            touch(f);
        }
        let full = dir.path().join("out.txt").display().to_string();
        let own = root.join("keep.txt").display().to_string();
        let list = format!("\u{feff}a.py\r\n./sub/b.py\ncache\n\n../out.txt\nsub/../../out.txt\n{full}\n{own}\n.\n.git\n.GIT\nsub/.git\nkeep*\nkeep.txt::$DATA\nkeep.txt.\nmissing.txt\n/\n");
        std::fs::write(root.join(LIST), list).unwrap();
        assert_eq!(work_off(&root).unwrap(), ["a.py", "./sub/b.py", "cache"]);
        for f in ["w/keep.txt", "w/.git", "w/sub/.git/HEAD", "out.txt", "w2/z.txt"] {
            assert!(dir.path().join(f).exists(), "{f}");
        }
        assert!(!root.join(LIST).exists() && !root.join("cache").exists());
        assert!(work_off(&root).unwrap().is_empty());
    }

    #[test]
    fn a_link_out_of_the_copy_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let (root, out) = (dir.path().join("w"), dir.path().join("out"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("mine.txt"), "x").unwrap();
        #[cfg(windows)]
        let linked = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(root.join("link")).arg(&out).output().is_ok_and(|o| o.status.success());
        #[cfg(not(windows))]
        let linked = std::os::unix::fs::symlink(&out, root.join("link")).is_ok();
        assert!(linked);
        std::fs::write(root.join(LIST), "link/mine.txt\nlink\n").unwrap();
        assert_eq!(work_off(&root).unwrap(), ["link"], "the link itself may go");
        assert!(out.join("mine.txt").exists());
    }

    #[test]
    fn it_is_for_our_own_copy_in_the_mode_that_goes_on() {
        let (_env, dir) = isolated();
        let fresh = Some(goal::Goal { fresh: true, ..Default::default() });
        let w = state("dev/w").unwrap().join("i");
        std::fs::create_dir_all(&w).unwrap();
        let elsewhere = dir.path().join("theirs");
        std::fs::create_dir_all(&elsewhere).unwrap();
        for d in [&w, &elsewhere] {
            std::fs::write(d.join("a"), "x").unwrap();
            std::fs::write(d.join(LIST), "a").unwrap();
        }
        let item = |d: &Path| Item { id: "i".into(), worktree: d.display().to_string(), goal: fresh.clone(), ..Item::default() };
        clear_up(&Project::default(), &item(&elsewhere));
        clear_up(&Project { mode: "step".into(), ..Project::default() }, &item(&w));
        assert!(elsewhere.join("a").exists() && w.join("a").exists());
        clear_up(&Project::default(), &item(&w));
        assert!(!w.join("a").exists());
    }

    #[test]
    fn a_deletion_is_pointed_to_the_list_and_then_left_to_the_person() {
        let mut book = Book::default();
        book.projects.push(Project { id: "p".into(), ..Project::default() });
        book.items.push(Item { id: "1".into(), project: "p".into(), status: "working".into(), goal: Some(goal::Goal { fresh: true, ..Default::default() }), ..Item::default() });
        let ask = |task: &str, command: &str| json!({"task_id": task, "session_id": "s", "run_id": "r", "approval": {"request_id": "q", "tool_call": {"tool": "mcp__unterm__exec_run_wait", "arguments": {"command": command}}}});
        let mut told = HashMap::new();
        let mut n = |book: &Book, asked: Value| to_point_out(book, &[asked], &mut told).len();
        assert_eq!(n(&book, ask("dev-item-1", "git push origin main")), 0, "that is for the person");
        assert_eq!(n(&book, ask("task_mine", "rm a")), 0);
        for _ in 0..3 {
            assert_eq!(n(&book, ask("dev-item-1", "Remove-Item -Force total.mjs; npm test")), 1);
        }
        assert_eq!(n(&book, ask("dev-item-1", "rm C:/x")), 0, "it insists: the person is asked");
        book.projects[0].mode = "usual".into();
        assert_eq!(to_point_out(&book, &[ask("dev-item-1", "rm a")], &mut HashMap::new()).len(), 0);
    }
}
