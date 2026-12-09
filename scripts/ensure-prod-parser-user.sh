#!/usr/bin/env bash
# Idempotently creates / rotates the least-privilege clinical-document-parser
# PostgreSQL role and reconciles its column-level grants.
#
# Run on the PROD host after /opt/gmed/release.env exists. deploy-prod.sh
# invokes this automatically when POSTGRES_PARSER_USER and
# POSTGRES_PARSER_PASSWORD are configured in release.env.

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
GRANTS_SQL="${SCRIPT_DIR}/sql/ensure-parser-role-grants.sql"
RELEASE_ENV="${RELEASE_ENV:-/opt/gmed/release.env}"
POSTGRES_CONTAINER="${POSTGRES_CONTAINER:-gmed-postgres}"
REQUIRED_MODE=false

if [[ "${1:-}" == "--required" ]]; then
  REQUIRED_MODE=true
fi

if [[ "$(id -u)" -ne 0 ]]; then
  echo "ERROR: ensure-prod-parser-user.sh must be run as root (sudo)." >&2
  exit 1
fi

if [[ ! -r "$RELEASE_ENV" ]]; then
  echo "ERROR: $RELEASE_ENV missing or unreadable. Run deploy-prod.sh first." >&2
  exit 1
fi

if [[ ! -r "$GRANTS_SQL" ]]; then
  echo "ERROR: missing grants SQL file: $GRANTS_SQL" >&2
  exit 1
fi

set -a
# shellcheck disable=SC1090
. "$RELEASE_ENV"
set +a

if [[ -z "${POSTGRES_PARSER_USER:-}" && -z "${POSTGRES_PARSER_PASSWORD:-}" && "$REQUIRED_MODE" != "true" ]]; then
  echo "POSTGRES_PARSER_USER / POSTGRES_PARSER_PASSWORD not set in $RELEASE_ENV; skipping dedicated parser role setup."
  exit 0
fi

required=(
  POSTGRES_USER
  POSTGRES_PASSWORD
  POSTGRES_PARSER_USER
  POSTGRES_PARSER_PASSWORD
)
for key in "${required[@]}"; do
  if [[ -z "${!key:-}" ]]; then
    echo "ERROR: required env var $key not set in $RELEASE_ENV" >&2
    exit 1
  fi
done

if [[ "$POSTGRES_PARSER_USER" == "$POSTGRES_USER" ]]; then
  echo "ERROR: POSTGRES_PARSER_USER must be distinct from POSTGRES_USER ($POSTGRES_USER)." >&2
  exit 1
fi

POSTGRES_DB="${POSTGRES_DB:-gmed}"

# Pass passwords by env-var name (`docker exec -e NAME`) so they never appear
# in /proc argv. psql 15+ reads them via \getenv.
export PGPASSWORD="$POSTGRES_PASSWORD"
export GMED_PARSER_ROLE_PASSWORD="$POSTGRES_PARSER_PASSWORD"

echo "Ensuring least-privilege postgres parser role '$POSTGRES_PARSER_USER' exists"

for attempt in {1..60}; do
  if docker exec -e PGPASSWORD "$POSTGRES_CONTAINER" \
    pg_isready -U "$POSTGRES_USER" -d "$POSTGRES_DB" >/dev/null 2>&1; then
    break
  fi
  if [[ "$attempt" -eq 60 ]]; then
    echo "ERROR: Postgres did not become ready after 60 seconds." >&2
    exit 1
  fi
  sleep 1
done

{
  cat <<'SQL'
\getenv parser_password GMED_PARSER_ROLE_PASSWORD
SELECT format(
  'CREATE ROLE %I LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION PASSWORD %L',
  :'parser_user',
  :'parser_password'
)
WHERE NOT EXISTS (
  SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = :'parser_user'
);
\gexec

ALTER ROLE :"parser_user" WITH LOGIN PASSWORD :'parser_password';
SQL
  cat "$GRANTS_SQL"
} | docker exec -i -e PGPASSWORD -e GMED_PARSER_ROLE_PASSWORD "$POSTGRES_CONTAINER" \
  psql \
    --quiet \
    -v ON_ERROR_STOP=1 \
    -v parser_user="$POSTGRES_PARSER_USER" \
    -U "$POSTGRES_USER" \
    -d "$POSTGRES_DB" >/dev/null

echo "Postgres parser role '$POSTGRES_PARSER_USER' is ready."
