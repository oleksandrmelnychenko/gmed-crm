#!/usr/bin/env bash
# Smoke test of the local scan bridge (`gmed-scan serve`) as a browser
# would use it, against a real binary:
#
#   check-bridge.sh <gmed-scan binary> [port]
#
# Status for an allowed Origin with CORS headers, 403 without CORS headers
# for another origin, the preflight with Private Network Access, and no
# scan without an Origin. No scanner is needed. Used by
# .github/workflows/scan-agent.yml on Linux, macOS and Windows (Git Bash).
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "usage: $0 <gmed-scan binary> [port]" >&2
  exit 2
fi
binary="$1"
port="${2:-47999}"
base="http://127.0.0.1:$port"
console="https://console.gmed-health.com"

home="$(mktemp -d)"
home_for_binary="$home"
if command -v cygpath >/dev/null 2>&1; then
  home_for_binary="$(cygpath -w "$home")"
fi
GMED_SCAN_HOME="$home_for_binary" "$binary" serve --port "$port" >"$home/serve.out" 2>&1 &
pid=$!
cleanup() {
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  rm -rf "$home" 2>/dev/null || true
}
trap cleanup EXIT

for _ in $(seq 1 50); do
  if curl -fsS -o /dev/null "$base/v1/status" 2>/dev/null; then
    break
  fi
  sleep 0.2
done

fail() {
  echo "::error::$1"
  cat "$home/serve.out" || true
  exit 1
}

echo "== status, allowed Origin"
headers="$(curl -sS -D - -o "$home/status.json" -H "Origin: $console" "$base/v1/status")"
echo "$headers"
cat "$home/status.json"
echo
grep -qi "^HTTP/1.1 200" <<<"$headers" || fail "status did not answer 200"
grep -qi "^access-control-allow-origin: $console" <<<"$headers" || fail "no CORS header for the console origin"
grep -q '"busy":false' "$home/status.json" || fail "unexpected status body"

echo "== status, other Origin"
headers="$(curl -sS -D - -o "$home/refused.json" -H "Origin: https://console.gmed-health.com.evil.example" "$base/v1/status")"
echo "$headers"
grep -qi "^HTTP/1.1 403" <<<"$headers" || fail "a foreign origin was not refused"
if grep -qi "^access-control-" <<<"$headers"; then
  fail "a refused origin got CORS headers"
fi

echo "== preflight with Private Network Access"
headers="$(curl -sS -D - -o /dev/null -X OPTIONS \
  -H "Origin: $console" \
  -H "Access-Control-Request-Method: POST" \
  -H "Access-Control-Request-Headers: content-type" \
  -H "Access-Control-Request-Private-Network: true" \
  "$base/v1/scan")"
echo "$headers"
grep -qi "^HTTP/1.1 204" <<<"$headers" || fail "preflight did not answer 204"
grep -qi "^access-control-allow-private-network: true" <<<"$headers" || fail "no Private Network Access answer"

echo "== scan without Origin"
code="$(curl -sS -o /dev/null -w '%{http_code}' -X POST -H "Content-Type: application/json" -d '{}' "$base/v1/scan")"
[[ "$code" == 403 ]] || fail "a scan without Origin answered $code"

echo "== rebinding Host"
code="$(curl -sS -o /dev/null -w '%{http_code}' -H "Host: rebind.example:$port" "$base/v1/status")"
[[ "$code" == 403 ]] || fail "a foreign Host answered $code"

echo "The scan bridge answers as expected."
