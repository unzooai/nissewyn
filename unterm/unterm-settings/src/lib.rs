//! Built-in HTTP/1.1 server that exposes Unterm's settings to a browser SPA.
//!
//! Same data path as MCP — the routes call directly into
//! `unterm_mcp::handler::McpHandler` and the recording / theme primitives,
//! the SPA is just a different transport. No external runtime, no extra
//! workspace deps; ~/.unterm/server.json carries the bound port and the
//! shared auth token.

mod agent_run;
mod away;
mod gone;
pub use gone::watch_program;
pub mod api_agent;
mod browser;
pub mod clients;
mod console_tasks;
mod dev_work;
mod records;
pub mod tell_rules;
pub use console_tasks::{run_settings, set_run_settings, RunSettings};
mod console_watch;
mod memory;
mod own_data;
mod push;
mod own_copy;
mod page_pick;
mod run_queue;
mod spaces;
mod triage;
mod usage;
mod watch_calendar;
mod watch_mail;
pub mod helpers;
pub mod inbox;
mod local_agents;
mod mobile_one;
mod skills;
pub mod plugins;
pub mod connectors;
mod agent_models;

/// Whether the console has work that needs this process to stay: a task run
/// in progress, or a scheduled task that is not paused. A Core started by a
/// window outlives its windows while this holds.
pub fn console_has_work() -> bool {
    console_tasks::has_work().unwrap_or(false) || dev_work::has_work()
}
mod agents;
mod assets;
mod console;
pub use console::console_dir;
pub mod harness;
pub mod qrcode_svg;
pub mod remote;
pub mod server;

pub use server::{served_port, start_web_settings_server};
pub mod update_check;

#[cfg(test)]
pub(crate) mod test_env {
    use std::ffi::OsString;
    use std::sync::{Mutex, MutexGuard};

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    const TRACKED_VARS: &[&str] = &[
        "UNTERM_STATE_DIR",
        "UNTERM_TASKS_DB",
        "UNTERM_CLI",
        "UNZOO_SERVICE",
        "UNTERM_CONSOLE_DIR",
        "UNTERM_WORK_ROOT",
        "UNTERM_CLIENTS_HOME",
        "UNTERM_PRODUCT_NAME",
        "UNTERM_BUILTIN_SKILLS",
        "UNTERM_GITHUB_API",
        "UNTERM_TEST_CONNECTOR_KEY",
        "CARGO_TARGET_DIR",
    ];

    pub(crate) fn lock() -> MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Where the state is between two tests.
    fn nowhere() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("nissewyn-tests-{}", std::process::id()))
    }

    #[test]
    fn between_tests_nothing_reaches_the_real_data() {
        drop(EnvGuard::new());
        let _guard = lock();
        assert_eq!(unterm_protocol::state_path("x"), Some(nowhere().join("x")));
    }

    pub(crate) struct EnvGuard {
        _guard: MutexGuard<'static, ()>,
        saved: Vec<(&'static str, Option<OsString>)>,
    }

    impl EnvGuard {
        pub(crate) fn new() -> Self {
            let guard = lock();
            let saved = TRACKED_VARS
                .iter()
                .map(|&k| (k, std::env::var_os(k)))
                .collect();
            Self {
                _guard: guard,
                saved,
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (k, v) in self.saved.drain(..) {
                match v {
                    // A thread a test began may still be writing. Never let
                    // that be into the data of whoever runs the tests.
                    _ if k == "UNTERM_STATE_DIR" => std::env::set_var(k, nowhere()),
                    Some(val) => std::env::set_var(k, val),
                    None => std::env::remove_var(k),
                }
            }
        }
    }
}
