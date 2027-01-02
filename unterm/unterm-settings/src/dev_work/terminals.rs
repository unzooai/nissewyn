//! The terminals started for a project, one each, and those that were to
//! close and did not. One is forgotten only once it is closed: until then
//! closing it is tried again, also when its project is gone.

use std::collections::HashMap;

use super::*;

#[derive(Default)]
pub(super) struct Terminals {
    /// By project.
    open: HashMap<String, String>,
    /// Sessions told to close that were still there.
    closing: Vec<String>,
}

impl Terminals {
    pub(super) fn started(&mut self, project: &str, session: &str) {
        self.open.insert(project.to_string(), session.to_string());
    }

    /// The project's terminal, if it is there: the person may have closed it.
    /// Where that cannot be told, it is what was written down.
    pub(super) fn of(&mut self, handler: &McpHandler, project: &str) -> Option<String> {
        let session = self.open.get(project)?.clone();
        if matches!(console_tasks::terminal_is_open(handler, &session), Ok(false)) {
            self.forget(&session);
            return None;
        }
        Some(session)
    }

    /// Whether the project has none any more. One that did not close is
    /// tried again by [`Self::try_again`].
    pub(super) fn close(&mut self, handler: &McpHandler, project: &str) -> bool {
        let Some(session) = self.open.get(project).cloned() else { return true };
        match end(handler, &session) {
            Ok(()) => {
                self.forget(&session);
                true
            }
            Err(e) => {
                log::warn!("dev work: terminal {session} of {project} was not closed, to be tried again: {e:#}");
                if !self.closing.contains(&session) {
                    self.closing.push(session);
                }
                false
            }
        }
    }

    pub(super) fn try_again(&mut self, handler: &McpHandler) {
        for session in self.closing.clone() {
            if end(handler, &session).is_ok() {
                self.forget(&session);
            }
        }
    }

    fn forget(&mut self, session: &str) {
        self.open.retain(|_, s| s != session);
        self.closing.retain(|s| s != session);
    }
}

/// Closed, or not there in the first place.
fn end(handler: &McpHandler, session: &str) -> Result<()> {
    if !console_tasks::terminal_is_open(handler, session)? {
        return Ok(());
    }
    #[cfg(test)]
    if STUCK.with(|s| s.get()) {
        bail!("it does not close");
    }
    console_tasks::terminal_close(handler, session).map(|_| ())
}

#[cfg(test)]
thread_local! {
    static STUCK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Terminals that are there do not close, in this test.
#[cfg(test)]
pub(super) fn pretend_stuck(yes: bool) {
    STUCK.with(|s| s.set(yes));
}
