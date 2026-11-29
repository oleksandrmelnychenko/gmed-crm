#!/usr/bin/env bash
# Restore a Postgres backup from Hetzner Object Storage.
#
# This is a runbook helper, not a routine operation. Restoring is
# DESTRUCTIVE: it drops and recreates the live database. Read the
# whole script before running.
#
# Preconditions (do these manually before invoking):
#
#   1. SCP the backup age PRIVATE key to the host as root, mode 600:
#        # from your laptop
#        scp /path/to/backup-age.key gmed@console.gmed-health.com:/tmp/k
#        # on the server
#        sudo install -o root -g root -m 600 /tmp/k /etc/gmed/backup-age.key
#        shred -u /tmp/k
#
#   2. Identify the backup to restore. List available backups:
#        sudo /opt/gmed/repo/scripts/restore-postgres.sh --list
#
# Restore syntax:
#   sudo /opt/gmed/repo/scripts/restore-postgres.sh <key>
#
# Cleanup AFTER restore: shred the key so a host compromise can't read
# the whole backup archive.
#   sudo shred -u /etc/gmed/backup-age.key

set -euo pipefail
umask 077

RELEASE_ENV="${RELEASE_ENV:-/opt/gmed/release.env}"
BACKUP_AGE_KEY="${BACKUP_AGE_KEY:-/etc/gmed/backup-age.key}"
POSTGRES_CONTAINER="${POSTGRES_CONTAINER:-gmed-postgres}"
REMOTE_NAME="${REMOTE_NAME:-gmedbackup}"
LOG_FILE="${LOG_FILE:-/var/log/gmed-restore.log}"

if [[ "$(id -u)" -ne 0 ]]; then
  echo "ERROR: must run as root (uses Docker and /etc/gmed/)." >&2
  exit 1
fi

install -d -m 755 "$(dirname "$LOG_FILE")"
touch "$LOG_FILE"
chmod 640 "$LOG_FILE"
exec > >(TZ=UTC awk '{ print strftime("[%Y-%m-%dT%H:%M:%SZ]"), $0; fflush(); }' | tee -a "$LOG_FILE") 2>&1

finish() {
  local rc=$?
  trap - EXIT
  echo "restore-postgres finished rc=$rc"
  exit "$rc"
}
trap finish EXIT

echo "restore-postgres started"

set -a
# shellcheck disable=SC1090
. "$RELEASE_ENV"
set +a

export RCLONE_CONFIG_GMEDBACKUP_TYPE=s3
export RCLONE_CONFIG_GMEDBACKUP_PROVIDER=Other
export RCLONE_CONFIG_GMEDBACKUP_ENDPOINT="$BACKUP_S3_ENDPOINT"
export RCLONE_CONFIG_GMEDBACKUP_ACCESS_KEY_ID="$BACKUP_S3_ACCESS_KEY"
export RCLONE_CONFIG_GMEDBACKUP_SECRET_ACCESS_KEY="$BACKUP_S3_SECRET_KEY"
export RCLONE_CONFIG_GMEDBACKUP_REGION="${BACKUP_S3_REGION:-auto}"

if [[ "${1:-}" == "--list" ]]; then
  rclone lsf --format "tsp" "$REMOTE_NAME:$BACKUP_S3_BUCKET/postgres/" \
    | sort -k2 -t$'\t'
  exit 0
fi

BACKUP_KEY="${1:-}"
if [[ -z "$BACKUP_KEY" ]]; then
  echo "Usage: $0 <backup-key>      (e.g. postgres/gmed-prod-2026-05-13T023000Z.pgdump.age)" >&2
  echo "       $0 --list" >&2
  exit 1
fi

if [[ ! -r "$BACKUP_AGE_KEY" ]]; then
  echo "ERROR: $BACKUP_AGE_KEY missing. See the script header for setup." >&2
  exit 1
fi

# Confirm the object exists and can be decrypted (streaming header/TOC check
# only, never staging a plaintext dump on disk) before any destructive action.
# Note: pg_restore -l exits as soon as it finishes reading the custom-format
# TOC header, which sends SIGPIPE (141) to upstream age/rclone on large dumps;
# capture the TOC first and verify pg_restore succeeded with non-empty output.
echo "[$(date -u +%FT%TZ)] verifying backup readability via streaming TOC inspection"
set +e
toc_output="$(
  rclone cat "$REMOTE_NAME:$BACKUP_S3_BUCKET/$BACKUP_KEY" \
    | age -d -i "$BACKUP_AGE_KEY" \
    | docker exec -i "$POSTGRES_CONTAINER" pg_restore -l
)"
pipe_rcs=("${PIPESTATUS[@]}")
set -e
rclone_rc="${pipe_rcs[0]:-1}"
age_rc="${pipe_rcs[1]:-1}"
restore_list_rc="${pipe_rcs[2]:-1}"
if [[ "$restore_list_rc" -ne 0 ]] || [[ -z "$toc_output" ]] \
   || { [[ "$rclone_rc" -ne 0 ]] && [[ "$rclone_rc" -ne 141 ]]; } \
   || { [[ "$age_rc" -ne 0 ]] && [[ "$age_rc" -ne 141 ]]; }; then
  echo "ERROR: backup TOC verification failed (rclone=$rclone_rc age=$age_rc pg_restore=$restore_list_rc)" >&2
  exit 1
fi
printf '%s\n' "$toc_output" | head -n 20

# Confirm: this is destructive. The script halts here unless the
# operator passes `--yes-destroy-current-db` as the second arg.
if [[ "${2:-}" != "--yes-destroy-current-db" ]]; then
  cat <<EOF

The next step DROPS the current "$POSTGRES_DB" database and replaces
it with the backup via an encrypted streaming pipeline (no plaintext
dump written to disk). To proceed, re-run with the explicit confirmation:

  sudo $0 $BACKUP_KEY --yes-destroy-current-db

EOF
  exit 0
fi

# Stop active DB clients so dropdb/pg_restore run cleanly without competing
# connections or half-open transactions during recovery.
echo "[$(date -u +%FT%TZ)] stopping DB client containers before drop/restore"
for client_container in gmed-backend gmed-clinical-document-parser gmed-postgres-exporter; do
  if docker ps -q --filter "name=^/${client_container}$" | grep -q .; then
    docker stop "$client_container" >/dev/null
  fi
done

echo "[$(date -u +%FT%TZ)] dropping and recreating database '$POSTGRES_DB'"
PGPASSWORD="$POSTGRES_PASSWORD" docker exec -e PGPASSWORD "$POSTGRES_CONTAINER" \
  dropdb -U "$POSTGRES_USER" --if-exists --force "$POSTGRES_DB"
PGPASSWORD="$POSTGRES_PASSWORD" docker exec -e PGPASSWORD "$POSTGRES_CONTAINER" \
  createdb -U "$POSTGRES_USER" "$POSTGRES_DB"

echo "[$(date -u +%FT%TZ)] streaming age-decrypted pg_restore in progress (no plaintext dump on disk)"
rclone cat "$REMOTE_NAME:$BACKUP_S3_BUCKET/$BACKUP_KEY" \
  | age -d -i "$BACKUP_AGE_KEY" \
  | PGPASSWORD="$POSTGRES_PASSWORD" docker exec -i -e PGPASSWORD "$POSTGRES_CONTAINER" \
      pg_restore -U "$POSTGRES_USER" -d "$POSTGRES_DB" \
        --no-owner --no-privileges --exit-on-error

echo "[$(date -u +%FT%TZ)] restore complete. Don't forget to:"
echo "  - restart stopped services (e.g. via deploy-prod.sh or docker compose up -d)"
echo "  - shred -u /etc/gmed/backup-age.key (it should not live on a running server)"
echo "  - verify app health: curl https://\$CADDY_HOSTNAME/health"
