//! A sign-in the person is in the middle of, in their browser: one per
//! connector. Starting another, or giving up, ends the one before.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Clone, Default)]
struct State {
    number: u64,
    /// waiting | checking | done | failed
    state: &'static str,
    url: String,
    code: String,
    problem: String,
    tools: Vec<String>,
}

static ATTEMPTS: Mutex<Option<HashMap<String, State>>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

fn with<T>(change: impl FnOnce(&mut HashMap<String, State>) -> T) -> T {
    change(ATTEMPTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

#[derive(Clone)]
pub(super) struct Attempt {
    pub id: String,
    number: u64,
}

pub(super) fn begin(id: &str, url: &str, code: &str) -> Attempt {
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let state = State { number, state: "waiting", url: url.into(), code: code.into(), ..State::default() };
    with(|all| all.insert(id.to_string(), state));
    Attempt { id: id.to_string(), number }
}

impl Attempt {
    fn change(&self, edit: impl FnOnce(&mut State)) {
        with(|all| {
            if let Some(state) = all.get_mut(&self.id).filter(|s| s.number == self.number) {
                edit(state);
            }
        });
    }

    /// Whether the person is still waiting for this one.
    pub(super) fn is_current(&self) -> bool {
        with(|all| all.get(&self.id).is_some_and(|s| s.number == self.number))
    }

    pub(super) fn checking(&self) {
        self.change(|s| s.state = "checking");
    }

    pub(super) fn finish(&self, outcome: Result<Vec<String>, String>) {
        self.change(|s| match outcome {
            Ok(tools) => (s.state, s.tools) = ("done", tools),
            Err(problem) => (s.state, s.problem) = ("failed", problem),
        });
    }
}

pub(super) fn cancel(id: &str) {
    with(|all| all.remove(id));
}

pub(super) fn view(id: &str) -> Value {
    with(|all| match all.get(id) {
        Some(s) => json!({"id": id, "state": s.state, "url": s.url, "code": s.code, "problem": s.problem, "tools": s.tools}),
        None => json!({"id": id, "state": "none"}),
    })
}
