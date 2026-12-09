#!/usr/bin/env bash
# One shard of the Rust test gate on a GitHub-hosted runner (ci.yml and
# release.yml). Together the shards run exactly what
# `cargo test --workspace --locked --no-fail-fast` ran: every test of every
# workspace target (cargo-nextest, one process per test, in parallel across
# the test binaries) and, in shard 1, the doc tests (nextest does not run
# those).
#
# All DB suites of the shard share one throwaway PostgreSQL on this runner and
# one migrated template (TEST_DATABASE_SHARED_TEMPLATE): each test copies the
# template into its own database, as before.
#
# Usage: scripts/ci-rust-tests.sh <shard> <shard-count> <workflow-file>

set -euo pipefail

shard="${1:?shard number}"
shards="${2:?shard count}"
workflow_file="${3:?workflow file for the failure annotation}"
test_threads="${GMED_TEST_THREADS:-8}"
postgres_image="${TEST_DATABASE_IMAGE:-postgres:16-alpine}"
container="gmed-ci-test-postgres"

for attempt in 1 2 3; do
  if docker pull "$postgres_image"; then
    break
  fi
  if [ "$attempt" -eq 3 ]; then
    exit 1
  fi
  sleep "$((attempt * 5))"
done

# A throwaway test server: durability buys nothing (same flags the harness
# uses for its own container). Room for every parallel test process.
# Trust auth (the port is bound to 127.0.0.1 only): with a password every
# connection runs the SCRAM handshake, a connection a finished test left
# half-opened sits in it, and DROP DATABASE waits for it (ProcSignalBarrier)
# until authentication_timeout, 60 s per test. A short timeout instead kills
# real handshakes of the debug-built tests under load (sqlx reads EOF, the
# request fails with 500/401). With trust there is no handshake to wait in.
docker run -d --rm --name "$container" --shm-size=1g \
  -e POSTGRES_USER=postgres -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=postgres \
  -e POSTGRES_HOST_AUTH_METHOD=trust \
  -p 127.0.0.1:5432:5432 \
  "$postgres_image" \
  -c fsync=off -c synchronous_commit=off -c full_page_writes=off \
  -c max_connections=500 >/dev/null
for _ in $(seq 1 60); do
  if docker exec "$container" pg_isready -h 127.0.0.1 -U postgres -d postgres >/dev/null 2>&1; then
    break
  fi
  sleep 1
done
docker exec "$container" pg_isready -h 127.0.0.1 -U postgres -d postgres

export TEST_DATABASE_ADMIN_URL="postgres://postgres:postgres@127.0.0.1:5432/postgres"
export TEST_DATABASE_SHARED_TEMPLATE="gmed_ci_template"

annotate_failure() {
  local log="$1" details
  # A log without any of these lines (psql output) must still be annotated:
  # under `set -e` and pipefail a grep without a match used to end the script
  # here, so the job failed with nothing but "exit code 1".
  details="$(sed -E 's/\x1b\[[0-9;]*m//g' "$log" \
    | { grep -E '^ *(FAIL|SIGSEGV|SIGABRT|SIGKILL|TIMEOUT|LEAK) |^---- |panicked at|assertion|^  left:|^ right:|^failures:$|^test result: FAILED|^error: |ERROR: ' || true; } \
    | tail -n 80)"
  if [ -z "$details" ]; then
    details="$(tail -c 8000 "$log")"
  fi
  details="${details//'%'/'%25'}"
  details="${details//$'\r'/'%0D'}"
  details="${details//$'\n'/'%0A'}"
  echo "::error file=${workflow_file},title=Rust tests failed (shard ${shard}/${shards})::$details"
}

status=0
test_log="$(mktemp)"
set +e
cargo nextest run --workspace --locked --profile ci \
  --partition "count:${shard}/${shards}" --test-threads "$test_threads" 2>&1 | tee "$test_log"
nextest_status="${PIPESTATUS[0]}"
set -e
if [ "$nextest_status" -ne 0 ]; then
  annotate_failure "$test_log"
  status="$nextest_status"
fi

if [ "$shard" -eq 1 ]; then
  doc_log="$(mktemp)"
  set +e
  cargo test --workspace --locked --no-fail-fast --doc 2>&1 | tee "$doc_log"
  doc_status="${PIPESTATUS[0]}"
  set -e
  if [ "$doc_status" -ne 0 ]; then
    annotate_failure "$doc_log"
    status="$doc_status"
  fi

  # Verify every SQL statement in scripts/prod-data-checks.sql still parses and
  # runs cleanly against the latest migrated schema (catches column/table drift).
  if [ -f scripts/prod-data-checks.sql ] && docker exec "$container" psql -h 127.0.0.1 -U postgres -d postgres -tAc \
      "SELECT 1 FROM pg_database WHERE datname = '${TEST_DATABASE_SHARED_TEMPLATE}'" | grep -q 1; then
    sql_log="$(mktemp)"
    set +e
    sed '/^\\set ON_ERROR_STOP/d' scripts/prod-data-checks.sql \
      | docker exec -i "$container" psql -h 127.0.0.1 -U postgres -d "$TEST_DATABASE_SHARED_TEMPLATE" \
          -X -v ON_ERROR_STOP=1 -P pager=off >"$sql_log" 2>&1
    sql_status="$?"
    set -e
    if [ "$sql_status" -ne 0 ]; then
      annotate_failure "$sql_log"
      status="$sql_status"
    fi

    # Verify least-privilege parser role grants apply cleanly against the
    # latest migrated schema and deny access to sensitive tables.
    if [ -f scripts/sql/ensure-parser-role-grants.sql ]; then
      parser_role_log="$(mktemp)"
      set +e
      {
        cat <<'SQL'
CREATE ROLE gmed_parser_ci LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION PASSWORD 'ci-parser-test';
SQL
        cat scripts/sql/ensure-parser-role-grants.sql
        cat <<'SQL'
SET ROLE gmed_parser_ci;
SELECT id FROM clinical_document_imports LIMIT 1;
SELECT id FROM document_auto_naming_jobs LIMIT 1;
SELECT id, storage_key FROM documents LIMIT 1;
SELECT id, first_name, last_name, patient_id FROM patients LIMIT 1;
DO $$
DECLARE
  denied_tables text[] := ARRAY['users', 'refresh_tokens', 'audit_log', 'invoices', 'direct_messages', 'leads'];
  tbl text;
BEGIN
  FOREACH tbl IN ARRAY denied_tables LOOP
    BEGIN
      EXECUTE format('SELECT 1 FROM %I LIMIT 1', tbl);
      RAISE EXCEPTION 'gmed_parser_ci unexpectedly allowed to SELECT from %', tbl;
    EXCEPTION WHEN insufficient_privilege THEN
      NULL;
    END;
  END LOOP;
  BEGIN
    EXECUTE 'SELECT birth_date FROM patients LIMIT 1';
    RAISE EXCEPTION 'gmed_parser_ci unexpectedly allowed to read patients.birth_date';
  EXCEPTION WHEN insufficient_privilege THEN
    NULL;
  END;
  BEGIN
    EXECUTE 'DELETE FROM documents WHERE false';
    RAISE EXCEPTION 'gmed_parser_ci unexpectedly allowed to DELETE from documents';
  EXCEPTION WHEN insufficient_privilege THEN
    NULL;
  END;
END $$;
RESET ROLE;
SQL
      } | docker exec -i "$container" psql -h 127.0.0.1 -U postgres -d "$TEST_DATABASE_SHARED_TEMPLATE" \
          -X -v ON_ERROR_STOP=1 -v parser_user=gmed_parser_ci -P pager=off >"$parser_role_log" 2>&1
      parser_role_status="$?"
      set -e
      if [ "$parser_role_status" -ne 0 ]; then
        annotate_failure "$parser_role_log"
        status="$parser_role_status"
      fi
    fi
  fi
fi

exit "$status"
