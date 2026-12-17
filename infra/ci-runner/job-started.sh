#!/usr/bin/env bash
# Before every job: the jobs are written for a fresh machine and leave their
# database containers and temporary files behind.
set -euo pipefail
docker ps -aq | xargs -r docker rm -fv >/dev/null
find /tmp -mindepth 1 -maxdepth 1 -user runner -exec rm -rf {} +
