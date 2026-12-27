//! The program was taken away while its service runs.
//!
//! On macOS and Linux an app is uninstalled by putting it in the trash, and
//! nobody is asked. Its service would go on from a file that is no longer
//! there, unable to start any of its helpers. So it looks now and then, and
//! when the program has been gone for a while -- longer than putting another
//! version in its place takes -- it takes back what it set up elsewhere and
//! stops. What the person made stays.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_secs(5);
/// Looks in a row without the program.
const LOOKS: u32 = 6;

/// Stop (`running` goes false) once this program's file is gone. Not on
/// Windows: there the file of a running program cannot be removed, and the
/// installer asks (Nissewyn's `leaving.rs`).
pub fn watch_program(running: Arc<AtomicBool>) {
    if cfg!(windows) {
        return;
    }
    let Ok(program) = std::env::current_exe() else { return };
    let started = std::thread::Builder::new().name("program-watch".into()).spawn(move || {
        wait_until_gone(&program, LOOK_EVERY, &running);
        if !running.load(Ordering::Acquire) {
            return;
        }
        log::warn!("{} is gone: stopping", program.display());
        take_back(std::env::var_os("UNTERM_LOGIN_ITEM").map(PathBuf::from));
        running.store(false, Ordering::Release);
    });
    if let Err(error) = started {
        log::warn!("nobody watches whether the program is still there: {error}");
    }
}

fn wait_until_gone(program: &std::path::Path, every: Duration, running: &AtomicBool) {
    let mut missing = 0;
    while missing < LOOKS && running.load(Ordering::Acquire) {
        std::thread::sleep(every);
        missing = if program.exists() { 0 } else { missing + 1 };
    }
}

fn take_back(login_item: Option<PathBuf>) {
    if let Err(error) = super::away::turn_off() {
        log::warn!("the address on Tailscale stays: {error:#}");
    }
    if let Some(file) = login_item.filter(|f| f.is_file()) {
        if let Err(error) = std::fs::remove_file(&file) {
            log::warn!("{} stays: {error}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_put_back_in_time_is_not_gone() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("service");
        std::fs::write(&program, "1").unwrap();
        let every = Duration::from_millis(100);
        let running = Arc::new(AtomicBool::new(true));
        let watching = std::thread::spawn({
            let (program, running) = (program.clone(), Arc::clone(&running));
            move || wait_until_gone(&program, every, &running)
        });
        std::fs::remove_file(&program).unwrap();
        std::thread::sleep(every * 2);
        std::fs::write(&program, "2").unwrap();
        std::thread::sleep(every * (LOOKS + 2));
        assert!(!watching.is_finished(), "another version took its place");
        std::fs::remove_file(&program).unwrap();
        watching.join().unwrap();

        let item = dir.path().join("login.plist");
        std::fs::write(&item, "x").unwrap();
        // No Tailscale here to turn off.
        let _env = crate::test_env::EnvGuard::new();
        std::env::set_var("UNTERM_STATE_DIR", dir.path());
        std::env::set_var("UNTERM_TAILSCALE_CLI", dir.path().join("none"));
        take_back(Some(item.clone()));
        assert!(!item.exists());
    }
}
