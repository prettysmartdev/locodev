#!/usr/bin/env python3
"""Detached Git worker smoke test: temporary data home, local bare origin only."""
import os
import sqlite3
import pathlib
import subprocess
import tempfile
import time
import tomllib
from terminal_fixture import Terminal

LCD = pathlib.Path(__file__).resolve().parents[1] / "target/debug/lcd"
with tempfile.TemporaryDirectory(prefix="lcd-git-") as temporary:
    root = pathlib.Path(temporary)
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

    document = lcd("prepare", value="feature/smoke")
    document = document.replace("files = []", 'files = ["source"]')
    document = document.replace('message = ""', 'message = "Smoke commit"')
    lcd("save", value=document)
    # Exercise the actual multiline TUI editor, detach, reconnect, and submit.
    def editor(submit=False):
        terminal = Terminal(
            [str(LCD), "--home", str(root / "home"), "--profile", str(profile)], repo
        )
        process = terminal.process
        expect = terminal.expect
        try:
            expect(b"Operation output")
            terminal.send(b"\x08")  # palette; git is the first action
            expect(b"git")
            terminal.send(b"\r")
            expect(b"action:")
            terminal.send(b"edit\r")
            expect(b"group ID")
            terminal.send(b"smoke\r")
            expect(b"draft saved")
            terminal.send(b"\x13" if submit else b"# retained draft\r")
            deadline = time.monotonic() + 8
            while True:
                with sqlite3.connect(root / "home/data/db.sqlite") as db:
                    draft = db.execute("SELECT editor FROM git_groups WHERE id='smoke'").fetchone()[0]
                if (submit and draft is None) or (not submit and draft and draft.startswith("# retained draft\n")):
                    break
                assert time.monotonic() < deadline, draft
                terminal.read()
            terminal.close()
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
                os.close(terminal.master)
                os.close(terminal.slave)

    editor()
    editor(submit=True)
    for phase in ("commit", "push"):
        group = tomllib.loads(lcd("show"))
        assert "accepted" in lcd(phase, value=group["revision"])
        # CLI has exited: the detached worker must still finish independently.
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            group = tomllib.loads(lcd("show"))
            if group["phase"] == f"{phase} completed":
                break
            assert "needs attention" not in group["phase"], group
            time.sleep(0.05)
        else:
            raise AssertionError(group)
    assert group["repos"][0]["pushed"]
    assert git("rev-parse", "HEAD").strip() == git(
        "rev-parse", "refs/heads/feature/smoke", cwd=origin
    ).strip()
print("Git editor detach/reconnect and detached commit/push smoke passed")
