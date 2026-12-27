//! What the installer asks of the program before it takes it away.
//!
//! `--leaving` (uninstalling): close the window, stop the background service,
//! take back what was set up outside the program's own folder (the sign-in
//! entry, the address on the person's Tailscale network), and say what stays.
//! `--making-way` (another version is coming): only the first two.
//!
//! See `wix/leaving.wxs`. Nothing here can hold up the installer for long, and
//! nothing deletes what the person made.

use std::path::Path;
use std::time::{Duration, Instant};

use windows::core::{BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, MessageBoxW, PostMessageW, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    WM_CLOSE,
};

use crate::{autostart_set, live, read_discovery, service};

/// How long the notice waits for somebody to read it.
const NOTICE: Duration = Duration::from_secs(120);

/// Whether this start was the installer's, and is over.
pub fn asked() -> bool {
    let has = |word: &str| std::env::args().any(|arg| arg == word);
    if has("--making-way") {
        stop_all(false);
        return true;
    }
    if !has("--leaving") {
        return false;
    }
    stop_all(true);
    if let Err(error) = autostart_set(false) {
        eprintln!("nissewyn: the sign-in entry stays: {error}");
    }
    if !has("--quiet") {
        // Shown on a thread: with nobody there, the uninstall goes on.
        let shown = std::thread::spawn(notice);
        let until = Instant::now() + NOTICE;
        while !shown.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    true
}

fn stop_all(for_good: bool) {
    // The window first: it starts the service again when it misses it.
    if let Ok(exe) = std::env::current_exe() {
        close_windows(&exe);
    }
    let Some(found) = read_discovery() else { return };
    if live(&found).is_none() {
        return;
    }
    if for_good {
        service::end_away(&found);
    }
    if let Err(error) = service::stop(&found) {
        eprintln!("nissewyn: {error}");
    }
}

/// Ask the program's windows to close, and end what is left once they have.
fn close_windows(exe: &Path) {
    let ours = processes_of(exe);
    if ours.is_empty() {
        return;
    }
    for (window, pid) in windows() {
        if ours.contains(&pid) {
            // SAFETY: a message to a window handle; a stale one is refused.
            let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }
    let until = Instant::now() + Duration::from_secs(8);
    for pid in ours {
        // SAFETY: the handle is ours until it is closed below.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) else { continue };
            let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
            let gone = WaitForSingleObject(process, left).0 == 0;
            // Everything it shows is kept by the service: nothing is lost.
            if !gone {
                let _ = TerminateProcess(process, 0);
                WaitForSingleObject(process, 3_000);
            }
            let _ = CloseHandle(process);
        }
    }
}

/// Visible windows and whose they are.
fn windows() -> Vec<(HWND, u32)> {
    extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive while the windows are gone through.
        unsafe {
            if IsWindowVisible(window).as_bool() {
                let mut pid = 0;
                GetWindowThreadProcessId(window, Some(&mut pid));
                (*(list.0 as *mut Vec<(HWND, u32)>)).push((window, pid));
            }
        }
        BOOL(1)
    }
    let mut out: Vec<(HWND, u32)> = Vec::new();
    // SAFETY: see `each`.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize)) };
    out
}

/// Other processes of this very program that have a window.
fn processes_of(exe: &Path) -> Vec<u32> {
    let mut pids: Vec<u32> = windows().into_iter().map(|(_, pid)| pid).collect();
    pids.sort_unstable();
    pids.dedup();
    // SAFETY: plain calls on a handle closed right after.
    pids.retain(|pid| unsafe {
        if *pid == GetCurrentProcessId() {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *pid) else { return false };
        let (mut buffer, mut length) = ([0u16; 1024], 1024u32);
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        read.is_ok() && String::from_utf16_lossy(&buffer[..length as usize]).eq_ignore_ascii_case(&exe.display().to_string())
    });
    pids
}

/// What stays, and where.
fn words(chinese: bool, data: &str) -> (&'static str, String) {
    if chinese {
        (
            "卸载 Nissewyn",
            format!(
                "这里只删程序，你的东西都还在。\n\n任务、对话、记忆和设置留在：\n{data}\n\n重新安装后会接着用。不想留，卸载后自己删掉这个文件夹。\n\n\
连接器的登录留在系统的凭据管理器里。你自己的文件夹、智能体程序和 Unzoo 浏览器都不会动。"
            ),
        )
    } else {
        (
            "Uninstalling Nissewyn",
            format!(
                "Only the program is removed. What is yours stays.\n\nYour tasks, conversations, memory and settings are in:\n{data}\n\n\
Install Nissewyn again and they are there. If you do not want to keep them, delete that folder after uninstalling.\n\n\
Connector sign-ins stay in Windows Credential Manager. Your own folders, your agent programs and Unzoo Browser are not touched."
            ),
        )
    }
}

fn notice() {
    let Some(data) = unterm_protocol::state_dir().filter(|dir| dir.is_dir()) else { return };
    // SAFETY: no arguments; the strings outlive the call.
    unsafe {
        const CHINESE: u16 = 0x04;
        let (title, text) = words(GetUserDefaultUILanguage() & 0x3ff == CHINESE, &data.display().to_string());
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_where_the_data_stays() {
        for chinese in [true, false] {
            assert!(words(chinese, r"C:\Users\x\.nissewyn").1.contains(r"C:\Users\x\.nissewyn"));
        }
    }

    #[test]
    fn only_this_program_is_closed() {
        assert!(processes_of(Path::new(r"C:\nowhere\nissewyn.exe")).is_empty());
        let own = std::env::current_exe().unwrap();
        assert!(!processes_of(&own).contains(&std::process::id()), "never itself");
    }
}
