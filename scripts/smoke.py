#!/usr/bin/env python3
"""Optional local PTY/CLI smoke test; build lcd first. Requires Python 3.11+."""
import os, pathlib, subprocess, tempfile, time, pty, fcntl, termios, struct, select, json, tomllib
repo=pathlib.Path(__file__).resolve().parents[1]
binary=str(repo/'target/debug/lcd')
with tempfile.TemporaryDirectory(prefix='lcd-smoke-') as tmp:
    root=pathlib.Path(tmp); home=root/'home';home.mkdir();(root/'api'/'src').mkdir(parents=True);(root/'web').mkdir()
    profile=home/'smoke.toml'
    profile.write_text('''schema=1
name="smoke"
default_variant="dev"
[variants.dev]
api="dev"
web="dev"
[repos.api]
path="api"
urls={admin="http://localhost:3456/admin"}
test={argv=["sh","-c","echo tests-ok"]}
pull={argv=["sh","-c","echo pull-ok"]}
[repos.api.variants.dev]
command={argv=["sh","-c","echo service-started; exec sleep 60"]}
[repos.web]
path="web"
test={argv=["sh","-c","echo tests-ok"]}
pull={argv=["sh","-c","echo pull-ok"]}
[repos.web.variants.dev]
command={argv=["sleep","60"]}
dependencies={api="dev"}
''')
    base=[binary,'--home',str(home)]
    def cli(*args,cwd=None):
        p=subprocess.run(base+list(args),cwd=cwd or root/'api'/'src',capture_output=True,text=True,timeout=12)
        assert p.returncode==0,(args,p.stdout,p.stderr)
        return p.stdout
    assert 'api:dev' in cli('plan')
    assert 'web:dev' in cli('up')
    try:
        assert 'api:dev' in cli('status',cwd=root/'web')
        assert 'service-started' in cli('logs','api')
        replay=subprocess.run(base+['logs','api','--print-cursor'],cwd=root/'api',capture_output=True,text=True,timeout=12)
        assert replay.returncode==0,(replay.stdout,replay.stderr)
        token=replay.stderr.strip()
        assert token and cli('logs','api','--cursor',token)==''
        wrong=subprocess.run(base+['logs','web','--cursor',token],cwd=root/'api',capture_output=True,text=True,timeout=12)
        assert wrong.returncode!=0 and 'different repository or generation' in wrong.stderr
        assert 'http://localhost:3456/admin' in cli('urls')
        for rows,cols,crash in [(40,160,True),(12,40,False)]:
            master,slave=pty.openpty();fcntl.ioctl(slave,termios.TIOCSWINSZ,struct.pack('HHHH',rows,cols,0,0))
            p=subprocess.Popen(base+['tui'],cwd=root/'web',stdin=slave,stdout=slave,stderr=slave,env={**os.environ,'TERM':'xterm-256color'})
            os.close(slave);output=b'';deadline=time.monotonic()+4
            while time.monotonic()<deadline:
                if select.select([master],[],[],0.1)[0]:
                    output+=os.read(master,65536)
                    if b'Live' in output and b'logs' in output:break
                if p.poll() is not None:break
            if not (b'Live' in output and b'logs' in output):
                p.kill();p.wait(timeout=4);os.close(master)
                raise AssertionError('TUI failed to render logs')
            if crash:p.kill()
            else:os.write(master,b'\x11\x11')
            p.wait(timeout=4);os.close(master)
            assert 'web:dev' in cli('status'), 'frontend exit stopped services'
        assert 'stopped' in cli('down')
        assert 'tests-ok' in cli('test')
        assert 'pull-ok' in cli('pull')
        # Failed service launch must not return successful up.
        profile.write_text(profile.read_text().replace('command={argv=["sleep","60"]}','command={argv=["/does-not-exist"]}'))
        p=subprocess.run(base+['up'],cwd=root/'web',capture_output=True,text=True,timeout=12)
        assert p.returncode!=0 and 'startup failed' in p.stderr,p
    finally:
        subprocess.run(base+['down'],cwd=root/'web',capture_output=True,timeout=12)
json.loads((repo/'.awman/config.json').read_text())
for path in [repo/'aspec/workflows/implement.toml',repo/'examples/fullstack.toml']:
    tomllib.loads(path.read_text())
print('PASS: nested/sibling discovery, background up, logs, URLs, TUI at 160x40 and 40x12, crash/detach reattachment, down, test/pull, failed up, awman JSON/workflow TOML')
