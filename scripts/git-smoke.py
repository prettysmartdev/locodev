#!/usr/bin/env python3
"""Detached Git worker smoke test: temporary data home, local bare origin only."""
import os
import sqlite3
import pathlib
import subprocess
import tempfile
import time
import tomllib
import shlex
from terminal_fixture import Terminal

LCD = pathlib.Path(__file__).resolve().parents[1] / "target/debug/lcd"
with tempfile.TemporaryDirectory(prefix="lcd-git-") as temporary:
    root = pathlib.Path(temporary)
    fake_bin = root / "bin"
    fake_bin.mkdir()
    fake_gh = fake_bin / "gh"
    fake_gh.write_text("#!/bin/sh\necho 'fixture: hosting unavailable' >&2\nexit 1\n")
    fake_gh.chmod(0o755)
    os.environ["PATH"] = str(fake_bin) + os.pathsep + os.environ["PATH"]
    repo = root / "api"
    repo.mkdir()

    def git(*args, cwd=repo):
        return subprocess.check_output(["git", *args], cwd=cwd, stderr=subprocess.PIPE, text=True)

    git("init", "-b", "main")
    git("config", "user.name", "Fixture")
    git("config", "user.email", "fixture@example.test")
    (repo / "source").write_text("initial\n")
    git("add", "source")
    git("commit", "-m", "initial")
    origin = root / "origin.git"
    git("init", "--bare", str(origin))
    git("remote", "add", "origin", str(origin))
    git("push", "origin", "main")
    (repo / "source").write_text("changed\n")
    profile = root / "fixture.toml"
    profile.write_text(f'''schema=1
name="git-smoke"
root="{root}"
default_variant="dev"
[variants.dev]
api="dev"
[repos.api]
path="api"
[repos.api.variants.dev]
command={{argv=["true"]}}
''')

    def lcd(action, group="smoke", value=""):
        return subprocess.check_output(
            [str(LCD), "--home", str(root / "home"), "--profile", str(profile),
             "git", action, group, str(value)], cwd=repo, text=True, stderr=subprocess.PIPE,
        )

    def open_tui():
        terminal = Terminal([str(LCD), "--home", str(root / "home"), "--profile", str(profile)], repo)
        terminal.expect(b"Operation output")
        return terminal

    def choose(terminal, index):
        terminal.send(b"\x07")
        terminal.expect(b"Git operations")
        terminal.send(b"\x1b[B" * (index // 2) + b"\x1b[C" * (index % 2) + b"\r")

    def wait_for(terminal, predicate):
        deadline = time.monotonic() + 12
        while not predicate():
            terminal.read()
            assert time.monotonic() < deadline, '\n'.join(''.join(r) for r in terminal.screen)

    def stored():
        with sqlite3.connect(root / "home/data/db.sqlite") as db:
            return db.execute("SELECT id, editor, document FROM git_groups").fetchone()

    terminal = open_tui()
    try:
        choose(terminal, 0)
        terminal.expect(b"Repository: api")
        terminal.send(b"\r")
        terminal.expect(b"Space: select")
        terminal.expect(b"source")
        terminal.send(b"\x1b")
        terminal.expect(b"Inspect files")
        terminal.send(b"\x1b")
        terminal.expect(b"Git operations")
        terminal.send(b"\x1b")
        wait_for(terminal, lambda: "Git operations" not in ' '.join(''.join(r) for r in terminal.screen))
        choose(terminal, 1)  # New change; no ID prompt
        terminal.expect(b"Shared branch name")
        terminal.send(b"feature/smoke\r")
        terminal.expect(b"Space: select")
        terminal.send(b"\x0e")
        terminal.expect(b"Include api")
        terminal.send(b"\x1b[B" * 7 + b"\r")  # select source
        terminal.send(b"\x1b[A" * 3 + b"\r")  # commit message
        terminal.expect(b"Arrows: move")
        terminal.send(b"Smoke commit\r\rMultiline authored body")
        terminal.send(b"\x1b")
        wait_for(terminal, lambda: "Arrows: move" not in ' '.join(''.join(r) for r in terminal.screen))
        terminal.send(b"\x1b[A\r")  # base branch
        terminal.expect(b"Arrows: move")
        terminal.send(b"main\r")
        wait_for(terminal, lambda: "Arrows: move" not in ' '.join(''.join(r) for r in terminal.screen))
        terminal.send(b"\x1b[B" * 2 + b"\r")  # PR title
        terminal.expect(b"PR title")
        terminal.send(b"Smoke PR\r")
        wait_for(terminal, lambda: "Arrows: move" not in ' '.join(''.join(r) for r in terminal.screen))
        terminal.close()
    finally:
        if terminal.process.poll() is None:
            terminal.process.kill()
            terminal.process.wait()
    group_id, draft, _ = stored()
    assert tomllib.loads(draft)["repos"][0]["message"] == "Smoke commit\n\nMultiline authored body"
    assert tomllib.loads(draft)["repos"][0]["files"] == ["source"]
    terminal = open_tui()
    try:
        choose(terminal, 3)  # Edit change; select by branch
        terminal.expect(b"Choose a change")
        terminal.expect(b"feature/smoke")
        terminal.send(b"\r")
        terminal.expect(b"Include api")
        terminal.expect(b"Multiline authored body")
        terminal.send(b"\x13")
        terminal.expect(b"Status: draft")
        wait_for(terminal, lambda: stored()[1] is None)
        terminal.close()
    finally:
        if terminal.process.poll() is None:
            terminal.process.kill()
            terminal.process.wait()
    # Hold a local push so automatic running -> completed updates are observable.
    release = root / "release-push"
    hook = origin / "hooks/pre-receive"
    hook.write_text("#!/bin/sh\ni=0\nwhile [ ! -f " + shlex.quote(str(release)) + " ]; do\n i=$((i+1)); [ $i -lt 200 ] || exit 1\n sleep 0.05\ndone\n")
    hook.chmod(0o755)
    for phase in ("commit", "push"):
        group = tomllib.loads(lcd("show", group_id))
        terminal = open_tui()
        try:
            choose(terminal, 4 if phase == "commit" else 5)
            terminal.expect(b"Choose a change")
            terminal.send(b"\r")
            terminal.expect(b"Space: select")
            terminal.send(b"\x0e")
            terminal.expect(("Review · " + phase.title()).encode())
            terminal.expect(b"Repositories (1): api")
            terminal.send(b"\r")
            terminal.expect(("Confirm · " + phase.title()).encode())
            terminal.send(b"\r")  # Repeated Enter must not execute.
            terminal.send(b"\x1b")
            terminal.expect(("Review · " + phase.title()).encode())
            assert tomllib.loads(lcd("show", group_id))["phase"] == group["phase"]
            terminal.send(b"\r")
            terminal.expect(b"Ctrl+Y: confirm")
            terminal.send(b"\x19")
            if phase == "push":
                terminal.expect(b"Status: push running")
                terminal.send(b"\x1b")
                terminal.expect(b"Git operations")
                terminal.send(b"\x1b")
                wait_for(terminal, lambda: "Git operations" not in ' '.join(''.join(r) for r in terminal.screen))
                choose(terminal, 2)  # Reopen live review while the worker is running.
                terminal.expect(b"Choose a change")
                terminal.send(b"\r")
                terminal.expect(b"Space: select")
                terminal.send(b"\x0e")
                terminal.expect(b"Status: push running")
                release.touch()
            terminal.expect(("Status: " + phase + " completed").encode())
            terminal.close()
        finally:
            if terminal.process.poll() is None:
                terminal.process.kill()
                terminal.process.wait()
        # CLI has exited: the detached worker must still finish independently.
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            group = tomllib.loads(lcd("show", group_id))
            if group["phase"] == f"{phase} completed":
                break
            assert "needs attention" not in group["phase"], group
            time.sleep(0.05)
        else:
            raise AssertionError(group)
    for index, title, phase in [(6, "Create PRs", "pr"), (7, "Update links", "links")]:
        terminal = open_tui()
        try:
            choose(terminal, index)
            terminal.expect(b"Choose a change")
            terminal.send(b"\r")
            terminal.expect(b"Space: select")
            terminal.send(b"\x0e")
            terminal.expect(("Review · " + title).encode())
            terminal.send(b"\r")
            terminal.expect(("Confirm · " + title).encode())
            terminal.send(b"\x19")
            terminal.expect(("Status: " + phase + " needs attention").encode())
            terminal.expect(b"fixture: hosting unavailable")
            terminal.close()
        finally:
            if terminal.process.poll() is None:
                terminal.process.kill()
                terminal.process.wait()
    assert group["repos"][0]["pushed"]
    assert git("rev-parse", "HEAD").strip() == git(
        "rev-parse", "refs/heads/feature/smoke", cwd=origin
    ).strip()
print("Git modal flows, confirmations, draft reconnect, live push progress and hosting failure recovery passed")
