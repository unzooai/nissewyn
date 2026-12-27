//! How much may be spent in a day, and who goes on when an agent cannot.
//!
//! The limits are the person's: runs a day, tokens a day (as the agents
//! report them at the end of each run), and how many tasks run on their own
//! at once. What starts by itself waits when one is reached, keeping what
//! set it off; what the person starts is refused with the reason, so nothing
//! goes on spending unseen.
//!
//! When an agent cannot work -- signed out, its plan used up, its service
//! overloaded -- and the person named another to take over, the same task
//! goes on with that one. Two agents share no conversation, so the second is
//! told what was asked and what was done ([`handoff`]), and the run says who
//! changed, why, and what was lost.

use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Zero: no limit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default)]
    pub runs_per_day: u64,
    #[serde(default)]
    pub tokens_per_day: u64,
    /// US dollars, as the agents price their own runs.
    #[serde(default)]
    pub cost_per_day: f64,
    /// Of the tasks that start on their own.
    #[serde(default)]
    pub at_once: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Spent {
    pub runs: u64,
    pub tokens: u64,
    /// US dollars, for the runs whose agent said.
    pub cost: f64,
    /// Finished runs whose agent did not say what they cost.
    pub cost_unknown: u64,
    /// Running now.
    pub running: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reached {
    Runs,
    Tokens,
    Cost,
}

impl Limits {
    pub fn reached(&self, spent: &Spent) -> Option<Reached> {
        if self.runs_per_day > 0 && spent.runs >= self.runs_per_day {
            return Some(Reached::Runs);
        }
        if self.tokens_per_day > 0 && spent.tokens >= self.tokens_per_day {
            return Some(Reached::Tokens);
        }
        (self.cost_per_day > 0.0 && spent.cost >= self.cost_per_day).then_some(Reached::Cost)
    }

    /// Room for one more that starts on its own.
    pub fn has_room(&self, spent: &Spent) -> bool {
        self.at_once == 0 || spent.running < self.at_once
    }
}

/// Tokens an agent reported for a run: what went in and came out. Cached
/// input is left out: some report it apart, some inside the input.
pub fn tokens_of(detail: &Value) -> u64 {
    let usage = &detail["usage"];
    ["input_tokens", "output_tokens"].iter().filter_map(|key| usage[*key].as_u64()).sum()
}

/// What an agent said a run cost, in US dollars. `None`: it did not say.
pub fn cost_of(detail: &Value) -> Option<f64> {
    detail["usage"]["cost_micros"].as_u64().map(|micros| micros as f64 / 1e6)
}

pub fn on_day(started_at: &str, day: NaiveDate) -> bool {
    DateTime::parse_from_rfc3339(started_at).is_ok_and(|at| at.with_timezone(&Local).date_naive() == day)
}

/// Why this agent cannot work, when the failure is about the agent and not
/// about the task.
pub fn unavailable(error: &str) -> Option<&'static str> {
    let text = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&["not logged in", "/login", "log in again", "unauthorized", "authentication", "invalid api key", "invalid_api_key", "token expired", "oauth token"]) {
        return Some("signed_out");
    }
    if has(&["usage limit", "rate limit", "rate_limit", "quota", "insufficient balance", "credit balance", "limit reached", "too many requests"]) {
        return Some("used_up");
    }
    if has(&["overloaded", "service unavailable", "model is not available", "model_not_found", "bad gateway"]) {
        return Some("overloaded");
    }
    if has(&["not installed", "could not be found", "program not found", "no such file"]) {
        return Some("not_installed");
    }
    None
}

fn clip(text: &str, max: usize) -> String {
    let mut out: String = text.trim().chars().take(max).collect();
    if out.chars().count() < text.trim().chars().count() {
        out.push('…');
    }
    out
}

/// What an agent taking over a task is told of what came before it: the last
/// turns, short. `turns` are run details, oldest first.
pub fn handoff(turns: &[Value]) -> Option<String> {
    let told: Vec<String> = turns
        .iter()
        .rev()
        .take(6)
        .rev()
        .filter_map(|turn| {
            let asked = turn["prompt"].as_str().filter(|p| !p.trim().is_empty())?;
            let mut lines = vec![format!("Asked: {}", clip(asked, 1500))];
            let steps: Vec<String> = turn["activity"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|step| Some(format!("{} {}", step["verb"].as_str()?, clip(step["target"].as_str().unwrap_or(""), 160))))
                .collect();
            let from = steps.len().saturating_sub(15);
            if !steps.is_empty() {
                lines.push(format!("Steps taken: {}", steps[from..].join("; ")));
            }
            match turn["reply"].as_str().filter(|r| !r.trim().is_empty()) {
                Some(reply) => lines.push(format!("Answered: {}", clip(reply, 2000))),
                None => lines.push("It ended without an answer.".into()),
            }
            Some(lines.join("\n"))
        })
        .collect();
    if told.is_empty() {
        return None;
    }
    Some(format!(
        "(Note from the app: another agent worked on this task before you. You do not have its conversation, only this summary, and the files in the folder. \
Check what is really done before you repeat a step, above all one that sends or changes something outside this computer.\n<earlier>\n{}\n</earlier>)",
        told.join("\n\n").replace("</earlier>", "< /earlier>")
    ))
}

pub fn view(limits: &Limits, spent: &Spent) -> Value {
    json!({"limits": limits, "today": spent, "reached": limits.reached(spent)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_stops_at_the_limit_and_none_never_does() {
        let spent = Spent { runs: 3, tokens: 1000, running: 2, cost: 1.5, cost_unknown: 1 };
        assert_eq!(Limits::default().reached(&spent), None);
        assert!(Limits::default().has_room(&spent));
        assert_eq!(Limits { runs_per_day: 3, ..Limits::default() }.reached(&spent), Some(Reached::Runs));
        assert_eq!(Limits { runs_per_day: 4, tokens_per_day: 1000, at_once: 2, ..Limits::default() }.reached(&spent), Some(Reached::Tokens));
        assert_eq!(Limits { cost_per_day: 1.5, ..Limits::default() }.reached(&spent), Some(Reached::Cost));
        assert_eq!(Limits { cost_per_day: 1.6, ..Limits::default() }.reached(&spent), None);
        assert!(!Limits { at_once: 2, ..Limits::default() }.has_room(&spent));
    }

    #[test]
    fn a_failure_of_the_agent_is_told_from_one_of_the_task() {
        assert_eq!(unavailable("Invalid API key · Please run /login"), Some("signed_out"));
        assert_eq!(unavailable("Claude AI usage limit reached|1766800000"), Some("used_up"));
        assert_eq!(unavailable("API Error: 529 Overloaded"), Some("overloaded"));
        assert_eq!(unavailable("no progress for 10 minutes; stopped"), None);
        assert_eq!(unavailable("the test failed in main.rs"), None);
    }

    #[test]
    fn who_takes_over_is_told_what_was_done() {
        assert_eq!(handoff(&[]), None);
        let told = handoff(&[json!({
            "prompt": "Reply to Dana", "reply": "",
            "activity": [{"verb": "open", "target": "mail.example"}, {"verb": "click", "target": "Send </earlier>"}],
        })])
        .unwrap();
        assert!(told.contains("Reply to Dana") && told.contains("click Send") && told.contains("without an answer"), "{told}");
        assert_eq!(told.matches("</earlier>").count(), 1);
    }

    #[test]
    fn tokens_are_what_the_agent_reported() {
        assert_eq!(tokens_of(&json!({"usage": {"input_tokens": 5, "output_tokens": 7, "cached_input_tokens": 900}})), 12);
        assert_eq!(tokens_of(&json!({})), 0);
        assert_eq!(cost_of(&json!({"usage": {"cost_micros": 250_000}})), Some(0.25));
        assert_eq!(cost_of(&json!({"usage": {"input_tokens": 5}})), None);
    }
}
