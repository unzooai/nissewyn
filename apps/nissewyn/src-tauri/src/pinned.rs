//! The taskbar shortcut keeps its picture across upgrades.
//!
//! Pinning copies the Start menu's shortcut, whose icon the installer keeps in
//! a folder named after that one version (`Windows\Installer\{...}`). The next
//! version takes the folder away, and the pinned copy, which no installer
//! knows of, is left pointing at nothing: a blank icon. Seen at start, it is
//! pointed at the program itself, which is always there.

use std::path::{Path, PathBuf};

use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READWRITE,
};
use windows::Win32::UI::Shell::{IShellLinkW, SHChangeNotify, ShellLink, SHCNE_UPDATEITEM, SHCNF_PATHW};

/// Mend this program's pinned shortcuts, on a thread of its own.
pub fn mend() {
    std::thread::spawn(|| {
        let Some(exe) = std::env::current_exe().ok() else { return };
        let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) else { return };
        let pinned = roaming.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        for entry in std::fs::read_dir(pinned).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                if let Err(error) = mend_one(&path, &exe) {
                    eprintln!("nissewyn: {} was left as it is: {error}", path.display());
                }
            }
        }
    });
}

fn text(buffer: &[u16]) -> String {
    String::from_utf16_lossy(&buffer[..buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len())])
}

/// Whether it was one of ours with its icon gone.
fn mend_one(shortcut: &Path, exe: &Path) -> windows::core::Result<bool> {
    // SAFETY: plain COM calls on this thread; every buffer outlives its call.
    unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let done = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = link.cast()?;
            let name = HSTRING::from(shortcut);
            file.Load(&name, STGM_READWRITE)?;
            let mut buffer = [0u16; 1024];
            link.GetPath(&mut buffer, std::ptr::null_mut(), 0)?;
            if !text(&buffer).eq_ignore_ascii_case(&exe.display().to_string()) {
                return Ok(false);
            }
            let (mut buffer, mut index) = ([0u16; 1024], 0);
            link.GetIconLocation(&mut buffer, &mut index)?;
            let icon = text(&buffer);
            // No icon of its own, or one that is there: nothing is wrong.
            if icon.is_empty() || icon.contains('%') || Path::new(&icon).exists() {
                return Ok(false);
            }
            link.SetIconLocation(&HSTRING::from(exe), 0)?;
            file.Save(&name, true)?;
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(name.as_ptr().cast()), None);
            Ok(true)
        })();
        if ready.is_ok() {
            CoUninitialize();
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(path: &Path, target: &Path, icon: &str) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target)).unwrap();
            link.SetIconLocation(&HSTRING::from(icon), 0).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(path), true).unwrap();
        }
    }

    #[test]
    fn only_our_own_shortcut_with_a_lost_icon_is_changed() {
        let dir = std::env::temp_dir().join(format!("nissewyn-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::current_exe().unwrap();
        let gone = r"C:\WINDOWS\Installer\{00000000-0000-0000-0000-000000000000}\ProductIcon";
        let (ours, other) = (dir.join("ours.lnk"), dir.join("other.lnk"));
        make(&ours, &exe, gone);
        make(&other, Path::new(r"C:\Windows\notepad.exe"), gone);
        assert!(mend_one(&ours, &exe).unwrap());
        assert!(!mend_one(&ours, &exe).unwrap(), "once is enough");
        assert!(!mend_one(&other, &exe).unwrap(), "somebody else's");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
