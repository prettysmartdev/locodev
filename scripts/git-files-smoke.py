#!/usr/bin/env python3
"""Working-file CLI/TUI and detached worker fixtures; local repositories only."""
import json
import os
import pathlib
import sqlite3
import subprocess
import tempfile
import time
import tomllib
from terminal_fixture import Terminal

LCD = pathlib.Path(__file__).resolve().parents[1] / "target/debug/lcd"
with tempfile.TemporaryDirectory(prefix="lcd-files-") as temporary:
    root = pathlib.Path(temporary)
    def git(repo, *args):
        return subprocess.check_output(["git", *args], cwd=repo, stderr=subprocess.PIPE, text=True)
    for name in ["a", "b"]:
        repo = root / name
        repo.mkdir()
        git(repo, "init", "-b", "main")
        git(repo, "config", "user.name", "Fixture")
        git(repo, "config", "user.email", "fixture@example.test")
        for file in ["a-dirty", "z-keep"]:
            (repo / file).write_text("initial\n")
        git(repo, "add", ".")
        git(repo, "commit", "-m", "initial")
        origin = root / f"{name}.git"
        git(root, "init", "--bare", str(origin))
        git(repo, "remote", "add", "origin", str(origin))
        git(repo, "push", "origin", "main")
        (repo / "a-dirty").write_text("changed\n")
        (repo / "b-new").write_text("untracked\n")
        (repo / "z-keep").write_text("keep staged\n")
        git(repo, "add", "z-keep")
    profile = root / "profile.toml"
    profile.write_text(f'''schema=1
name="file-smoke"
root="{root}"
default_variant="dev"
[variants.dev]
a="dev"
b="dev"
[repos.a]
path="a"
[repos.a.variants.dev]
command={{argv=["true"]}}
[repos.b]
path="b"
[repos.b.variants.dev]
command={{argv=["true"]}}
''')
    base = [str(LCD), "--home", str(root / "home"), "--profile", str(profile)]
    def cli(action, repo, value="", check=True, request_id=None):
        command = base + (["--request-id", request_id] if request_id else []) + ["git", action, repo, value]
        return subprocess.run(command, cwd=root / repo, capture_output=True, text=True, check=check)
    def payload(repo, action, files, message=""):
        tree = tomllib.loads(cli("files", repo).stdout)
        return '\n'.join(f"{k} = {json.dumps(v)}" for k, v in dict(action=action, files=files, message=message, review=tree['review'], generation=tree['generation']).items())
    a, b = root / "a", root / "b"
    unrelated = git(a, "diff", "--cached", "--", "z-keep")
    b_before = git(b, "status", "--porcelain")
    stale = payload("a", "discard", ["b-new"])
    (a / "b-new").write_text("new contents after review\n")
    result = cli("file-action", "a", stale, check=False)
    assert result.returncode != 0 and "changed since review" in result.stderr, result
    assert (a / "b-new").exists()
    stage = payload("a", "stage", ["b-new"])
    cli("file-action", "a", stage, request_id="stage-once")
    cli("file-action", "a", stage, request_id="stage-once")  # durable retry does not repeat effects
    cli("file-action", "a", payload("a", "unstage", ["b-new"]))
    result = cli("file-action", "a", payload("a", "stash", ["b-new"]))
    assert "stashed" in result.stdout and not (a / "b-new").exists(), result
    git(a, "restore", "--staged", "z-keep")
    git(a, "stash", "apply", "--index")
    git(a, "add", "z-keep")
    cli("file-action", "a", payload("a", "discard", ["b-new"]))
    assert not (a / "b-new").exists()
    assert git(a, "diff", "--cached", "--", "z-keep") == unrelated
    assert git(b, "status", "--porcelain") == b_before

    # Losing the observing CLI must not stop a confirmed file commit or release its lease.
    release = a / "release"
    hook = a / ".git/hooks/pre-commit"
    hook.write_text("#!/bin/sh\ntouch .git/commit-started\ni=0\nwhile [ ! -f release ]; do i=$((i+1)); [ $i -lt 400 ] || exit 1; sleep 0.05; done\n")
    hook.chmod(0o755)
    request = payload("a", "commit", ["a-dirty"], "Commit before creating branch")
    observer = subprocess.Popen(base + ["git", "file-action", "a", request], cwd=a, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        deadline = time.monotonic() + 12
        while not (a / ".git/commit-started").exists():
            assert observer.poll() is None
            assert time.monotonic() < deadline
            time.sleep(0.02)
        observer.kill(); observer.wait(timeout=5)
        locked = cli("file-action", "a", payload("a", "stage", ["z-keep"]), check=False)
        assert locked.returncode != 0 and "busy" in locked.stderr
        release.touch()
        while git(a, "log", "-1", "--format=%s").strip() != "Commit before creating branch":
            assert time.monotonic() < deadline
            time.sleep(0.02)
        assert git(a, "branch", "--show-current").strip() == "main"
        assert git(a, "show", "HEAD:z-keep") == "initial\n"
    finally:
        release.touch()
        if observer.poll() is None:
            observer.kill(); observer.wait(timeout=5)
    hook.unlink(); release.unlink()
    assert git(a, "diff", "--cached", "--", "z-keep") == unrelated

    # TUI: inspect both repositories before a new draft; cancel discard, stage one file,
    # author a current-branch commit, then continue to the new change's form.
    terminal = Terminal(base, a)
    def until(predicate):
        deadline = time.monotonic() + 10
        while not predicate():
            terminal.read()
            assert time.monotonic() < deadline, '\n'.join(''.join(r) for r in terminal.screen)
    def act(index):
        terminal.send(b"\r")
        terminal.expect(b"File actions")
        terminal.send(b"\x1b[B" * index + b"\r")
    try:
        terminal.expect(b"Operation output")
        terminal.send(b"\x07")
        terminal.expect(b"Git operations")
        terminal.send(b"\x1b[C\r")
        terminal.expect(b"Shared branch name")
        terminal.send(b"feature/clean\r")
        terminal.expect(b"Space: select")
        terminal.expect(b"Repository: a")
        terminal.send(b"\t")
        terminal.expect(b"Repository: b")
        terminal.expect(b"b-new")
        terminal.send(b"\x1b[B")  # untracked b-new
        act(4)
        terminal.expect(b"PERMANENT")
        terminal.send(b"\r\x1b")  # Enter cannot execute; Esc cancels
        terminal.expect(b"File actions")
        assert (b / "b-new").exists()
        terminal.send(b"\x1b")
        terminal.expect(b"Space: select")
        act(0)
        terminal.expect(b"Confirm file action")
        terminal.send(b"\x19")
        terminal.expect(b"File action result")
        terminal.expect(b"Selected files staged")
        terminal.send(b"\r")
        terminal.expect(b"Space: select")
        terminal.send(b"\x1b[B")
        act(2)
        terminal.expect(b"Commit message")
        terminal.send(b"New file before branch\x13")
        terminal.expect(b"Confirm file action")
        terminal.expect(b"Current branch: main")
        terminal.send(b"\x19")
        terminal.expect(b"File action result")
        terminal.expect(b"Committed selected files on main")
        terminal.send(b"\r")
        terminal.expect(b"Space: select")
        terminal.send(b"\x0e")
        terminal.expect(b"Edit change")
        terminal.expect(b"Include a")
        assert git(b, "show", "HEAD:b-new") == "untracked\n"
        assert git(b, "show", "HEAD:z-keep") == "initial\n"
        assert git(a, "branch", "--show-current").strip() == "main"
        assert git(b, "branch", "--show-current").strip() == "main"
        terminal.close()
    finally:
        if terminal.process.poll() is None:
            terminal.process.kill(); terminal.process.wait(timeout=5)
print("PASS: reviewed per-file CLI/TUI actions, stash recovery, scoped index preservation, confirmations, and detached commit ownership")
