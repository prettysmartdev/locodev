#!/usr/bin/env python3
"""0008 PTY interactions; only temporary profiles and foreground fixture services."""
import json
import os
import pathlib
import subprocess
import tempfile
import time

binary = str(pathlib.Path(__file__).resolve().parents[1] / 'target/debug/lcd')


from terminal_fixture import Terminal


with tempfile.TemporaryDirectory(prefix='lcd-terminal-') as temporary:
    root = pathlib.Path(temporary)
    (root / 'api').mkdir()
    (root / 'source').mkdir()
    home = root / 'home'
    home.mkdir()
    profile = home / 'fixture.toml'
    profile.write_text('root=' + json.dumps(str(root)) + '\n' + '''schema=1
name="terminal"
default_variant="dev"
[variants.dev]
api="dev"
[variants.other]
api="other"
[repos.source]
path="source"
[repos.api]
path="api"
test_safe_while_running=true
test={argv=["sh","-c","echo $$ > test.pid; while [ ! -f release ]; do sleep 0.1; done; echo test-done"],timeout_secs=10}
urls={web="http://localhost:3456/app"}
[repos.api.variants.dev]
requires_present=["source"]
command={argv=["sh","-c","echo $$ > service.pid; i=0; while [ $i -lt 100 ]; do echo log-line-$i; i=$((i+1)); done; exec sleep 120"]}
[repos.api.variants.other]
requires_present=["source"]
command={argv=["sh","-c","echo $$ > service.pid; echo other-generation; exec sleep 120"]}
''')
    base = [binary, '--home', str(home), '--profile', str(profile)]

    def cli(*args):
        result = subprocess.run(base + list(args), cwd=root, capture_output=True, text=True,
                                timeout=15, env={**os.environ, 'NO_COLOR': '1'})
        assert result.returncode == 0, (args, result.stdout, result.stderr)
        assert '\x1b' not in result.stdout + result.stderr, 'piped output contained terminal controls'
        return result.stdout

    def until(condition, terminal):
        deadline = time.monotonic() + 10
        while not condition():
            terminal.read()
            assert time.monotonic() < deadline, '\n'.join(''.join(row) for row in terminal.screen)

    terminal = None
    try:
        terminal = Terminal(base + ['tui'], root)
        terminal.expect(b'Live logs')
        terminal.send(b'\x15')
        terminal.expect(b'Confirm start')
        assert not list((home / 'data').glob('*.owner')), 'Ctrl+U started without confirmation'
        terminal.send(b'\x1b')
        until(lambda: 'Confirm start' not in ' '.join(''.join(row) for row in terminal.screen), terminal)
        assert not list((home / 'data').glob('*.owner')), 'Esc started services'
        terminal.send(b'\x15')
        terminal.expect(b'Confirm start')
        terminal.send(b'\r')
        terminal.expect(b'log-line-99')
        def close_dialog(title):
            terminal.send(b'\x1b')
            until(lambda: title not in ' '.join(''.join(row) for row in terminal.screen), terminal)
            terminal.expect(b'Live logs')

        terminal.send(b'\x13')  # enlarge operation output
        terminal.expect(b'Operation output')
        terminal.send(b'\x13')  # restore logs
        terminal.send(b'\x07')
        terminal.expect(b'Git operations')
        terminal.send(b'\x1b[C')
        terminal.expect('› New change'.encode())
        terminal.send(b'\x1b[B')
        terminal.expect('› Edit change'.encode())
        terminal.send(b'\x1b[D')
        terminal.expect('› Review change'.encode())
        terminal.send(b'\x1b[A')
        terminal.expect('› Inspect files'.encode())
        close_dialog('Git operations')
        terminal.send(b'\x0f')
        terminal.expect(b'Profile URLs')
        terminal.expect(b'http://localhost:3456/app')
        close_dialog('Profile URLs')
        terminal.send(b'\x10git\r')
        terminal.expect(b'Git operations')
        close_dialog('Git operations')
        terminal.send(b'\x10urls\r')
        terminal.expect(b'Profile URLs')
        close_dialog('Profile URLs')
        terminal.send(b'\x03')
        terminal.expect(b'Confirm shutdown')
        terminal.send(b'\r')  # stop but keep the TUI open
        until(lambda: not list((home / 'data').glob('*.owner')), terminal)
        terminal.expect(b'0 active')
        assert terminal.process.poll() is None, 'Enter shutdown exited the TUI'
        terminal.send(b'\x15')
        terminal.expect(b'Confirm start')
        terminal.send(b'\r')
        until(lambda: bool(list((home / 'data').glob('*.owner'))), terminal)
        terminal.expect(b'0 active')
        terminal.send(b'\x11')
        terminal.expect(b'Confirm detach')
        assert terminal.process.poll() is None, 'first Ctrl+Q detached'
        terminal.send(b'\x1b')
        terminal.expect(b'Live logs')
        assert terminal.process.poll() is None, 'Esc detached'
        terminal.send(b'f/line-50\r')
        terminal.expect(b'search retained: line-50')
        terminal.send(b'\x04\x1b[17~\x1b[17~')  # presence repo; logs -> output -> details
        terminal.expect(b'present-only')
        terminal.send(b'\x10')  # Ctrl+P opens fuzzy palette
        terminal.expect(b'Commands')
        terminal.send(b'vrnt\r')  # End selects variant
        terminal.expect(b'Available:')
        terminal.send(b'other\r')
        terminal.expect(b'Variant selected for review')
        terminal.send(b'\x10preview\r')
        terminal.expect(b'Stop generation')
        terminal.send(b'\x10apply\r')
        until(lambda: 'variant other' in cli('status'), terminal)
        terminal.expect(b'0 active')
        terminal.resize(12, 40)
        terminal.send(b'\x10')
        terminal.expect(b'Commands')
        terminal.send(b'\x1b')
        terminal.expect(b'Ctrl+P palette')
        terminal.send(b'\x14')  # Ctrl+T: progress must render before command completion
        until(lambda: (root / 'api/test.pid').exists(), terminal)
        terminal.send(b'\x1b[17~\x1b[17~')  # details -> logs -> output
        terminal.expect(b'1 active')  # full command text may wrap outside this tiny viewport
        terminal.send(b'\x03')  # confirmation remains accessible while busy
        terminal.expect(b'Confirm shutdown')
        assert list((home / 'data').glob('*.owner')), 'first Ctrl+C stopped services'
        terminal.send(b'\x1b')
        terminal.expect(b'Operation output')
        assert list((home / 'data').glob('*.owner')), 'Esc stopped services'
        terminal.send(b'\x03')
        terminal.expect(b'Confirm shutdown')
        terminal.send(b'\x03')
        until(lambda: not list((home / 'data').glob('*.owner')), terminal)
        until(lambda: terminal.process.poll() is not None, terminal)
        assert terminal.process.returncode == 0, 'confirmed shutdown did not exit cleanly'
        (root / 'api/release').write_text('release')
        terminal.close()
        terminal = None
        cli('up')
        assert 'variant dev' in cli('status')
        terminal = Terminal(base + ['tui'], root)
        terminal.expect(b'Live logs')
        terminal.close()
        terminal = None
        assert 'api:dev' in cli('status'), 'detach stopped services'
    finally:
        (root / 'api/release').write_text('release')
        if terminal is not None:
            if terminal.process.poll() is None:
                terminal.process.kill()
            terminal.process.wait(timeout=5)
            os.close(terminal.master)
            os.close(terminal.slave)
        subprocess.run(base + ['down'], cwd=root, capture_output=True, timeout=15)
print('PASS: palette/arguments, search, presence role, variant preview/apply, resize, busy down, terminal restoration, reconnect, plain NO_COLOR output')

# A configuration apply may remove the selected log repository entirely.
# Its disappearance must not prevent the new environment view from being installed.
with tempfile.TemporaryDirectory(prefix='lcd-replaced-repo-') as temporary:
    root = pathlib.Path(temporary)
    home = root / 'home'
    home.mkdir()
    for name in ('a', 'b'):
        (root / name).mkdir()
    profile = home / 'fixture.toml'

    def write_profile(name):
        profile.write_text('root=' + json.dumps(str(root)) + '\n' + f'''schema=1
name="replacement"
default_variant="dev"
[variants.dev]
{name}="dev"
[repos.{name}]
path="{name}"
[repos.{name}.variants.dev]
command={{argv=["sh","-c","echo {name}-generation; exec sleep 120"]}}
''')

    base = [binary, '--home', str(home), '--profile', str(profile)]
    terminal = None
    try:
        write_profile('a')
        cli('up')
        terminal = Terminal(base + ['tui'], root)
        terminal.expect(b'a:dev')
        terminal.expect(b'a-generation')
        write_profile('b')
        token = cli('preview').split('lcd apply ')[1].strip()
        cli('apply', token)
        terminal.expect(b'b:dev')
        terminal.expect(b'b-generation')
        terminal.expect(b'Live logs')
        screen = '\n'.join(''.join(row) for row in terminal.screen)
        assert 'a:dev' not in screen, screen
        print('PASS: removed repository switches logs and installs new live status')
    finally:
        if terminal:
            terminal.close()
        cli('down')
