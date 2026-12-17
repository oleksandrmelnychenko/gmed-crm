#!/usr/bin/env bash
# Starts the container's own Docker daemon, then the runner.
#   register <repo-url>   reads a registration token from stdin, once
#   run                   takes jobs until the container stops
#   exec <command...>     runs a command as the runner user (local test)
set -euo pipefail

state=/cache/runner-state
install -d -o runner -g runner -m 755 /cache /cache/tools /cache/target
install -d -o runner -g runner -m 700 "$state"

as_runner() { sudo -u runner -H --preserve-env=ImageOS,ImageVersion,AGENT_TOOLSDIRECTORY,RUNNER_TOOL_CACHE,CARGO_TARGET_DIR,GMED_TEST_THREADS,ACTIONS_RUNNER_HOOK_JOB_STARTED "$@"; }

start_docker() {
  rm -f /var/run/docker.pid /var/run/docker.sock
  dockerd --host unix:///var/run/docker.sock > /var/log/dockerd.log 2>&1 &
  for _ in $(seq 1 60); do
    docker info >/dev/null 2>&1 && break
    sleep 1
  done
  docker info >/dev/null 2>&1 || { tail -n 30 /var/log/dockerd.log >&2; exit 1; }
  # Left over from a job that was interrupted.
  docker ps -aq | xargs -r docker rm -fv >/dev/null
}

case "${1:-run}" in
  register)
    read -r token
    # PowerShell sends a carriage return, sometimes a byte order mark.
    token="${token//[^A-Za-z0-9]/}"
    cd /opt/runner
    as_runner ./config.sh --unattended --replace --url "${2:?repository URL}" --token "$token" \
      --name gmed-pc --labels gmed-pc --no-default-labels --work /cache/work >/dev/null
    install -o runner -g runner -m 600 .runner .credentials .credentials_rsaparams "$state/"
    echo "registered as gmed-pc"
    ;;
  run)
    test -f "$state/.runner" || { echo "not registered" >&2; exit 1; }
    install -o runner -g runner -m 600 "$state"/.runner "$state"/.credentials "$state"/.credentials_rsaparams /opt/runner/
    start_docker
    cd /opt/runner
    exec sudo -u runner -H --preserve-env=ImageOS,ImageVersion,AGENT_TOOLSDIRECTORY,RUNNER_TOOL_CACHE,CARGO_TARGET_DIR,GMED_TEST_THREADS,ACTIONS_RUNNER_HOOK_JOB_STARTED ./run.sh
    ;;
  exec)
    shift
    start_docker
    as_runner "$@"
    ;;
  *)
    echo "unknown command: $1" >&2
    exit 2
    ;;
esac
