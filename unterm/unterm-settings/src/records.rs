//! 设置 › 数据 › 运行记录：what runs left behind, how long copies stay, and
//! handing one task's record to somebody else.
//!
//! Everything here is behind the console's token. Nothing leaves this
//! computer: an export is a folder the person chose.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use unterm_services::artifacts::{self, Policy};
use unterm_tasks::NewArtifact;

use super::console_tasks::{Output, task_key};
use super::server::Response;

/// Larger files stay where the run wrote them and are not copied.
const MAX_COPY: u64 = 50 * 1024 * 1024;

/// Keep a copy of each file a run made, under its hash, so that what the run
/// produced can still be shown after the file is edited.
pub(crate) fn keep(dir: &Path, outputs: &[Output], task: &str, step: &str) -> Vec<Value> {
    outputs
        .iter()
        .map(|output| {
            let mut entry = json!(output);
            if output.size > MAX_COPY {
                return entry;
            }
            let spec = NewArtifact {
                task_id: Some(task.to_string()),
                step_id: Some(step.to_string()),
                origin: "console.run".into(),
                name: Some(output.path.clone()),
                ..NewArtifact::default()
            };
            match artifacts::put_file(dir.join(&output.path), spec) {
                Ok(artifact) => {
                    entry["artifact_id"] = json!(artifact.id);
                    entry["sha256"] = json!(artifact.sha256);
                }
                Err(error) => log::warn!("no copy kept of {}: {error:#}", output.path),
            }
            entry
        })
        .collect()
}

/// A task the person deleted takes its copies with it.
pub(crate) fn forget_task(task: &str) {
    let kept = unterm_services::cockpit::fleet_store::tasks().map(|store| store.artifacts_for_task(task));
    let Some(Ok(kept)) = kept else { return };
    for artifact in kept {
        if let Err(error) = artifacts::forget(&artifact.id) {
            log::warn!("could not delete the copy {}: {error:#}", artifact.id);
        }
    }
}

fn parse(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or(Value::Null)
}

fn text<'a>(body: &'a Value, key: &str) -> Result<&'a str, Response> {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| Response::err(400, "Bad Request", &format!("{key} is required")))
}

fn answer(result: anyhow::Result<Value>) -> Response {
    match result {
        Ok(value) => Response::ok_json(value),
        Err(error) => Response::err(400, "Bad Request", &format!("{error:#}")),
    }
}

fn policy_of(body: &Value) -> Policy {
    Policy {
        quota_bytes: body.get("quota_mb").and_then(Value::as_i64).unwrap_or(0).saturating_mul(1024 * 1024),
        keep_days: body.get("keep_days").and_then(Value::as_i64),
    }
}

fn overview() -> anyhow::Result<Value> {
    Ok(json!({
        "usage": artifacts::usage()?,
        "policy": artifacts::policy(),
        "audit": unterm_services::audit_store::verify_chain(),
    }))
}

/// GET /api/records
pub(crate) fn api_overview() -> Response {
    answer(overview())
}

/// POST /api/records/impact — `{quota_mb, keep_days?}`: what it would delete.
pub(crate) fn api_impact(body: &[u8]) -> Response {
    answer(artifacts::impact(&policy_of(&parse(body))).map(|found| {
        json!({"copies": found.artifacts.len(), "bytes": found.bytes, "tasks": found.tasks.len()})
    }))
}

/// POST /api/records/policy — the same body, carried out.
pub(crate) fn api_policy(body: &[u8]) -> Response {
    answer(artifacts::set_policy(policy_of(&parse(body))).and_then(|()| artifacts::tidy()).and_then(|_| overview()))
}

/// POST /api/records/task — `{task_id}`: each copy and where it came from.
pub(crate) fn api_task(body: &[u8]) -> Response {
    let body = parse(body);
    let id = match text(&body, "task_id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    answer((|| {
        let store = unterm_services::cockpit::fleet_store::tasks().ok_or_else(|| anyhow::anyhow!("there is no task store"))?;
        let kept = store.artifacts_for_task(task_key(id)?.as_str())?;
        let traced = kept.iter().map(|artifact| artifacts::trace(&artifact.id)).collect::<anyhow::Result<Vec<_>>>()?;
        Ok(json!({"artifacts": traced}))
    })())
}

/// POST /api/records/export — `{task_id, folder}`: a new folder inside it.
pub(crate) fn api_export(body: &[u8]) -> Response {
    let body = parse(body);
    let (id, folder) = match (text(&body, "task_id"), text(&body, "folder")) {
        (Ok(id), Ok(folder)) => (id, PathBuf::from(folder)),
        (Err(response), _) | (_, Err(response)) => return response,
    };
    answer((|| {
        anyhow::ensure!(folder.is_absolute() && folder.is_dir(), "{} is not a folder", folder.display());
        let task = task_key(id)?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let destination = folder.join(format!("nissewyn-record-{stamp}"));
        anyhow::ensure!(!destination.exists(), "{} is already there", destination.display());
        let manifest = unterm_services::evidence::export(task.as_str(), &destination)?;
        Ok(json!({"folder": destination.display().to_string(), "counts": manifest["counts"]}))
    })())
}

/// POST /api/records/verify — `{folder}`: whether an export is unchanged.
pub(crate) fn api_verify(body: &[u8]) -> Response {
    let body = parse(body);
    let folder = match text(&body, "folder") {
        Ok(folder) => folder,
        Err(response) => return response,
    };
    answer(unterm_services::evidence::verify(folder).map(|verdict| json!(verdict)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(response: Response) -> Value {
        serde_json::from_slice(&response.body).unwrap()
    }

    #[test]
    fn a_runs_files_are_kept_traced_exported_and_go_with_the_task() {
        let _env = crate::test_env::EnvGuard::new();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", home.path());
        std::env::set_var("UNTERM_TASKS_DB", home.path().join("tasks.db"));
        std::env::set_var("UNTERM_AUDIT_DIR", home.path().join("audit"));
        unterm_services::cockpit::fleet_store::reset_for_tests();
        let store = unterm_services::cockpit::fleet_store::tasks().unwrap();
        let task = store.create_task_as(task_key("task-9").unwrap(), "console", "report", json!({"console_id": "task-9"})).unwrap();
        let run = store.start_run(&task.id).unwrap();
        let step = store.request_step(&run.id, "agent", None).unwrap().step().clone();

        let work = tempfile::tempdir().unwrap();
        std::fs::write(work.path().join("report.md"), "# one").unwrap();
        let since = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        let outputs = super::super::console_tasks::outputs_since(work.path(), since);
        let kept = keep(work.path(), &outputs, task.id.as_str(), step.id.as_str());
        assert!(kept[0]["artifact_id"].is_string() && kept[0]["path"] == "report.md", "{kept:?}");
        // The person goes on editing; the copy is what the run made.
        std::fs::write(work.path().join("report.md"), "# two").unwrap();

        let traced = read(api_task(br#"{"task_id":"task-9"}"#));
        let first = &traced["artifacts"][0];
        assert_eq!(first["intact"], true, "{traced}");
        assert_eq!(first["step"]["run_id"], run.id.as_str());
        assert_eq!(first["task"]["title"], "report");

        unterm_services::audit_store::append(&json!({"event": "x", "task_id": "task-9"}));
        let out = tempfile::tempdir().unwrap();
        let ask = json!({"task_id": "task-9", "folder": out.path()}).to_string();
        let exported = read(api_export(ask.as_bytes()));
        assert_eq!(exported["counts"]["artifacts"], 1, "{exported}");
        let folder = exported["folder"].as_str().unwrap().to_string();
        let record = std::fs::read_to_string(Path::new(&folder).join("task.json")).unwrap();
        let record: Value = serde_json::from_str(&record).unwrap();
        assert_eq!(record["audit"].as_array().unwrap().len(), 1, "the trail names it as the console does");
        let check = json!({"folder": folder}).to_string();
        assert_eq!(read(api_verify(check.as_bytes()))["intact"], true);
        std::fs::write(Path::new(&folder).join("task.json"), "{}").unwrap();
        assert_eq!(read(api_verify(check.as_bytes()))["intact"], false);

        assert_eq!(read(api_overview())["audit"]["intact"], true);
        // The run is still going, so even the tightest rule leaves it alone.
        assert_eq!(read(api_impact(br#"{"quota_mb":0}"#))["copies"], 0);
        store.finish_run(&run.id, unterm_tasks::State::Succeeded, run.version).unwrap();
        assert_eq!(read(api_impact(br#"{"quota_mb":0}"#))["copies"], 1, "its run ended, though a console task never does");
        assert_eq!(api_policy(br#"{"quota_mb":1}"#).status, 400);

        forget_task(task.id.as_str());
        assert!(store.artifacts_for_task(task.id.as_str()).unwrap().is_empty());
        assert_eq!(artifacts::usage().unwrap().blobs, 0, "the bytes went too");
    }
}
