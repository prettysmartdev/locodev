#!/usr/bin/env python3
"""0008 PTY interactions; only temporary profiles and foreground fixture services."""
import codecs
import re
import json
import fcntl
import os
import pathlib
import pty
import select
import struct
import subprocess
import tempfile
import termios
import time

binary = str(pathlib.Path(__file__).resolve().parents[1] / 'target/debug/lcd')


class Terminal:
    def __init__(self, argv, cwd):
        self.master, self.slave = pty.openpty()
        self.pending = ""
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.x = self.y = 0
        self.before = termios.tcgetattr(self.slave)
        self.resize(40, 160)
        self.process = subprocess.Popen(argv, cwd=cwd, stdin=self.slave, stdout=self.slave,
                                        stderr=self.slave, env={**os.environ, 'TERM': 'xterm-256color', 'NO_COLOR': '1'})
        self.output = b''

    def resize(self, rows, cols):
        self.rows, self.cols = rows, cols
        self.screen = [[' '] * cols for _ in range(rows)]
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack('HHHH', rows, cols, 0, 0))

    def send(self, data):
        os.write(self.master, data)

    def read(self):
        if select.select([self.master], [], [], 0.05)[0]:
            chunk = os.read(self.master, 65536)
            self.output = (self.output + chunk)[-262144:]
            self.pending += self.decoder.decode(chunk)
            # Ratatui emits absolute cursor positions, erase and SGR sequences.
            while self.pending:
                if self.pending.startswith('\x1b['):
                    match = re.match(r'\x1b\[([0-?]*)([ -/]*)([@-~])', self.pending)
                    if not match:
                        break
                    args, _, command = match.groups()
                    numbers = [int(n) if n else 0 for n in args.lstrip('?').split(';')]
                    if command in ('H', 'f'):
                        self.y = max(0, numbers[0] - 1)
                        self.x = max(0, (numbers[1] if len(numbers) > 1 else 1) - 1)
                    elif command == 'J' and numbers[0] == 2:
                        self.screen = [[' '] * self.cols for _ in range(self.rows)]
                    elif command == 'K' and self.y < self.rows:
                        start = 0 if numbers[0] == 2 else self.x
                        self.screen[self.y][start:] = [' '] * max(0, self.cols-start)
                    self.pending = self.pending[match.end():]
                    continue
                if self.pending == '\x1b':
                    break
                char, self.pending = self.pending[0], self.pending[1:]
                if char == '\r':
                    self.x = 0
                elif char == '\n':
                    self.y += 1
                elif ord(char) >= 32:
                    if self.y < self.rows and self.x < self.cols:
                        self.screen[self.y][self.x] = char
                    self.x += 1

    def expect(self, text):
        deadline = time.monotonic() + 8
        def plain():
            return ' '.join(''.join(row) for row in self.screen).encode()

        while text not in plain():
            self.read()
            assert self.process.poll() is None, self.output[-4000:]
            assert time.monotonic() < deadline, (text, plain()[-3000:])
        self.output = b''

    def close(self):
        if self.process.poll() is None:
            self.send(b'\x11')
        self.process.wait(timeout=5)
        assert self.process.returncode == 0
        assert termios.tcgetattr(self.slave) == self.before, 'terminal modes not restored'
        os.close(self.master)
        os.close(self.slave)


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
        cli('up')
        terminal = Terminal(base + ['tui'], root)
        terminal.expect(b'log-line-99')
        terminal.send(b'f/line-50\r')
        terminal.expect(b'search retained: line-50')
        terminal.send(b'\t\x1b[17~\x1b[17~')  # presence repo; logs -> output -> details
        terminal.expect(b'present-only')
        terminal.send(b'\x08')  # Ctrl+H is reported as Backspace by terminals
        terminal.expect(b'Commands')
        terminal.send(b'\x1b[F\r')  # End selects variant
        terminal.expect(b'Available:')
        terminal.send(b'other\r')
        terminal.expect(b'Variant selected for review')
        terminal.send(b'\x07')
        terminal.expect(b'Stop generation')
        terminal.send(b'\x01')
        until(lambda: 'variant other' in cli('status'), terminal)
        terminal.expect(b'0 active')
        terminal.resize(12, 40)
        terminal.send(b'\x08')
        terminal.expect(b'Commands')
        terminal.send(b'\x1b')
        terminal.expect(b'Ctrl+H palette')
        terminal.send(b'\x14')  # Ctrl+T: progress must render before command completion
        until(lambda: (root / 'api/test.pid').exists(), terminal)
        terminal.send(b'\x1b[17~\x1b[17~')  # details -> logs -> output
        terminal.expect(b'test')
        terminal.send(b'\x04')  # down remains accessible while test observer is busy
        until(lambda: not list((home / 'data').glob('*.owner')), terminal)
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
