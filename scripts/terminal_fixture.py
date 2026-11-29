"""PTY screen reader shared by isolated terminal smoke tests."""
import codecs
import re
import fcntl
import os
import pty
import select
import struct
import subprocess
import termios
import time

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
            self.expect(b'Confirm detach')
            self.send(b'\x11')
        self.process.wait(timeout=5)
        assert self.process.returncode == 0
        assert termios.tcgetattr(self.slave) == self.before, 'terminal modes not restored'
        os.close(self.master)
        os.close(self.slave)
