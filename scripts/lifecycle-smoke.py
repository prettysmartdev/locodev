#!/usr/bin/env python3
"""Local lifecycle failure-boundary checks; build lcd first. No external services."""
import concurrent.futures
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time

binary = str(Path(__file__).resolve().parents[1] / 'target/debug/lcd')
with tempfile.TemporaryDirectory(prefix='lcd-lifecycle-') as directory:
    root = Path(directory)
    home = root / 'home'
    home.mkdir()
    (root / 'api').mkdir()
    profile = home / 'fixture.toml'
    source = '''schema=1
name="lifecycle"
default_variant="dev"
[variants.dev]
api="dev"
[variants.other]
api="other"
[repos.api]
path="api"
test_safe_while_running=true
test={argv=["sh","-c","echo safe-test"]}
pull={argv=["sh","-c","touch pulled"]}
[repos.api.variants.dev]
command={argv=["sh","-c","echo $$ > service.pid; exec sleep 120"]}
ready={argv=["sh","-c","test -f service.pid"],timeout_secs=5}
[repos.api.variants.other]
command={argv=["sh","-c","echo $$ > service.pid; exec sleep 120"]}
ready={argv=["sh","-c","test -f service.pid"],timeout_secs=5}
'''
    profile.write_text(source)
    base = [binary, '--home', str(home), '--profile', str(profile)]

    def cli(*args, ok=True):
        result = subprocess.run(base + list(args), cwd=root / 'api', capture_output=True, text=True, timeout=15)
        assert (result.returncode == 0) == ok, (args, result.stdout, result.stderr)
        return result.stdout + result.stderr

    def poll(predicate):
        deadline = time.monotonic() + 8
        while not predicate():
            assert time.monotonic() < deadline, 'fixture did not reach expected condition'
            time.sleep(.01)

    cli('--request-id', 'launch', 'up')
    try:
        assert 'existing outcome' in cli('--request-id', 'launch', 'up')
        assert 'safe-test' in cli('test')
        cli('pull', ok=False)
        assert not (root / 'api/pulled').exists()
        current = cli('status')
        key = current.split('Environment ')[1].split()[0]
        profile.write_text('not valid TOML')
        assert key in cli('status')
        cli('preview', ok=False)
        profile.unlink()
        assert key in cli('--environment', key, 'status')
        profile.write_text(source.replace('default_variant="dev"', 'default_variant="other"'))
        assert 'variant dev' in cli('status')
        preview = cli('preview')
        generation = preview.split('lcd apply ')[1].split()[0]
        cli('apply', 'incorrect-generation', ok=False)
        assert 'variant dev' in cli('status')
        assert 'variant other' in cli('apply', generation)
        assert 'variant other' in cli('status')
    finally:
        cli('down')
    cli('down')
    cli('pull')
    assert (root / 'api/pulled').exists()

    # Detaching the initiating frontend during readiness must not cancel startup.
    profile.write_text(source.replace('test -f service.pid', 'test -f gate'))
    starter = subprocess.Popen(base + ['up'], cwd=root / 'api', stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        poll(lambda: 'api: starting' in cli('status'))
        starter.kill()
        starter.wait(timeout=5)
        assert 'operation' in cli('status')
        (root / 'api/gate').touch()
        poll(lambda: 'running;' in cli('status'))
        assert 'Completed' in cli('status')
    finally:
        if starter.poll() is None:
            starter.kill()
            starter.wait(timeout=5)
        cli('down')

    # Direct child supervisor allows deterministic SIGKILL, with verified fixture cleanup.
    profile.write_text(source)
    supervisor = subprocess.Popen(base + ['supervise'], cwd=root / 'api', stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    service_pid = None
    identity = None
    try:
        poll(lambda: 'running;' in cli('status'))
        service_pid = int((root / 'api/service.pid').read_text())
        identity = subprocess.check_output(['ps', '-p', str(service_pid), '-o', 'lstart='])
        supervisor.kill()
        supervisor.wait(timeout=5)
        assert 'unknown' in cli('status').lower()
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(lambda _: cli('up', ok=False), range(2)))
        assert all('startup failed' in result for result in results)
        assert 'unknown/unowned' in cli('down', ok=False)
        assert int((root / 'api/service.pid').read_text()) == service_pid
    finally:
        if supervisor.poll() is None:
            supervisor.terminate()
            supervisor.wait(timeout=5)
        if service_pid and subprocess.run(['ps', '-p', str(service_pid)], capture_output=True).returncode == 0:
            assert subprocess.check_output(['ps', '-p', str(service_pid), '-o', 'lstart=']) == identity
            os.killpg(service_pid, signal.SIGKILL)
        supervisor.stderr.close()
print('Lifecycle smoke passed: retries, safe tests, generation apply, deleted source, SIGKILL fences and concurrent recovery.')
