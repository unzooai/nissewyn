//! The browser, on loan to a hosted session.
//!
//! An agent run here reaches Unzoo Browser through its own MCP server, a
//! stdio child of the agent. Its calls used to go straight there: the
//! person's approvals judged each one, but nothing tied it to a lease, so
//! there was no taking the browser back from a session short of stopping it,
//! and no record under the task of what was done with it.
//!
//! Now the bridge between the two (`unterm-cli mcp-trim`) says so here before
//! each call ([`begin`]) and after it ([`finish`]). The first call takes the
//! lease; every call presents it. Nobody is asked for it: starting an agent
//! that has the browser is the person's permission, and each call is still
//! judged by the session's approvals before it gets this far. A lease that
//! was taken back is not issued again to the same session.
//!
//! Reads present the lease and are counted by its sequence number; calls
//! that do something are also recorded one by one.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use anyhow::{anyhow, Result};
use serde_json::Value;
use unterm_tasks::{CallSlot, NewLease, Presented, Refusal};

const CAPABILITY: &str = "browser";
/// How long a lease lasts without use; using it extends it.
const TTL_SECONDS: i64 = 15 * 60;
/// Extended when less than this is left.
const RENEW_BELOW_SECONDS: i64 = 5 * 60;

/// Who holds a lease given out here. Not a caller's name: the session's id.
const ACTOR_PREFIX: &str = "session:";

const TAKEN_BACK: &str = "The person has taken the browser back from this session. Do not try to reach it another way: \
do what can be done without it, and say in your reply what is left.";
const PAUSED: &str = "The person has paused the browser for agents. Do what can be done without it, \
and say in your reply what is left.";

struct Held {
    lease_id: String,
    epoch: i64,
    seq: i64,
    open: HashSet<String>,
}

fn held() -> &'static Mutex<HashMap<String, Held>> {
    static HELD: OnceLock<Mutex<HashMap<String, Held>>> = OnceLock::new();
    HELD.get_or_init(|| Mutex::new(HashMap::new()))
}

fn store() -> Result<std::sync::Arc<unterm_tasks::TaskStore>> {
    crate::cockpit::fleet_store::tasks().ok_or_else(|| anyhow!("there is no task store"))
}

/// Whether a call may go to the browser.
#[derive(Clone, Debug, PartialEq)]
pub enum Begun {
    /// Yes; with the record to close afterwards, for a call that does
    /// something.
    Go { lease: String, call: Option<String> },
    /// No, and what to tell the agent.
    Refused(String),
}

/// One browser call of `session` is about to be made.
pub fn begin(session: &str, tool: &str, arguments: &Value) -> Result<Begun> {
    if crate::providers::is_paused(unterm_providers::unzoo::ID) {
        return Ok(Begun::Refused(PAUSED.into()));
    }
    let store = store()?;
    let standing = crate::agent_session::standing(session);
    let mut all = held().lock().unwrap();
    if !all.contains_key(session) {
        let context = standing.as_ref().map(|s| s.context.clone()).unwrap_or_default();
        let lease = store.issue_lease(NewLease {
            provider: unterm_providers::unzoo::ID.into(),
            capability: CAPABILITY.into(),
            actor: Some(format!("{ACTOR_PREFIX}{session}")),
            // The console's id is the store's without its prefix.
            task_id: context.task_id.map(|id| format!("tsk_{}", id.trim_start_matches("tsk_"))),
            step_id: context.step_id,
            ttl_seconds: TTL_SECONDS,
            ..NewLease::default()
        })?;
        all.insert(
            session.to_string(),
            Held { lease_id: lease.id, epoch: lease.epoch, seq: 0, open: HashSet::new() },
        );
    }
    let mine = all.get_mut(session).expect("just put there");

    let lease = store.lease(&mine.lease_id)?.ok_or_else(|| anyhow!("the browser lease is gone"))?;
    if lease.revoked_at.is_some() {
        return Ok(Begun::Refused(TAKEN_BACK.into()));
    }
    let soon = (chrono::Utc::now() + chrono::Duration::seconds(RENEW_BELOW_SECONDS)).to_rfc3339();
    if lease.expires_at <= soon {
        if let Some(renewed) = store.renew_lease(&mine.lease_id, TTL_SECONDS)? {
            mine.epoch = renewed.epoch;
        }
    }
    mine.seq += 1;
    let presented = Presented { lease_id: mine.lease_id.clone(), epoch: mine.epoch, seq: mine.seq };
    match store.use_lease(&presented)? {
        Ok(_) => {}
        Err(Refusal::Revoked) => return Ok(Begun::Refused(TAKEN_BACK.into())),
        Err(refusal) => return Err(anyhow!("the browser lease was not accepted: {refusal:?}")),
    }

    let cwd = standing.as_ref().and_then(|s| s.cwd.as_deref());
    let reads = crate::tool_risk::classify(&format!("mcp__unzoo__{tool}"), arguments, cwd)
        == Some(unterm_gateway::Risk::Read);
    let call = if reads {
        None
    } else {
        match store.begin_call(None, unterm_providers::unzoo::ID, CAPABILITY, tool, Some(&mine.lease_id), arguments)? {
            CallSlot::Fresh(record) => {
                mine.open.insert(record.id.clone());
                Some(record.id)
            }
            // Only a repeated key can answer otherwise, and there is none.
            _ => None,
        }
    };
    Ok(Begun::Go { lease: mine.lease_id.clone(), call })
}

/// The call came back. Only the session that began it can close it.
pub fn finish(session: &str, call: &str, error: Option<&str>) -> Result<()> {
    let mine = held().lock().unwrap().get_mut(session).is_some_and(|held| held.open.remove(call));
    if !mine {
        return Err(anyhow!("no such browser call in this session: {call}"));
    }
    let state = if error.is_some() { "failed" } else { "succeeded" };
    let error: Option<String> = error.map(|text| text.chars().take(500).collect());
    store()?.finish_call(call, state, None, error.as_deref())?;
    Ok(())
}

/// The person takes the browser back from a session that has it. It is not
/// given to the same session again; false when it does not have it now.
pub fn take_back(session: &str) -> Result<bool> {
    let lease = held().lock().unwrap().get(session).map(|mine| mine.lease_id.clone());
    match lease {
        Some(lease) => {
            store()?.revoke_lease(&lease)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// The session is over: its lease with it. A call still out is uncertain --
/// it was made, and nobody heard how it went.
pub fn release(session: &str) {
    let Some(mine) = held().lock().unwrap().remove(session) else { return };
    let Ok(store) = store() else { return };
    for call in &mine.open {
        let _ = store.finish_call(call, "uncertain", None, Some("the session ended before the browser answered"));
    }
    let _ = store.revoke_lease(&mine.lease_id);
}

/// A pause takes every lease back; undoing it gives sessions still running
/// the browser again, under a new one.
pub(crate) fn after_resume() {
    let Ok(store) = store() else { return };
    held().lock().unwrap().retain(|_, held| {
        store.lease(&held.lease_id).ok().flatten().is_some_and(|lease| lease.revoked_at.is_none())
    });
}

/// Whether a call was made by a hosted session. What such a session left
/// unfinished is read from its conversation, step by step; asking about the
/// call as well would be the same question twice.
pub fn is_a_sessions(call: &unterm_tasks::CallRecord) -> bool {
    let Some(lease) = call.lease_id.as_deref() else { return false };
    store()
        .ok()
        .and_then(|store| store.lease(lease).ok().flatten())
        .and_then(|lease| lease.actor)
        .is_some_and(|actor| actor.starts_with(ACTOR_PREFIX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn go(begun: Begun) -> (String, Option<String>) {
        match begun {
            Begun::Go { lease, call } => (lease, call),
            Begun::Refused(why) => panic!("refused: {why}"),
        }
    }

    #[test]
    fn one_lease_per_session_and_a_record_of_what_was_done() {
        let _dir = crate::test_env::IsolatedEnv::new();
        let (lease, read) = go(begin("ags_l1", "browser_a11y_snapshot", &json!({})).unwrap());
        assert_eq!(read, None, "a look is not recorded one by one");
        let (again, call) = go(begin("ags_l1", "browser_click", &json!({"selector": "ref=3"})).unwrap());
        assert_eq!(lease, again);
        let (other, _) = go(begin("ags_l2", "browser_a11y_snapshot", &json!({})).unwrap());
        assert_ne!(lease, other);

        let call = call.expect("a click is recorded");
        assert!(finish("ags_l2", &call, None).is_err(), "another session's call");
        finish("ags_l1", &call, None).unwrap();
        assert!(finish("ags_l1", &call, None).is_err(), "closed once");
        let store = store().unwrap();
        let calls = store.calls_under_lease(&lease).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!((calls[0].method.as_str(), calls[0].state.as_str()), ("browser_click", "succeeded"));
        assert!(is_a_sessions(&calls[0]));
        assert_eq!(store.lease(&lease).unwrap().unwrap().last_seq, 2, "the look was counted");
        release("ags_l1");
        release("ags_l2");
    }

    #[test]
    fn a_browser_taken_back_stays_taken_back() {
        let _dir = crate::test_env::IsolatedEnv::new();
        let (lease, _) = go(begin("ags_l3", "tab_list", &json!({})).unwrap());
        assert!(crate::providers::revoke_lease(&lease).unwrap());
        for _ in 0..2 {
            assert!(matches!(begin("ags_l3", "tab_list", &json!({})).unwrap(), Begun::Refused(_)));
        }
        // Nobody else's.
        go(begin("ags_l4", "tab_list", &json!({})).unwrap());
        release("ags_l3");
        release("ags_l4");
    }

    #[test]
    fn a_lease_runs_on_while_it_is_used_and_ends_with_the_session() {
        let _dir = crate::test_env::IsolatedEnv::new();
        let (lease, _) = go(begin("ags_l5", "tab_list", &json!({})).unwrap());
        let store = store().unwrap();
        // About to lapse: the next use extends it, under the same id.
        let short = store.renew_lease(&lease, 1).unwrap().unwrap();
        let (same, call) = go(begin("ags_l5", "browser_click", &json!({"selector": "ref=1"})).unwrap());
        assert_eq!(same, lease);
        assert!(store.lease(&lease).unwrap().unwrap().expires_at > short.expires_at);

        release("ags_l5");
        assert!(store.lease(&lease).unwrap().unwrap().revoked_at.is_some());
        assert_eq!(store.call_by_id(&call.unwrap()).unwrap().unwrap().state, "uncertain");
    }
}
