#!/usr/bin/env bash
# Installs Playwright's Chromium and the Ubuntu packages it needs on a GitHub
# runner (ci.yml, release.yml). Run from frontend/ after `npm ci`.
#
# The packages come from the runner's Ubuntu mirror, which now and then serves
# them at about 80 kB/s: the 36 MB once took 7.5 minutes of one browser shard.
# apt therefore keeps the .deb files in $PLAYWRIGHT_APT_CACHE, which the
# workflow restores and saves with actions/cache. apt still reads the current
# package index and uses a cached file only when its version and checksum
# match; anything newer is downloaded as before. The browser itself comes from
# Playwright's CDN in a few seconds and is not cached.
#
# Usage: PLAYWRIGHT_APT_CACHE=<dir> bash scripts/ci-install-playwright-chromium.sh

set -euo pipefail

cache_dir="${PLAYWRIGHT_APT_CACHE:?directory for the cached .deb files}"
mkdir -p "$cache_dir/partial"

printf '%s\n' \
  "Dir::Cache::Archives \"$cache_dir/\";" \
  'APT::Keep-Downloaded-Packages "true";' \
  'Binary::apt::APT::Keep-Downloaded-Packages "true";' \
  | sudo tee /etc/apt/apt.conf.d/99gmed-playwright-cache >/dev/null

npx playwright install --with-deps chromium

# Drop files of versions the mirror no longer offers, so the cache does not
# grow with every Ubuntu update.
sudo apt-get autoclean -qq

# apt wrote the files as root; actions/cache runs as the runner user.
sudo chown -R "$(id -u):$(id -g)" "$cache_dir"
rm -rf "$cache_dir/partial" "$cache_dir/lock"
