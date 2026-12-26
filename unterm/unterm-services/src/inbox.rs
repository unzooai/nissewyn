//! One shape for everything waiting on the person: `contracts/v0`'s
//! InboxItem.
//!
//! An item is a view of the thing that is waiting -- a question, a
//! hand-over, a step nobody heard the end of -- made when somebody looks.
//! Nothing is stored here: what is waiting is known by the thing itself, and
//! once that is settled its item is no longer listed. A second copy could
//! only disagree with it.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// May this be done?
    Approval,
    /// Something only the person can do or say.
    Question,
    /// It may or may not have happened; somebody has to look.
    Reconcile,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Approval => "approval",
            Kind::Question => "question",
            Kind::Reconcile => "reconcile",
        }
    }
}

/// A contract id (`<prefix>_` and 26 characters) for something this runtime
/// names its own way. The same thing always gets the same id.
pub fn contract_id(prefix: &str, own: &str) -> String {
    const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let hash = Sha256::digest(format!("{prefix}\n{own}").as_bytes());
    let id: String = hash.iter().take(26).map(|b| LETTERS[usize::from(*b & 31)] as char).collect();
    format!("{prefix}_{id}")
}

/// The contract's timestamps are UTC; ours are sometimes local.
fn utc(at: Option<&str>) -> String {
    at.and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .map_or_else(chrono::Utc::now, |at| at.with_timezone(&chrono::Utc))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// One waiting item. `own_id` names what is waiting; `task` and `run` are
/// this runtime's ids. `source` is how to answer it, `view` what to show:
/// both are ours, beside what the contract asks for.
pub fn pending(
    kind: Kind,
    own_id: &str,
    task: Option<&str>,
    run: Option<&str>,
    at: Option<&str>,
    source: Value,
    view: Value,
) -> Value {
    let named = |prefix: &str, id: Option<&str>| match id.filter(|id| !id.is_empty()) {
        Some(id) => json!(contract_id(prefix, id)),
        None => Value::Null,
    };
    let source_ref = match kind {
        Kind::Approval => contract_id("approval", own_id),
        _ => own_id.to_string(),
    };
    json!({
        "schema_version": "inbox_item.v0",
        "inbox_item_id": contract_id("inbox", own_id),
        "task_id": named("task", task),
        "run_id": named("run", run),
        "kind": kind.as_str(),
        "source_ref": source_ref,
        "state": "pending",
        "attention_route": "default",
        "created_at": utc(at),
        "resolved_at": null,
        "source": source,
        "view": view,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_keeps_to_the_contract_with_or_without_a_task() {
        for kind in [Kind::Approval, Kind::Question, Kind::Reconcile] {
            for (task, run) in [(Some("task-1"), Some("run-1")), (None, None), (Some(""), None)] {
                let item = pending(kind, "agent:ags_1:7", task, run, Some("2026-12-26T21:00:00+08:00"), json!({}), json!({}));
                crate::test_contracts::check("task/inbox-item", &item);
                assert_eq!(item["created_at"], "2026-12-26T13:00:00.000Z");
            }
        }
    }

    #[test]
    fn the_same_thing_has_one_item_and_another_has_another() {
        let id = |own: &str| pending(Kind::Question, own, None, None, None, json!({}), json!({}))["inbox_item_id"].clone();
        assert_eq!(id("a"), id("a"));
        assert_ne!(id("a"), id("b"));
    }
}
