#!/usr/bin/env python3
"""Install, upgrade, go back, crash and uninstall Nissewyn on a real computer.

    python tools/installer/e2e.py --older A --newer B [--released C]

A and B are installers (.msi) or disk images (.dmg) of two versions, C one that
was released before. Everything is done the way a person's computer does it:
the system's own installer, the app started by the shell, its service left
running while versions change.

It installs, uninstalls and creates a task, so it is for a computer nobody uses
(CI). It refuses to run where Nissewyn or its data already is.
"""

import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

WINDOWS = sys.platform == "win32"
HOME = Path.home()
DATA = HOME / ".nissewyn"
if WINDOWS:
    PROGRAM = Path(os.environ["ProgramFiles"]) / "Nissewyn"
    CLIENT, SERVICE = PROGRAM / "nissewyn.exe", PROGRAM / "nissewyn-service.exe"
    RECORD = Path(os.environ["LOCALAPPDATA"]) / "Nissewyn" / "core.json"
else:
    PROGRAM = Path("/Applications/Nissewyn.app")
    CLIENT, SERVICE = PROGRAM / "Contents/MacOS/nissewyn", PROGRAM / "Contents/MacOS/nissewyn-service"
    RECORD = HOME / "Library/Application Support/Nissewyn/core.json"
    LOGIN_ITEM = HOME / "Library/LaunchAgents/ai.unzoo.nissewyn.background.plist"

LOGS = Path(tempfile.mkdtemp(prefix="nissewyn-e2e-"))
started = time.time()


def say(*words):
    print(f"[{time.time() - started:6.1f}s]", *words, flush=True)


def check(what, ok, more=""):
    say("ok  " if ok else "FAIL", what, more)
    if not ok:
        raise SystemExit(f"failed: {what} {more}")


def until(what, get, most=60):
    end = time.time() + most
    while True:
        got = get()
        if got:
            return got
        if time.time() > end:
            check(what, False, f"not within {most} s")
        time.sleep(0.5)


# ---- the system's side ------------------------------------------------------


def processes(program):
    """Ids of the processes running this very file."""
    if WINDOWS:
        script = f"Get-Process {program.stem} -ErrorAction SilentlyContinue | Where-Object Path -eq '{program}' | ForEach-Object Id"
        said = subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, text=True).stdout
        return [int(n) for n in said.split()]
    said = subprocess.run(["ps", "-axo", "pid=,comm="], capture_output=True, text=True).stdout
    return [int(line.split(None, 1)[0]) for line in said.splitlines() if line.strip().endswith(str(program))]


def msiexec(*args):
    log = LOGS / f"msi-{int(time.time() * 1000)}.log"
    code = subprocess.run(["msiexec", *map(str, args), "/qn", "/norestart", "/l*v", str(log)], timeout=600).returncode
    if code:
        text = log.read_text("utf-16", errors="replace") if log.exists() else ""
        say("installer log:", "\n".join(text.splitlines()[-40:]))
    return code


def install(package):
    if WINDOWS:
        # 3010: files were in use, and it is only finished after a restart.
        check(f"install {package.name}", (code := msiexec("/i", package)) == 0, f"exit {code}")
        return
    mount = LOGS / "mount"
    mount.mkdir(exist_ok=True)
    subprocess.run(["hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", str(mount), str(package)], check=True, stdout=subprocess.DEVNULL)
    try:
        # Finder's "Replace": the old one goes, the new one is copied in.
        if PROGRAM.exists():
            shutil.rmtree(PROGRAM)
        subprocess.run(["ditto", str(mount / "Nissewyn.app"), str(PROGRAM)], check=True)
    finally:
        subprocess.run(["hdiutil", "detach", "-force", str(mount)], check=False, stdout=subprocess.DEVNULL)
    check(f"install {package.name}", CLIENT.is_file())


def uninstall():
    if WINDOWS:
        script = (
            "Get-ItemProperty HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\* -ErrorAction SilentlyContinue | "
            "Where-Object DisplayName -eq 'Nissewyn' | ForEach-Object PSChildName"
        )
        codes = subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, text=True).stdout.split()
        check("one Nissewyn is installed", len(codes) == 1, str(codes))
        check("uninstall", (code := msiexec("/x", codes[0])) == 0, f"exit {code}")
        return
    # Finder does not take an open app; its service goes on, and has to notice.
    close_app()
    trash = LOGS / f"trash-{int(time.time())}"
    PROGRAM.rename(trash)


def open_app():
    if WINDOWS:
        subprocess.Popen(["explorer.exe", str(CLIENT)])
    else:
        # The way Finder does it: none of this shell's environment.
        subprocess.run(["open", "-a", str(PROGRAM)], check=True)


def close_app():
    for pid in processes(CLIENT):
        if WINDOWS:
            subprocess.run(["taskkill", "/PID", str(pid)], capture_output=True)
        else:
            os.kill(pid, signal.SIGTERM)
    until("the window's process ends when it is closed", lambda: not processes(CLIENT), 30)


def kill(pid):
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], check=True, capture_output=True)
    else:
        os.kill(pid, signal.SIGKILL)


def start_at_sign_in(on=None):
    """The entry Settings makes: set it, or say whether it is there."""
    if WINDOWS:
        import winreg

        path, name = r"Software\Microsoft\Windows\CurrentVersion\Run", "Nissewyn"
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path, 0, winreg.KEY_READ | winreg.KEY_WRITE) as key:
            if on:
                winreg.SetValueEx(key, name, 0, winreg.REG_SZ, f'"{CLIENT}" --background')
            try:
                return bool(winreg.QueryValueEx(key, name))
            except FileNotFoundError:
                return False
    if on:
        LOGIN_ITEM.parent.mkdir(parents=True, exist_ok=True)
        LOGIN_ITEM.write_text("<plist/>")
    return LOGIN_ITEM.exists()


# ---- the product's side -----------------------------------------------------


def record():
    try:
        return json.loads(RECORD.read_text("utf-8"))
    except (OSError, ValueError):
        return None


def call(method, path, body=None):
    found = record() or {}
    request = urllib.request.Request(
        f"http://127.0.0.1:{found.get('http_port')}{path}",
        method=method,
        data=None if body is None else json.dumps(body).encode(),
        headers={"Authorization": f"Bearer {found.get('token')}", "Content-Type": "application/json"},
    )
    try:
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request, timeout=10) as reply:
            return json.loads(reply.read() or b"{}")
    except (urllib.error.URLError, OSError, ValueError):
        return None


def service():
    """The running service's process, once it answers."""
    found = record()
    if found and found.get("pid") in processes(SERVICE) and call("GET", "/api/console/tasks") is not None:
        return found["pid"]
    return None


def up(what):
    pid = until(f"the service answers {what}", service, 90)
    check(f"one service runs {what}", processes(SERVICE) == [pid], str(processes(SERVICE)))
    return pid


def titles():
    return sorted(t.get("title", "") for t in (call("GET", "/api/console/tasks") or {}).get("tasks", []))


def make_task(title):
    task = {"id": f"e2e-{int(time.time() * 1000)}", "title": title, "prompt": "nothing", "paused": True}
    call("POST", "/api/console/tasks/put", task)
    check(f"a task is kept: {title}", title in titles(), str(titles()))


def data_version():
    return (call("GET", "/api/console/own-data") or {}).get("version")


def version_of(package):
    return re.search(r"_(\d+\.\d+\.\d+)_", package.name).group(1)


def gone(what):
    until(f"the service stops {what}", lambda: not processes(SERVICE), 60)
    until(f"the window closes {what}", lambda: not processes(CLIENT), 30)
    check("the program is gone", not CLIENT.exists() and not SERVICE.exists())
    if WINDOWS:
        check("nothing is left in its folder", not PROGRAM.exists(), str(list(PROGRAM.rglob("*"))[:5] if PROGRAM.exists() else ""))
    until("the sign-in entry is gone", lambda: not start_at_sign_in(), 30)
    check("the person's data stays", (DATA / "tasks.db").is_file())


# ---- the story --------------------------------------------------------------


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("--older", type=Path, required=True)
    ask.add_argument("--newer", type=Path, required=True)
    ask.add_argument("--released", type=Path)
    given = ask.parse_args()
    if PROGRAM.exists() or DATA.exists() or RECORD.exists():
        raise SystemExit("Nissewyn or its data is already here; this is for a computer nobody uses.")
    older, newer = given.older.resolve(), given.newer.resolve()
    first, second = version_of(older), version_of(newer)
    kept = []

    if given.released:
        say(f"=== upgrade from the released {given.released.name}")
        install(given.released.resolve())
        open_app()
        up("after installing the released version")
        make_task("from the released version")
        kept.append("from the released version")

    say(f"=== install {first}")
    install(older)
    open_app()
    until(f"version {first} is in charge", lambda: service() and data_version() == first, 90)
    up("after installing")
    check("what was there is there", all(t in titles() for t in kept), str(titles()))
    make_task("made in the older one")
    kept.append("made in the older one")
    check("turning on start at sign-in", start_at_sign_in(True))

    say("=== opened several times at once")
    close_app()
    pid = up("with no window open")
    others = [subprocess.Popen([str(CLIENT), "--background"]) for _ in range(4)]
    for other in others:
        other.wait(60)
    check("still the same service", up("after four starts at once") == pid)

    say("=== the service crashes")
    kill(pid)
    until("the crash is over", lambda: not processes(SERVICE), 10)
    others = [subprocess.Popen([str(CLIENT), "--background"]) for _ in range(4)]
    for other in others:
        other.wait(60)
    check("another service took over", up("after the crash") != pid)
    check("nothing is lost", all(t in titles() for t in kept), str(titles()))

    say(f"=== upgrade to {second}, with everything running")
    open_app()
    until("the window is open", lambda: processes(CLIENT))
    install(newer)
    if not WINDOWS:
        close_app()
    open_app()
    until(f"version {second} is in charge", lambda: service() and data_version() == second, 90)
    up("after the upgrade")
    check("the tasks came along", all(t in titles() for t in kept), str(titles()))
    copies = [s["version"] for s in (call("GET", "/api/console/own-data") or {}).get("snapshots", [])]
    check(f"the data of {first} was copied aside", first in copies, str(copies))
    check("start at sign-in is still on", start_at_sign_in())

    say(f"=== back to {first}")
    install(older)
    if not WINDOWS:
        # An older client leaves a newer service alone; on a Mac the person quits it by restarting.
        close_app()
        for pid in processes(SERVICE):
            os.kill(pid, signal.SIGTERM)
        until("the newer service ends", lambda: not processes(SERVICE), 30)
    open_app()
    until(f"version {first} is in charge again", lambda: service() and data_version() == first, 90)
    check("the tasks are still there", all(t in titles() for t in kept), str(titles()))

    say("=== uninstall, with everything running")
    uninstall()
    gone("after uninstalling")

    say("=== install again")
    install(newer)
    open_app()
    up("after installing again")
    check("the tasks are back", all(t in titles() for t in kept), str(titles()))

    say("=== uninstall with only the service running")
    close_app()
    uninstall()
    gone("after uninstalling again")
    say("PASSED")


if __name__ == "__main__":
    try:
        main()
    finally:
        say("record:", {k: v for k, v in (record() or {}).items() if k != "token"}, "client:", processes(CLIENT), "service:", processes(SERVICE))
