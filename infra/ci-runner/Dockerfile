# GitHub Actions runner for the CI jobs the owner's PC takes over while the
# repository is private (scripts/ci-runner-pc.ps1). The jobs run inside this
# container with a Docker daemon of their own: they see neither the files of
# the PC nor the containers and ports of its other projects.
FROM ubuntu:24.04

ARG RUNNER_VERSION=2.339.1
ARG RUNNER_SHA256=54f810059f43463d2caf9d57fec2fc04fab8f57fd207c6d77be57ff7f07ba11f

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential ca-certificates cmake curl docker-buildx docker-compose-v2 docker.io \
      file git iptables jq libssl-dev pkg-config python3 python3-venv rsync sudo tini tzdata unzip \
      xz-utils zstd \
 && rm -rf /var/lib/apt/lists/*

RUN useradd --create-home --shell /bin/bash runner \
 && usermod -aG docker runner \
 && echo 'runner ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/runner \
 && mkdir -p /opt/runner /cache \
 && curl -fsSL -o /tmp/runner.tar.gz \
      "https://github.com/actions/runner/releases/download/v${RUNNER_VERSION}/actions-runner-linux-x64-${RUNNER_VERSION}.tar.gz" \
 && echo "${RUNNER_SHA256}  /tmp/runner.tar.gz" | sha256sum --check \
 && tar -xzf /tmp/runner.tar.gz -C /opt/runner \
 && rm /tmp/runner.tar.gz \
 && /opt/runner/bin/installdependencies.sh \
 && chown -R runner:runner /opt/runner /cache

# ImageOS and ImageVersion are part of cache keys in ci.yml. The build output
# lives outside the workspace, which actions/checkout cleans for every job.
ENV ImageOS=ubuntu24 \
    ImageVersion=gmed-pc \
    AGENT_TOOLSDIRECTORY=/cache/tools \
    RUNNER_TOOL_CACHE=/cache/tools \
    CARGO_TARGET_DIR=/cache/target \
    GMED_TEST_THREADS=12 \
    ACTIONS_RUNNER_HOOK_JOB_STARTED=/usr/local/bin/gmed-job-started.sh

COPY entrypoint.sh /usr/local/bin/gmed-runner
COPY job-started.sh /usr/local/bin/gmed-job-started.sh
RUN chmod 755 /usr/local/bin/gmed-runner /usr/local/bin/gmed-job-started.sh
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/gmed-runner"]
