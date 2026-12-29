//! Which agent does what. Whatever the person has a subscription for is
//! enough: every part of the work can be done by any agent that is installed
//! and signed in, and when one is used up another goes on.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Book, Project};
use crate::{agent_run, console_tasks, local_agents, usage};

/// Best known here first. All of them can be started without tools and with
/// their shell off.
pub(super) const AGENTS: &[&str] = &["claude-code", "codex-cli", "opencode", "agy", "api"];

/// How long one that said it is used up is left alone.
const REST: Duration = Duration::from_secs(30 * 60);
const REMEMBERED: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Role {
    /// Reads what strangers wrote; has no tools.
    Reader,
    Coder,
    /// Goes over a change; has no tools.
    Reviewer,
}

type Times = Mutex<HashMap<String, (Instant, bool)>>;

fn seen() -> &'static Times {
    static SEEN: OnceLock<Times> = OnceLock::new();
    SEEN.get_or_init(Default::default)
}

fn resting() -> &'static Mutex<HashMap<String, Instant>> {
    static RESTING: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    RESTING.get_or_init(Default::default)
}

/// Installed, and not known to be signed out.
fn usable(agent: &str) -> bool {
    if let Some((at, yes)) = seen().lock().unwrap_or_else(|e| e.into_inner()).get(agent) {
        if at.elapsed() < REMEMBERED {
            return *yes;
        }
    }
    let yes = !matches!(local_agents::signed_in(agent), Some((false, _)))
        && agent_run::session_command(agent, &serde_json::json!({"hosted": true})).is_ok();
    seen().lock().unwrap_or_else(|e| e.into_inner()).insert(agent.to_string(), (Instant::now(), yes));
    yes
}

/// Google's terms for a personal subscription are read more than one way
/// about work nobody sits in front of, and what is at stake is the person's
/// own account: agy is used here once they have read that and said yes, or
/// when it runs on a key of their own.
pub(super) fn may_use_agy(book: &Book) -> bool {
    book.google_accepted || ["GEMINI_API_KEY", "GOOGLE_API_KEY"].iter().any(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()))
}

/// It cannot work just now: leave it alone for a while. False when the
/// failure says nothing of the kind.
pub(super) fn used_up(agent: &str, error: &str) -> bool {
    if usage::unavailable(error).is_none() {
        return false;
    }
    resting().lock().unwrap_or_else(|e| e.into_inner()).insert(agent.to_string(), Instant::now());
    true
}

fn rests(agent: &str) -> bool {
    resting().lock().unwrap_or_else(|e| e.into_inner()).get(agent).is_some_and(|at| at.elapsed() < REST)
}

/// Whether this one could do the writing now.
pub(super) fn can_write(book: &Book, agent: &str) -> bool {
    !agent.is_empty() && agent_run::supports_governed(agent) && (agent != "agy" || may_use_agy(book)) && !rests(agent) && usable(agent)
}

fn pick<'a>(wanted: impl Iterator<Item = &'a str>, fits: impl Fn(&str) -> bool) -> Option<String> {
    let mut wanted: Vec<&str> = wanted.filter(|a| !a.is_empty()).collect();
    wanted.extend(AGENTS);
    wanted.into_iter().find(|a| fits(a)).map(str::to_string)
}

/// Who does this part of the project's work now: the one the person named,
/// the one to fall back on, the one they use elsewhere, then whichever there
/// is. The named one all the same when nobody can, so what is said is about
/// the one they know.
pub(super) fn choose(book: &Book, project: &Project, role: Role) -> String {
    let runs = console_tasks::run_settings();
    let named = match role {
        Role::Reader => project.reader.as_str(),
        Role::Coder => project.agent.as_str(),
        Role::Reviewer => project.reviewer.as_str(),
    };
    let google = may_use_agy(book);
    let fits = |agent: &str| {
        if role == Role::Coder {
            return can_write(book, agent);
        }
        agent_run::supports_text_only(agent) && (agent != "agy" || google) && !rests(agent) && usable(agent)
    };
    // A second pair of eyes sees more than the same pair again.
    if role == Role::Reviewer && named.is_empty() {
        let coder = choose(book, project, Role::Coder);
        let other = AGENTS.iter().find(|a| **a != coder && fits(a) && **a != "opencode");
        if let Some(other) = other {
            return other.to_string();
        }
    }
    let first = if named.is_empty() { runs.agent.as_str() } else { named };
    let wanted = [named, project.fallback.as_str(), runs.agent.as_str(), runs.fallback_agent.as_str()];
    pick(wanted.into_iter(), fits).unwrap_or_else(|| first.to_string())
}

/// What the console offers and says about each.
pub(super) fn view(book: &Book) -> serde_json::Value {
    let google = may_use_agy(book);
    let all: Vec<serde_json::Value> = AGENTS
        .iter()
        .map(|a| serde_json::json!({"id": a, "usable": usable(a), "resting": rests(a), "allowed": *a != "agy" || google}))
        .collect();
    serde_json::json!(all)
}

#[cfg(test)]
pub(super) fn pretend(agents: &[&str]) {
    let far = Instant::now() + Duration::from_secs(3_600);
    let mut seen = seen().lock().unwrap();
    for agent in AGENTS {
        seen.insert(agent.to_string(), (far, agents.contains(agent)));
    }
    resting().lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::*;

    #[test]
    fn any_one_subscription_is_enough_and_another_goes_on_when_it_is_used_up() {
        let (_env, _dir) = isolated();
        let mut book = Book::default();
        let project = Project::default();
        for only in ["claude-code", "codex-cli", "opencode", "api"] {
            pretend(&[only]);
            for role in [Role::Reader, Role::Coder, Role::Reviewer] {
                assert_eq!(choose(&book, &project, role), only, "{role:?}");
            }
        }
        // Google's: once the person said yes.
        pretend(&["agy"]);
        std::env::remove_var("GEMINI_API_KEY");
        std::env::remove_var("GOOGLE_API_KEY");
        assert_ne!(choose(&book, &project, Role::Coder), "agy");
        book.google_accepted = true;
        assert_eq!(choose(&book, &project, Role::Coder), "agy");

        pretend(&["claude-code", "codex-cli"]);
        assert_eq!(choose(&book, &project, Role::Reviewer), "codex-cli", "not the one who wrote it");
        assert!(!used_up("claude-code", "the tests failed"));
        assert!(used_up("claude-code", "You've hit your usage limit"));
        assert_eq!(choose(&book, &project, Role::Coder), "codex-cli");
        let named = Project { agent: "claude-code".into(), ..Project::default() };
        assert_eq!(choose(&book, &named, Role::Coder), "codex-cli");
        assert!(used_up("codex-cli", "usage limit reached"));
        assert_eq!(choose(&book, &named, Role::Coder), "claude-code", "nobody left: the one they know is named");
        pretend(&[]);
    }
}
