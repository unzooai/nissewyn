//! On its own to the end, in the mode that goes on: a plan that asks for
//! nothing special is begun at once, somebody else takes over when one agent
//! does not get there, and a question nobody answers is taken as a no.
//!
//! None of it allows anything. An unanswered request is only ever turned
//! down; keys, payments and budgets stop the work here as everywhere. What
//! is allowed unasked is the person's to say: see [`full`].

use unterm_services::tool_risk;

use super::*;

/// Something it did or decided by itself, for the person to read later.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Did {
    pub at: String,
    /// began | passed | put_off | handed | anew | later | refused | let_go | removed | finished | kept | not_kept
    pub code: String,
    pub detail: String,
}

const KEPT: usize = 60;

pub(super) fn tell(item: &mut Item, code: &str, detail: impl Into<String>) {
    item.diary.push(Did { at: now(), code: code.into(), detail: clip(&detail.into(), 300) });
    let over = item.diary.len().saturating_sub(KEPT);
    item.diary.drain(..over);
}

/// Goes on without the person: something made from nothing, or begun from the
/// plan for the product, in that mode.
pub(super) fn goes_on(project: &Project, item: &Item) -> bool {
    !item.talk && item.goal.as_ref().is_some_and(|g| g.fresh || (!g.planned.is_empty() || !g.look.kind.is_empty()) && everything(project)) && mode::of(project, item) == mode::Mode::Go
}

/// Whether the person handed it over: nothing about it is asked. For this
/// project, or for everything they have done. Only for their own words: work
/// that began with what a stranger wrote is never run like that.
pub(super) fn full(project: &Project, item: &Item) -> bool {
    item.mine && item.sources.is_empty() && everything(project)
}

/// Whether the project as a whole was handed over.
pub(super) fn everything(project: &Project) -> bool {
    let everywhere = || console_tasks::run_settings().autonomy == tool_risk::Autonomy::Full;
    project.access == "full" || project.access.is_empty() && everywhere()
}

/// Whether a plan may begin unread. Its commands are run as they are, so
/// each has to be one the agent could have run unasked; else it is read first.
pub(super) fn plain(project: &Project, item: &Item, goal: &goal::Goal) -> bool {
    use tool_risk::Autonomy;
    let level = match console_tasks::run_settings().autonomy {
        _ if full(project, item) => Autonomy::Full,
        // As for everything run on a project.
        Autonomy::Full => Autonomy::Autonomous,
        level => level,
    };
    let page = |c: &str| !c.contains(char::is_whitespace) && (c.ends_with(".html") || c.ends_with(".htm"));
    goal.steps
        .iter()
        .map(|s| s.check.as_str())
        .chain([goal.test.as_str(), goal.open.as_str()])
        .filter(|c| !c.is_empty() && !page(c))
        .all(|c| tool_risk::classify("bash", &json!({"command": c}), None).is_some_and(|risk| level.may(risk, Some(c))))
}

// ---- another one takes over --------------------------------------------------

/// How often a step is begun by fresh eyes before the person is asked.
const TURNS: usize = 3;

/// What an agent may get right that another did not.
fn worth_another(project: &Project, item: &Item) -> bool {
    match item.status.as_str() {
        "held" => {
            let fits = |h: &Note| match h.code.as_str() {
                "no_progress" | "no_change" | "nothing_new" | "rounds" => true,
                // A limit the person chose is theirs to lift.
                "time" => project.item_minutes.is_none(),
                code => check::REPAIRABLE.contains(&code),
            };
            !item.holds.is_empty() && item.holds.iter().all(fits) && item.repairs != check::BY_CODE
        }
        "failed" => item.not_before.is_empty() && item.error.as_ref().is_some_and(|e| matches!(e.code.as_str(), "agent" | "interrupted" | "plan")),
        _ => false,
    }
}

/// Who has a go at it next: another the person has, then the same one once
/// more, without what it had made up its mind about.
fn next_one(book: &Book, project: &Project, item: &Item) -> Option<String> {
    if item.tried.len() >= TURNS {
        return None;
    }
    let runs = console_tasks::run_settings();
    // Only what is paid for already: one that is billed by use has to have
    // been named by the person.
    let named = [project.agent.as_str(), project.fallback.as_str(), runs.agent.as_str(), runs.fallback_agent.as_str()];
    let mut wanted: Vec<&str> = vec![&project.fallback];
    // The person chose who does it: nobody they did not name.
    if project.agent.is_empty() {
        wanted.extend(who::AGENTS.iter().filter(|a| !matches!(**a, "api" | "opencode") || named.contains(*a)));
    }
    let free = |agent: &str| !agent.is_empty() && !item.tried.iter().any(|t| t == agent) && who::can_write(book, agent);
    wanted.into_iter().find(|a| *a != item.by && free(a)).or(Some(item.by.as_str()).filter(|a| free(a))).map(str::to_string)
}

/// Only the reviewer is not content, and nobody is left to try: it runs and
/// its tests pass, so it goes on, and what is left is told.
fn may_let_go(item: &Item) -> bool {
    item.status == "held"
        && item.goal.as_ref().is_some_and(|g| g.state == "going")
        && item.holds.iter().any(|h| h.code == "review")
        && item.holds.iter().all(|h| matches!(h.code.as_str(), "review" | "no_progress"))
}

/// It rests, and will go on by itself in a moment.
pub(super) fn will_go_on(book: &Book, item: &Item) -> bool {
    let Ok(project) = book.project(&item.project) else { return false };
    goes_on(project, item) && worth_another(project, item) && (next_one(book, project, item).is_some() || may_let_go(item))
}

/// Done, nothing left open, and nobody has to say that they want it: into
/// the person's folder. Only here on this computer, where it can be taken
/// back; what is on GitHub is merged by them.
fn hands_over(book: &Book, item: &Item) -> bool {
    let whole = |p: &Project| goes_on(p, item) && item.goal.as_ref().is_some_and(|g| g.state == "done" && g.left.is_empty());
    item.status == "branch"
        && item.diary.last().is_none_or(|d| d.code != "not_kept")
        && book.project(&item.project).is_ok_and(|p| !p.has_remote && full(p, item) && (whole(p) || sees_through(p, item)))
}

/// What the person asked for in the conversation is taken to its end like
/// the rest: tested, mended, and put in their folder.
pub(super) fn sees_through(project: &Project, item: &Item) -> bool {
    item.talk && !project.has_remote && !matches!(project.mode.as_str(), "step" | "usual") && full(project, item)
}

/// It changed something and has said its piece.
fn said_and_done(book: &Book, item: &Item) -> bool {
    item.status == "talking"
        && item.changed > 0
        && item.error.is_none()
        && item.say.is_empty()
        && item.more.is_empty()
        && book.project(&item.project).is_ok_and(|p| sees_through(p, item))
}

/// What stopped, and need not have, goes on. Also what an earlier version
/// left standing.
pub(super) fn carry_on(book: &Book) -> Result<()> {
    for item in book.items.iter().filter(|i| hands_over(book, i)) {
        // Where it cannot, the person finds it done and takes it.
        let (code, why) = match fresh::take(&item.id) {
            Ok(()) => ("kept", String::new()),
            Err(e) => ("not_kept", format!("{e:#}")),
        };
        change(|b| {
            let i = b.item_mut(&item.id)?;
            tell(i, code, why.clone());
            if i.talk {
                let did = talk::Did { what: code.into(), title: i.title.clone(), state: "done".into(), ..Default::default() };
                let said = talk::Said { id: short_id(), project: i.project.clone(), at: now(), did: vec![did], ..Default::default() };
                b.talk.push(said);
            }
            Ok(())
        })?;
    }
    for item in book.items.iter().filter(|i| said_and_done(book, i)) {
        if let Err(e) = act(&json!({"id": item.id, "action": "check"})) {
            log::info!("dev work: {} is not looked over yet: {e:#}", item.id);
        }
    }
    for item in book.items.iter().filter(|i| will_go_on(book, i)) {
        let next = next_one(book, book.project(&item.project)?, item);
        change(|b| {
            let i = b.item_mut(&item.id)?;
            if i.status != item.status || i.holds != item.holds {
                return Ok(()); // the person was faster
            }
            let Some(next) = next else {
                goal::put_off(i)?;
                i.status = "checking".into();
                i.push_anyway = true;
                i.holds.clear();
                i.updated_at = now();
                tell(i, "let_go", "");
                return Ok(());
            };
            let wrong = mode::still_wrong(i);
            let nothing = i.holds.iter().any(|h| matches!(h.code.as_str(), "no_change" | "nothing_new"));
            let tried = std::mem::take(&mut i.tried);
            mode::afresh(i);
            i.tried = tried;
            i.tried.push(next.clone());
            if next == i.by { tell(i, "anew", next.clone()) } else { tell(i, "handed", format!("{}>{next}", i.by)) }
            i.hand_to = next;
            i.holds.clear();
            i.stuck = bounds::Stuck::default();
            if !wrong.is_empty() {
                i.say = wrong;
            } else if nothing {
                i.say = mode::DECIDE.into();
            }
            queue(i);
            Ok(())
        })?;
    }
    Ok(())
}

// ---- a question nobody answers -------------------------------------------------

/// How long the person has for the first question of a step, in minutes, and
/// for those after one that went unanswered.
const FIRST: i64 = 10;
const LATER: i64 = 3;

const NOBODY: &str = "Not allowed. The person was asked and is not here, so take this as a no: do not do it, and do not reach the same thing by another way. \
Go on with everything that works without it. In your last reply, say what you left out and what it would have been good for.";

/// Those that have waited long enough: item, session, request, what it was.
fn unanswered(book: &Book, asked: &[Value], at: chrono::DateTime<chrono::Utc>) -> Vec<(String, String, String, String)> {
    let mut out = Vec::new();
    for e in asked {
        let task = e["task_id"].as_str().unwrap_or_default();
        let Some(item) = book.items.iter().find(|i| i.status == "working" && item_task(&i.id) == task) else { continue };
        // With full access the person said they do not want to be asked: what
        // is still asked must not hold the work up until they are back.
        if !book.project(&item.project).is_ok_and(|p| goes_on(p, item) || !item.talk && full(p, item)) {
            continue;
        }
        let Some(since) = time(e["at"].as_str().unwrap_or_default()) else { continue };
        let wait = if item.unanswered { LATER } else { FIRST };
        if at - since.to_utc() < chrono::Duration::minutes(wait) {
            continue;
        }
        let approval = &e["approval"];
        let (_, what) = tool_risk::describe(approval["tool_call"]["tool"].as_str().unwrap_or_default(), &approval["tool_call"]["arguments"]);
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        out.push((item.id.clone(), text(&e["session_id"]), text(&approval["request_id"]), what));
    }
    out
}

pub(super) fn answer_for_nobody(book: &Book) {
    if !book.items.iter().any(|i| i.status == "working") {
        return;
    }
    for (id, session, request, what) in unanswered(book, &unterm_services::agent_session::pending_requests(), chrono::Utc::now()) {
        // Answered in the meantime: theirs stands.
        if unterm_services::agent_session::turn_down(&session, &request, NOBODY).is_ok() {
            let _ = update_item(&id, |i| {
                i.unanswered = true;
                tell(i, "refused", what);
            });
        }
    }
}

// ---- a subscription that is used up ------------------------------------------

/// Half-hours it waits for one to be usable again: a day.
const WAITS: u32 = 48;

/// Nobody can work just now, and that passes: when to look again.
pub(super) fn when_it_is_back(item: &mut Item, error: &str) -> bool {
    if !matches!(crate::usage::unavailable(error), Some("used_up" | "overloaded")) || item.waited >= WAITS {
        return false;
    }
    if item.waited == 0 {
        tell(item, "later", item.by.clone());
    }
    item.waited += 1;
    item.not_before = (chrono::Utc::now() + chrono::Duration::minutes(31)).to_rfc3339();
    true
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::*;

    fn made(mode: &str) -> String {
        change(|b| {
            b.google_accepted = true;
            b.projects.push(Project { id: "p".into(), name: "P".into(), mode: mode.into(), ..Project::default() });
            Ok(())
        })
        .unwrap();
        let id = goal::begin(&json!({"project": "p", "text": "Adds"}), goal::Goal { fresh: true, ..Default::default() }).unwrap();
        update_item(&id, |i| {
            i.by = "agy".into();
            let g = i.goal.as_mut().unwrap();
            g.state = "going".into();
            g.steps = ["One", "Two"].map(|t| goal::Step { title: t.into(), ..Default::default() }).to_vec();
        })
        .unwrap();
        id
    }
    fn get(id: &str) -> Item {
        read().unwrap().item(id).unwrap().clone()
    }
    fn stop(id: &str, codes: &[&str]) {
        update_item(id, |i| {
            i.status = "held".into();
            i.holds = codes.iter().map(|c| note(c, "")).collect();
        })
        .unwrap();
    }
    fn on() {
        carry_on(&read().unwrap()).unwrap();
    }

    #[test]
    fn somebody_else_takes_over_and_in_the_end_the_person_is_asked() {
        let (_env, _dir) = isolated();
        who::pretend(&["claude-code", "codex-cli", "agy", "api", "opencode"]);
        let id = made("");
        let mut by = vec![];
        for _ in 0..3 {
            stop(&id, &["test", "no_progress"]);
            assert!(will_go_on(&read().unwrap(), &get(&id)));
            on();
            let i = get(&id);
            assert_eq!((i.status.as_str(), i.repairs, i.holds.len()), ("queued", 0, 0));
            assert!(i.say.contains("did not pass"), "{}", i.say);
            by.push(i.hand_to.clone());
            update_item(&id, |i| i.by = std::mem::take(&mut i.hand_to)).unwrap();
        }
        assert_eq!(by, ["claude-code", "codex-cli", "agy"], "never one that is billed by use");
        stop(&id, &["test"]);
        on();
        assert_eq!(get(&id).status, "held", "a test that fails is not let through");
        assert_eq!(get(&id).diary[0].detail, "agy>claude-code");
        // Only the reviewer: on, and it is kept for the end.
        update_item(&id, |i| i.review = json!({"problems": [{"level": "must", "what": "w", "plain": "p"}]})).unwrap();
        stop(&id, &["review"]);
        on();
        let i = get(&id);
        assert_eq!((i.status.as_str(), i.push_anyway, i.goal.unwrap().left.len()), ("checking", true, 1));
        // The person sends it on: everyone may try again.
        stop(&id, &["test"]);
        act(&json!({"id": id, "action": "mend"})).unwrap();
        assert!(get(&id).tried.is_empty());
        who::pretend(&[]);
    }

    #[test]
    fn what_is_the_persons_stays_with_them() {
        let (_env, _dir) = isolated();
        who::pretend(&["claude-code", "agy"]);
        let id = made("");
        for codes in [&["secret"][..], &["review", "secret"], &["budget"], &["plan"], &["cannot_run"], &["look"], &[]] {
            stop(&id, codes);
            on();
            assert_eq!(get(&id).status, "held", "{codes:?}");
        }
        update_item(&id, |i| (i.status, i.error) = ("failed".into(), Some(note("stopped", "")))).unwrap();
        on();
        assert_eq!(get(&id).status, "failed", "they stopped it");
        let set = |f: &dyn Fn(&mut Project)| change(|b| Ok(f(b.project_mut("p")?))).unwrap();
        stop(&id, &["time"]);
        set(&|p| p.item_minutes = Some(30));
        on();
        assert_eq!(get(&id).status, "held", "their limit");
        stop(&id, &["test"]);
        for mode in ["step", "usual"] {
            set(&|p| p.mode = mode.into());
            on();
            assert_eq!(get(&id).status, "held", "{mode}");
        }
        // They named who does it: nobody else.
        set(&|p| (p.mode, p.agent) = ("go".into(), "agy".into()));
        on();
        assert_eq!(get(&id).hand_to, "agy");
        update_item(&id, |i| i.hand_to.clear()).unwrap();
        stop(&id, &["test"]);
        on();
        assert_eq!(get(&id).status, "held");
        who::pretend(&[]);
    }

    #[test]
    fn a_plan_begins_at_once_unless_a_command_in_it_wants_a_yes() {
        let (_env, _dir) = isolated();
        let plan = |mode: &str, check: &str| {
            let id = made(mode);
            update_item(&id, |i| i.goal.as_mut().unwrap().state = "planning".into()).unwrap();
            let reply = json!({"summary": "s", "test": "npm test", "open": "index.html", "steps": [{"title": "One", "check": check}]}).to_string();
            // No copy yet: only what becomes of the plan is looked at.
            let i = goal::with_plan(&id, &reply).unwrap();
            change(|b| {
                b.projects.clear();
                b.items.clear();
                Ok(())
            })
            .unwrap();
            (i.status, i.goal.unwrap().state)
        };
        let is = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(plan("", "node --test a.test.mjs"), is("queued", "going"));
        assert_eq!(plan("step", "npm test"), is("held", "proposed"));
        assert_eq!(plan("", "git push origin main"), is("held", "proposed"));
        assert_eq!(plan("", "rm -rf /"), is("held", "proposed"));
    }

    #[test]
    fn full_access_is_for_the_persons_own_words_and_ends_in_their_folder() {
        let (_env, root) = isolated();
        let of = |access: &str| Project { access: access.into(), ..Project::default() };
        let own = Item { mine: true, ..Item::default() };
        assert!(full(&of("full"), &own) && !full(&of(""), &own) && !full(&of("ask"), &own));
        assert!(!full(&of("full"), &Item::default()), "somebody else wrote it");
        assert!(!full(&of("full"), &Item { sources: vec!["issue-1".into()], ..own.clone() }));
        let settings = console_tasks::RunSettings { autonomy: tool_risk::Autonomy::Full, ..console_tasks::run_settings() };
        console_tasks::set_run_settings(settings).unwrap();
        assert!(full(&of(""), &own) && !full(&of("ask"), &own));
        assert!(!full(&of(""), &Item::default()));

        let made = fresh::create(&json!({"text": "Adds", "name": "adder", "into": root.path().display().to_string(), "access": "full"})).unwrap();
        let id = made["item"].as_str().unwrap();
        let project = read().unwrap().project(made["id"].as_str().unwrap()).unwrap().clone();
        let push = goal::Goal { steps: vec![goal::Step { check: "git push origin main".into(), ..Default::default() }], ..Default::default() };
        let wipe = goal::Goal { test: "rm -rf /".into(), ..Default::default() };
        assert!(plain(&project, &get(id), &push) && !plain(&project, &get(id), &wipe));
        let (dir, branch, base) = make_worktree(&project, &get(id)).unwrap();
        std::fs::write(Path::new(&dir).join("a.txt"), "1\n").unwrap();
        update_item(id, |i| {
            (i.worktree, i.branch, i.base_commit, i.head) = (dir, branch, base.clone(), base);
            i.status = "checking".into();
            let g = i.goal.as_mut().unwrap();
            g.state = "going".into();
            g.steps = vec![goal::Step { title: "One".into(), ..Default::default() }];
        })
        .unwrap();
        check::check_and_push(None, id).unwrap();
        assert_eq!(get(id).status, "branch");
        on();
        assert_eq!((get(id).status.as_str(), get(id).diary.last().unwrap().code.as_str()), ("done", "kept"));
        assert!(Path::new(&project.path).join("a.txt").exists());

        // More asked for in the conversation: the same, with nobody pressing.
        let more = change(|b| Ok(talk::develop(b, &project.id, "Also b"))).unwrap().id;
        let (dir, branch, base) = make_worktree(&project, &get(&more)).unwrap();
        std::fs::write(Path::new(&dir).join("b.txt"), "1\n").unwrap();
        update_item(&more, |i| {
            (i.worktree, i.branch, i.base_commit, i.head) = (dir, branch, base.clone(), base);
            i.status = "talking".into();
            i.say.clear();
        })
        .unwrap();
        on();
        assert_eq!(get(&more).status, "talking", "only talked so far");
        update_item(&more, |i| i.changed = 1).unwrap();
        change(|b| Ok(b.project_mut(&project.id)?.access = "ask".into())).unwrap();
        on();
        assert_eq!(get(&more).status, "talking", "the person hands it in");
        change(|b| Ok(b.project_mut(&project.id)?.access = "full".into())).unwrap();
        on();
        assert_eq!(get(&more).status, "checking");
        check::check_and_push(None, &more).unwrap();
        on();
        assert_eq!(get(&more).status, "done");
        assert!(Path::new(&project.path).join("b.txt").exists());
        assert_eq!(read().unwrap().talk.last().unwrap().did[0].what, "kept");
    }

    #[test]
    fn a_question_nobody_answers_is_a_no_and_only_here() {
        let (_env, _dir) = isolated();
        let id = made("");
        let at = chrono::Utc::now();
        let ask = |minutes: i64, task: String| json!({"task_id": task, "session_id": "s", "at": (at - chrono::Duration::minutes(minutes)).to_rfc3339(), "approval": {"request_id": "r", "tool_call": {"tool": "bash", "arguments": {"command": "git push"}}}});
        let late = |minutes: i64, task: String| unanswered(&read().unwrap(), &[ask(minutes, task)], at).len();
        assert_eq!(late(60, item_task(&id)), 0, "not at work");
        update_item(&id, |i| i.status = "working".into()).unwrap();
        assert_eq!((late(9, item_task(&id)), late(10, item_task(&id)), late(60, "task_mine".into())), (0, 1, 0));
        update_item(&id, |i| i.unanswered = true).unwrap();
        assert_eq!((late(2, item_task(&id)), late(3, item_task(&id))), (0, 1));
        change(|b| Ok(b.project_mut("p")?.mode = "usual".into())).unwrap();
        assert_eq!(late(600, item_task(&id)), 0, "they said to ask");
        // Whoever asked not to be asked is not waited for, whatever the work.
        change(|b| Ok(b.project_mut("p")?.access = "full".into())).unwrap();
        update_item(&id, |i| (i.goal, i.unanswered) = (None, false)).unwrap();
        assert_eq!((late(9, item_task(&id)), late(10, item_task(&id))), (0, 1));
        update_item(&id, |i| i.mine = false).unwrap();
        assert_eq!(late(600, item_task(&id)), 0, "what a stranger wrote is never taken as theirs");
    }

    #[test]
    fn a_used_up_subscription_is_waited_for() {
        let mut item = Item { by: "agy".into(), ..Item::default() };
        assert!(!when_it_is_back(&mut item, "broken pipe") && !when_it_is_back(&mut item, "not logged in"));
        for _ in 0..WAITS {
            assert!(when_it_is_back(&mut item, "usage limit reached"));
        }
        assert!(!when_it_is_back(&mut item, "usage limit reached"), "not for ever");
        assert_eq!(item.diary.len(), 1, "said once");
    }
}
