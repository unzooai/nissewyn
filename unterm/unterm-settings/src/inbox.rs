//! Everything waiting on the person, in one list, for the console and the
//! phone alike: questions from agents, questions from outside clients, work
//! handed to the person, and steps nobody heard the end of. The shape is
//! [`unterm_services::inbox`]'s; each item is answered where it came from.

use serde_json::{json, Value};
use unterm_services::inbox::{pending, Kind};

use super::server::Response;

/// Everything waiting now, oldest first.
pub fn items() -> Vec<Value> {
    let tasks = super::console_tasks::titles().unwrap_or_default();
    let title_of = |id: &str| tasks.get(id).cloned().map_or(Value::Null, Value::from);
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut out = Vec::new();

    for entry in unterm_services::agent_session::pending_requests() {
        let approval = &entry["approval"];
        let (session, request) = (text(&entry["session_id"]), text(&approval["request_id"]));
        let task = text(&entry["task_id"]).trim_start_matches("tsk_").to_string();
        out.push(pending(
            Kind::Approval,
            &format!("agent:{session}:{request}"),
            Some(&task),
            entry["run_id"].as_str(),
            entry["at"].as_str(),
            json!({"type": "agent", "session_id": session, "request_id": request, "task_id": if task.is_empty() { Value::Null } else { json!(task) }}),
            json!({
                "agent": entry["adapter"],
                "tool": approval["tool_call"]["tool"],
                "description": approval["description"],
                "detail": argument_preview(&approval["tool_call"]["arguments"]),
                "title": title_of(&task),
            }),
        ));
    }

    for record in unterm_mcp::handler::pending_confirmations_list() {
        let Ok(record) = serde_json::to_value(record) else { continue };
        out.push(pending(
            Kind::Approval,
            &format!("input:{}", record["id"]),
            None,
            None,
            record["requested_at"].as_str(),
            json!({"type": "input", "id": record["id"]}),
            json!({
                "agent": record["agent"],
                "method": record["method"],
                "detail": record["input_preview"],
                "risk": record["risk"],
            }),
        ));
    }

    for handover in super::console_tasks::waiting_handovers().unwrap_or_default() {
        let (session, id, task) = (text(&handover["session_id"]), text(&handover["id"]), text(&handover["task_id"]));
        out.push(pending(
            Kind::Question,
            &format!("handover:{session}:{id}"),
            Some(&task),
            handover["run_id"].as_str(),
            handover["at"].as_str(),
            json!({"type": "handover", "session_id": session, "handover_id": id, "task_id": task}),
            json!({"title": handover["title"], "what": handover["what"], "tab_id": handover["tab_id"]}),
        ));
    }

    for step in super::console_tasks::lost_work().unwrap_or_default() {
        let (task, run, path) = (text(&step["task_id"]), text(&step["run_id"]), text(&step["path"]));
        out.push(pending(
            Kind::Reconcile,
            &format!("step:{run}:{path}"),
            Some(&task),
            Some(&run),
            step["at"].as_str(),
            json!({"type": "step", "task_id": task, "run_id": run, "path": path}),
            json!({
                "title": step["title"], "verb": step["verb"], "target": step["target"],
                "commit": step["commit"], "agent": step["agent"],
            }),
        ));
    }

    let lost = unterm_services::cockpit::fleet_store::tasks().and_then(|store| store.lost_calls().ok()).unwrap_or_default();
    for call in lost.into_iter().filter(|call| !unterm_services::browser_lease::is_a_sessions(call)) {
        out.push(pending(
            Kind::Reconcile,
            &format!("call:{}", call.id),
            None,
            None,
            Some(&call.created_at),
            json!({"type": "call", "call_id": call.id}),
            json!({"provider": call.provider, "method": call.method}),
        ));
    }

    for item in super::dev_work::waiting() {
        out.push(pending(
            Kind::Question,
            item["id"].as_str().unwrap_or_default(),
            None,
            None,
            item["at"].as_str(),
            json!({"type": "dev", "project": item["project"], "item": item["item"], "what": item["what"]}),
            json!({"title": item["title"], "project": item["name"], "holds": item["holds"], "ask": item["ask"], "count": item["count"], "plan": item["plan"]}),
        ));
    }

    out.sort_by(|a, b| a["created_at"].as_str().cmp(&b["created_at"].as_str()));
    out
}

/// GET /api/inbox. Reading it counts as someone watching: a question from an
/// outside client waits to be answered here instead of being refused.
pub fn api_list() -> Response {
    unterm_mcp::handler::note_console_watching();
    Response::ok_json(json!({"items": items()}))
}

/// `{source, happened}`: what the person found when they looked at a step
/// whose end nobody heard. Never assumed: without `happened` it is refused.
pub fn api_settle(body: &[u8]) -> Response {
    let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let source = &body["source"];
    let Some(happened) = body["happened"].as_bool() else {
        return Response::err(400, "Bad Request", "happened is required: true or false");
    };
    let settled = match (source["type"].as_str(), source["run_id"].as_str(), source["path"].as_str(), source["call_id"].as_str()) {
        (Some("step"), Some(run), Some(path), _) => super::console_tasks::settle_step(run, path, happened),
        (Some("call"), _, _, Some(call)) => {
            unterm_services::providers::settle(call, happened, "the person looked").map(|_| ())
        }
        _ => return Response::err(400, "Bad Request", "source is a step or a call from the inbox"),
    };
    match settled {
        Ok(()) => Response::ok_json(json!({"settled": true, "happened": happened})),
        Err(e) => Response::err(409, "Conflict", &format!("{e:#}")),
    }
}

/// The part of a tool call a person decides on: the command, the file or the
/// address, short enough for a phone.
pub(crate) fn argument_preview(arguments: &Value) -> Value {
    let pick = ["command", "cmd", "file_path", "path", "url", "query", "prompt", "input"]
        .iter()
        .find_map(|key| arguments.get(*key).and_then(Value::as_str).map(str::to_string));
    let text = match pick {
        Some(text) => text,
        None if arguments.is_null() => return Value::Null,
        None => arguments.to_string(),
    };
    let mut short: String = text.chars().take(400).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    json!(short)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_settled_by_default() {
        assert_eq!(api_settle(br#"{"source": {"type": "call", "call_id": "x"}}"#).status, 400);
        assert_eq!(api_settle(br#"{"source": {"type": "agent"}, "happened": true}"#).status, 400);
    }
}
