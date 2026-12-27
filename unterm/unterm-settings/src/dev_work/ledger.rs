//! What the work on code projects costs, run by run, and where it has to
//! stop: a day's total for everything, a day's for one project, and one
//! piece of work's.

use std::io::Write;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{now, state, Book, Item};
use crate::usage;

const FILE: &str = "dev/ledger.jsonl";
/// Rewritten without the oldest half once it is larger.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Entry {
    pub at: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub item: String,
    /// read | code | review | talk | compare | plan | grow
    pub stage: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub tokens: u64,
    #[serde(default)]
    pub cost: Option<f64>,
    #[serde(default)]
    pub ok: bool,
}

/// Which part of whose work a task was, by its id.
fn part_of(book: &Book, task: &str) -> Option<(String, String, &'static str)> {
    let task = task.trim_start_matches("tsk_");
    if let Some(rest) = task.strip_prefix("dev-item-") {
        let (id, stage) = match rest.strip_suffix("-review") {
            Some(id) => (id, "review"),
            None => (rest, "code"),
        };
        let project = book.items.iter().find(|i| i.id == id).map(|i| i.project.clone()).unwrap_or_default();
        return Some((project, id.to_string(), stage));
    }
    let rest = task.strip_prefix("dev-")?;
    let project = book.projects.iter().find(|p| rest.starts_with(&format!("{}-", p.id)))?;
    let stage = match &rest[project.id.len() + 1..] {
        "read" => "read",
        s if s.starts_with("talk") => "talk",
        s if s.starts_with("pull") => "review",
        s if s.starts_with("grow") => "grow",
        _ => "compare",
    };
    Some((project.id.clone(), String::new(), stage))
}

/// A run of ours ended: written down.
pub(crate) fn spent(task: &str, detail: &Value, ok: bool) {
    let done = (|| -> Result<()> {
        let book = super::read()?;
        let Some((project, item, stage)) = part_of(&book, task) else { return Ok(()) };
        let entry = Entry {
            at: now(),
            project,
            item: item.clone(),
            stage: stage.into(),
            agent: detail["agent"].as_str().unwrap_or_default().into(),
            model: detail["model"].as_str().unwrap_or_default().into(),
            tokens: usage::tokens_of(detail),
            cost: usage::cost_of(detail),
            ok,
        };
        write(&entry)?;
        if !item.is_empty() && entry.tokens > 0 {
            super::update_item(&item, |i| i.tokens += entry.tokens)?;
        }
        Ok(())
    })();
    if let Err(e) = done {
        log::warn!("dev work: what {task} used was not written down: {e:#}");
    }
}

fn write(entry: &Entry) -> Result<()> {
    let path = state(FILE)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let text = std::fs::read_to_string(&path)?;
        let lines: Vec<&str> = text.lines().collect();
        std::fs::write(&path, lines[lines.len() / 2..].join("\n") + "\n")?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{}", serde_json::to_string(entry)?)?;
    Ok(())
}

pub(super) fn entries() -> Vec<Entry> {
    let text = state(FILE).ok().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn today(entries: &[Entry], project: Option<&str>) -> u64 {
    let day = chrono::Local::now().date_naive();
    entries
        .iter()
        .filter(|e| project.is_none_or(|p| e.project == p) && usage::on_day(&e.at, day))
        .map(|e| e.tokens)
        .sum()
}

/// Which budget is used up for this item, if any. Nought means no limit.
pub(super) fn over(book: &Book, item: &Item, entries: &[Entry]) -> Option<&'static str> {
    let project = book.projects.iter().find(|p| p.id == item.project)?;
    let past = |limit: u64, used: u64| limit > 0 && used >= limit;
    if past(project.item_tokens, item.tokens) {
        Some("item")
    } else if past(project.tokens_per_day, today(entries, Some(&project.id))) {
        Some("project")
    } else if past(book.tokens_per_day, today(entries, None)) {
        Some("all")
    } else {
        None
    }
}

/// The last thirty days, by project, by stage and by agent.
pub(super) fn view(project: Option<&str>) -> Value {
    let all = entries();
    let since = chrono::Utc::now() - chrono::Duration::days(30);
    let recent: Vec<&Entry> = all
        .iter()
        .filter(|e| project.is_none_or(|p| e.project == p))
        .filter(|e| super::time(&e.at).is_some_and(|t| t >= since))
        .collect();
    let by = |key: fn(&Entry) -> &str| {
        let mut sums: std::collections::BTreeMap<&str, (u64, f64, usize)> = Default::default();
        for e in &recent {
            let sum = sums.entry(key(e)).or_default();
            sum.0 += e.tokens;
            sum.1 += e.cost.unwrap_or(0.0);
            sum.2 += 1;
        }
        json!(sums.iter().map(|(k, (t, c, n))| json!({"key": k, "tokens": t, "cost": c, "runs": n})).collect::<Vec<_>>())
    };
    json!({
        "today": today(&all, project),
        "days": 30,
        "projects": by(|e| &e.project),
        "stages": by(|e| &e.stage),
        "agents": by(|e| &e.agent),
        "cost_unknown": recent.iter().filter(|e| e.cost.is_none()).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::super::{change, Project};
    use super::*;

    #[test]
    fn what_was_used_is_counted_for_whom_and_stops_at_the_limit() {
        let (_env, _dir) = isolated();
        change(|b| {
            b.projects.push(Project { id: "p1".into(), item_tokens: 100, ..Project::default() });
            b.items.push(Item { id: "a1".into(), project: "p1".into(), ..Item::default() });
            Ok(())
        })
        .unwrap();
        let detail = json!({"agent": "codex-cli", "usage": {"input_tokens": 50, "output_tokens": 10}});
        spent("dev-item-a1", &detail, true);
        spent("dev-p1-read", &detail, true);
        spent("task-of-the-person", &detail, true);
        let all = entries();
        assert_eq!(all.iter().map(|e| (e.stage.as_str(), e.project.as_str())).collect::<Vec<_>>(), [("code", "p1"), ("read", "p1")]);
        let used = all[0].tokens;
        assert!(used >= 60);
        let mut book = super::super::read().unwrap();
        assert_eq!(over(&book, &book.items[0], &all), None);
        spent("dev-item-a1-review", &detail, true);
        book = super::super::read().unwrap();
        assert_eq!(over(&book, &book.items[0], &entries()), Some("item"));
        book.projects[0].item_tokens = 0;
        book.projects[0].tokens_per_day = 100;
        assert_eq!(over(&book, &book.items[0], &entries()), Some("project"));
        book.projects[0].tokens_per_day = 0;
        assert_eq!(over(&book, &book.items[0], &entries()), None);
        book.tokens_per_day = 1;
        assert_eq!(over(&book, &book.items[0], &entries()), Some("all"));
        assert_eq!(view(Some("p1"))["stages"].as_array().unwrap().len(), 3);
    }
}
