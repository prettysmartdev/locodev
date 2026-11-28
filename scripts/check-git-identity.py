#!/usr/bin/env python3
"""Reject commit identities other than cohix (and GitHub's merge committer)."""
import re
import subprocess
import sys
from pathlib import Path

EMAIL = 'connorjhicks@gmail.com'
NAME = 'Connor Hicks'


def git(*args):
    return subprocess.check_output(['git', *args], text=True)


def identity(value, committer=False):
    match = re.match(r'^(.*?) <([^>]+)>', value)
    allowed = {(NAME, EMAIL)}
    if committer:
        allowed.add(('GitHub', 'noreply@github.com'))
    if not match or match.groups() not in allowed:
        raise ValueError(f'Unexpected Git identity: {value}. Use {NAME} <{EMAIL}> (cohix).')


def message(value):
    for line in value.splitlines():
        if line.lower().startswith('co-authored-by:'):
            identity(line.split(':', 1)[1].strip())


def history(ref):
    for oid in git('rev-list', ref).splitlines():
        raw = git('cat-file', 'commit', oid)
        headers, body = raw.split('\n\n', 1)
        for line in headers.splitlines():
            if line.startswith('author '):
                identity(line[7:])
            elif line.startswith('committer '):
                identity(line[10:], committer=True)
        message(body)


def main():
    mode = sys.argv[1]
    if mode == '--current':
        identity(git('var', 'GIT_AUTHOR_IDENT').strip())
        identity(git('var', 'GIT_COMMITTER_IDENT').strip())
    elif mode == '--message':
        message(Path(sys.argv[2]).read_text())
    elif mode == '--history':
        for ref in sys.argv[2:]:
            history(ref)
    elif mode == '--push':
        for line in sys.stdin:
            _, local_oid, _, _ = line.split()
            if set(local_oid) != {'0'}:
                history(local_oid)
    else:
        raise ValueError(f'Unknown mode: {mode}')


if __name__ == '__main__':
    try:
        main()
    except (ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
