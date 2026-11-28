#!/bin/sh
set -eu
git config --local user.name 'Connor Hicks'
git config --local user.email connorjhicks@gmail.com
git config --local user.useConfigOnly true
git config --local core.hooksPath .githooks
python3 scripts/check-git-identity.py --current
