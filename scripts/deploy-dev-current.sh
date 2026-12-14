#!/usr/bin/env bash
# Fast, ad-hoc DEV deployment from a workstation snapshot.
#
# `scripts/publish-dev-current.ps1` uploads both the source archive and this
# runner. The DEV host builds with its persistent Docker cache, swaps the
# release tree only after a successful build, and rolls back automatically if
# startup or the external health check fails. This path is intentionally DEV
# only; production continues to use signed, digest-pinned release images.
# An optional second argument supplies four signed DEV image pins instead of
# building on the host. Migrations normally rehearse on a backup clone first;
# GMED_DEV_MIGRATION_MODE=direct applies them on DEV startup without a clone.
# The publisher runs this entire script under /home/gmed/deploy/deploy.lock.
# Direct callers must acquire that same lock before building shared image tags.

set -euo pipefail

ARCHIVE="${1:-/home/gmed/deploy/gmed-crm-current.tgz}"
IMAGE_PINS_FILE="${2:-}"
REPO_DIR="${REPO_DIR:-/home/gmed/gmed-crm}"
DEPLOY_DIR="${DEPLOY_DIR:-/home/gmed/deploy}"
BACKUP_DIR="${BACKUP_DIR:-$DEPLOY_DIR/backups}"
FAILED_DIR="${FAILED_DIR:-$DEPLOY_DIR/failed}"
RELEASE_ENV="${RELEASE_ENV:-$REPO_DIR/release.env}"
CADDY_HOSTNAME_VALUE="${CADDY_HOSTNAME_VALUE:-console-dev.gmed-health.com}"
GMED_CORS_ORIGIN_VALUE="${GMED_CORS_ORIGIN_VALUE:-https://console-dev.gmed-health.com,https://localhost,capacitor://localhost}"
HEALTH_URL="${HEALTH_URL:-https://console-dev.gmed-health.com/health}"
API_PROBE_URL="${API_PROBE_URL:-https://console-dev.gmed-health.com/api/v1/auth/sessions}"
GMED_DEV_MIGRATION_MODE="${GMED_DEV_MIGRATION_MODE:-rehearse}"
case "$GMED_DEV_MIGRATION_MODE" in
  rehearse|direct) ;;
  *) echo "ERROR: invalid DEV migration mode." >&2; exit 1 ;;
esac
LOG_FILE="${LOG_FILE:-$DEPLOY_DIR/deploy-dev-current.log}"
# DEV uses dev-fast with one Cargo job instead of release/LTO. Retain the RAM
# guard and OCR recovery even with the lower-memory compiler profile.
# The single gmed-server crate peaks near 4.9 GiB of a 7.7 GiB host, so a 768 MiB
# floor cancelled builds that missed it by a few MiB; 512 MiB still leaves the
# live DEV stack (about 1.7 GiB resident) room to answer.
BUILD_MEMORY_HEADROOM_MB="${BUILD_MEMORY_HEADROOM_MB:-6144}"
BUILD_MEMORY_ABORT_MB="${BUILD_MEMORY_ABORT_MB:-512}"
BUILD_PID=""
STOPPED_OCR_CONTAINERS=()
STAGING_DIR=""
BACKUP_PATH=""
ROLLBACK_OVERRIDE=""
SWAPPED=0
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"

compose() {
  local image_options=()
  if [[ -f "$1/.release-images.pins" ]]; then
    image_options=(--env-file "$1/.release-images.pins" -f "$1/docker-compose.ghcr.yml")
  fi
  # Optional DEV-only fine-tuned OPUS-MT models (host folder mounted read-only).
  if [[ -f "$1/docker-compose.dev-mt-ft.yml" ]]; then
    image_options+=(-f "$1/docker-compose.dev-mt-ft.yml")
  fi
  # Optional DEV offline TranslateGemma 4B GGUF (enabled when host folder has a .gguf).
  local mt_llm_dir="${GMED_MT_LLM_MODEL_DIR:-/home/gmed/mt-models-llm}"
  if [[ -f "$1/docker-compose.dev-mt-llm.yml" && -d "$mt_llm_dir" ]] && compgen -G "${mt_llm_dir}/*.gguf" >/dev/null; then
    image_options+=(-f "$1/docker-compose.dev-mt-llm.yml")
  fi
  docker compose \
    --project-name gmed-crm \
    --env-file "$1/release.env" \
    -f "$1/docker-compose.yml" \
    -f "$1/docker-compose.release.yml" \
    -f "$1/docker-compose.hetzner.yml" \
    -f "$1/docker-compose.dev-hetzner.yml" \
    "${image_options[@]}" \
    "${@:2}"
}

verify_dev_image_pins() {
  local file="$1" line key ref expected count=0
  local -A seen=()
  command -v "${COSIGN_BIN:-cosign}" >/dev/null || {
    echo "ERROR: cosign is required to deploy registry images." >&2
    return 1
  }
  while IFS= read -r line || [[ -n "$line" ]]; do
    line="${line%$'\r'}"
    [[ -z "$line" || "$line" == \#* ]] && continue
    key="${line%%=*}"
    ref="${line#*=}"
    case "$key" in
      GMED_BACKEND_IMAGE) expected=gmed-crm-server ;;
      GMED_FRONTEND_IMAGE) expected=gmed-crm-frontend ;;
      GMED_PARSER_IMAGE) expected=gmed-crm-clinical-document-parser ;;
      GMED_INVOICE_PARSER_IMAGE) expected=gmed-crm-invoice-parser ;;
      *) echo "ERROR: unexpected image pin key." >&2; return 1 ;;
    esac
    if [[ -n "${seen[$key]:-}" ||
          ! "$ref" =~ ^ghcr\.io/oleksandrmelnychenko/${expected}@sha256:[a-f0-9]{64}$ ]]; then
      echo "ERROR: invalid or duplicate image pin for $key." >&2
      return 1
    fi
    seen[$key]="$ref"
    count=$((count + 1))
  done < "$file"
  if [[ "$count" -ne 4 ]]; then
    echo "ERROR: all four DEV image digests are required." >&2
    return 1
  fi
  # Dev Build signs with cosign 3 (Sigstore bundle as an OCI referrer); the
  # host's cosign must be 3.x or newer, which also still accepts older images
  # signed by cosign 2. cosign 2 reports "no signatures found" for new ones.
  for key in GMED_BACKEND_IMAGE GMED_FRONTEND_IMAGE GMED_PARSER_IMAGE GMED_INVOICE_PARSER_IMAGE; do
    "${COSIGN_BIN:-cosign}" verify \
      --certificate-identity https://github.com/oleksandrmelnychenko/gmed-crm/.github/workflows/dev.yml@refs/heads/main \
      --certificate-oidc-issuer https://token.actions.githubusercontent.com \
      "${seen[$key]}" >/dev/null || return 1
  done
}

# The backend service drops every capability (security hardening). This
# one-off step runs as root to create the upload folders and hand them to the
# runtime user, so it gets back exactly what that needs: enter and write a
# folder of another owner (DAC_OVERRIDE), change the owner (CHOWN) and the
# mode (FOWNER). Nothing else of the service changes.
prepare_upload_volume() {
  compose "$1" run --rm --no-deps \
    --user 0:0 \
    --cap-add CHOWN --cap-add DAC_OVERRIDE --cap-add FOWNER \
    --entrypoint /usr/local/bin/gmed-prepare-uploads \
    backend
}

available_memory_mb() {
  local available
  available="$(awk '$1 == "MemAvailable:" { print int($2 / 1024) }' /proc/meminfo)"
  if [[ ! "$available" =~ ^[0-9]+$ ]]; then
    echo "ERROR: cannot read available host RAM." >&2
    return 1
  fi
  printf '%s\n' "$available"
}

pause_ocr_for_build() {
  local container running
  for container in gmed-crm-clinical-document-parser-1 gmed-crm-invoice-parser-1 gmed-crm-machine-translation-1; do
    running="$(docker inspect --format '{{.State.Running}}' "$container")" || return 1
    if [[ "$running" == "true" ]]; then
      # Record before stopping so a partial stop failure is recovered by EXIT.
      STOPPED_OCR_CONTAINERS+=("$container")
      echo "Temporarily stopping $container to leave RAM for the DEV build."
      docker stop --timeout 20 "$container" || return 1
    fi
  done
}

restore_ocr_after_build() {
  local container running failed=0
  for container in "${STOPPED_OCR_CONTAINERS[@]}"; do
    running="$(docker inspect --format '{{.State.Running}}' "$container")" || running=false
    if [[ "$running" != "true" ]]; then
      echo "Restoring $container after the DEV build."
      docker start "$container" || failed=1
    fi
  done
  return "$failed"
}

stop_active_build() {
  if [[ -n "$BUILD_PID" ]]; then
    # Each build owns a process group: terminate the Compose client and its
    # children, so BuildKit cancels the compiler before OCR is restarted.
    kill -TERM -- "-$BUILD_PID" 2>/dev/null || kill -TERM "$BUILD_PID" 2>/dev/null || true
    wait "$BUILD_PID" 2>/dev/null || true
    BUILD_PID=""
  fi
}

build_with_memory_guard() {
  local directory="$1" available result
  shift
  available="$(available_memory_mb)" || return 1
  echo "Available RAM before building $*: ${available} MiB."
  if (( available < BUILD_MEMORY_HEADROOM_MB )); then
    pause_ocr_for_build || return 1
  fi
  available="$(available_memory_mb)" || return 1
  if (( available < BUILD_MEMORY_ABORT_MB )); then
    echo "ERROR: insufficient RAM even with OCR stopped (${available} MiB); DEV build cancelled." >&2
    return 1
  fi

  # A separate session lets EXIT/INT/TERM and low-memory cancellation stop the
  # entire build command without signalling this deployment or the live API.
  setsid docker compose --project-name gmed-crm --env-file "$directory/release.env" \
    -f "$directory/docker-compose.yml" -f "$directory/docker-compose.release.yml" \
    -f "$directory/docker-compose.hetzner.yml" -f "$directory/docker-compose.dev-hetzner.yml" \
    build "$@" &
  BUILD_PID=$!
  while kill -0 "$BUILD_PID" 2>/dev/null; do
    sleep 2
    kill -0 "$BUILD_PID" 2>/dev/null || break
    available="$(available_memory_mb)" || return 1
    if (( available < BUILD_MEMORY_ABORT_MB * 2 )); then
      pause_ocr_for_build || return 1
      available="$(available_memory_mb)" || return 1
      if (( available < BUILD_MEMORY_ABORT_MB )); then
        echo "ERROR: available RAM fell to ${available} MiB; cancelling the build to keep DEV responsive." >&2
        stop_active_build
        return 1
      fi
    fi
  done
  if wait "$BUILD_PID"; then result=0; else result=$?; fi
  BUILD_PID=""
  return "$result"
}

finish() {
  local rc=$?
  trap - EXIT INT TERM HUP
  set +e
  stop_active_build

  if [[ "$rc" -ne 0 && "$SWAPPED" -eq 1 ]]; then
    local failed_path="$FAILED_DIR/gmed-crm.failed-$STAMP"
    echo "DEV deploy failed; restoring $BACKUP_PATH"
    mv "$REPO_DIR" "$failed_path"
    mv "$BACKUP_PATH" "$REPO_DIR"
    compose "$REPO_DIR" -f "$ROLLBACK_OVERRIDE" up -d --no-build --remove-orphans || true
    echo "Failed release preserved at $failed_path"
  fi

  if ! restore_ocr_after_build; then
    echo "ERROR: an OCR service could not be restored; check docker ps -a." >&2
    rc=1
  fi

  if [[ -n "${STAGING_DIR:-}" && -d "$STAGING_DIR" ]]; then
    rm -rf -- "$STAGING_DIR"
  fi

  echo "deploy-dev-current finished rc=$rc"
  exit "$rc"
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

dev_http_healthy() {
  local api_status
  # The frontend /health alone cannot detect a broken connection to the API.
  # This protected read must reach the server and reject an anonymous request.
  api_status=$(curl --connect-timeout 5 --max-time 10 -sS -o /dev/null -w '%{http_code}' "$API_PROBE_URL" || true)
  curl --connect-timeout 5 --max-time 10 -fsS "$HEALTH_URL" >/dev/null && [[ "$api_status" == 401 ]]
}

mkdir -p "$BACKUP_DIR" "$FAILED_DIR" "$(dirname "$LOG_FILE")"
touch "$LOG_FILE"
exec > >(TZ=UTC awk '{ print strftime("[%Y-%m-%dT%H:%M:%SZ]"), $0; fflush(); }' | tee -a "$LOG_FILE") 2>&1

echo "deploy-dev-current started archive=$ARCHIVE repo=$REPO_DIR"

if [[ ! "$BUILD_MEMORY_HEADROOM_MB" =~ ^[1-9][0-9]*$ ||
      ! "$BUILD_MEMORY_ABORT_MB" =~ ^[1-9][0-9]*$ ]] ||
   (( BUILD_MEMORY_HEADROOM_MB < BUILD_MEMORY_ABORT_MB * 2 )); then
  echo "ERROR: build RAM thresholds must be positive MiB values; headroom must be at least twice the abort threshold." >&2
  exit 1
fi
command -v setsid >/dev/null

archive_real="$(realpath -m "$ARCHIVE")"
repo_real="$(realpath -m "$REPO_DIR")"
case "$archive_real" in
  /home/gmed/deploy/*.tgz) ;;
  *)
    echo "ERROR: refusing unexpected archive path: $archive_real" >&2
    exit 1
    ;;
esac
case "$repo_real" in
  /home/gmed/*) ;;
  *)
    echo "ERROR: refusing unexpected release path: $repo_real" >&2
    exit 1
    ;;
esac

if [[ ! -f "$archive_real" ]]; then
  echo "ERROR: archive not found: $archive_real" >&2
  exit 1
fi
if [[ ! -f "$RELEASE_ENV" ]]; then
  echo "ERROR: $RELEASE_ENV must exist before publishing DEV." >&2
  exit 1
fi

STAGING_DIR="$(mktemp -d "$DEPLOY_DIR/gmed-crm-release.XXXXXX")"
tar --same-permissions -xzf "$archive_real" -C "$STAGING_DIR"

for required_path in Cargo.toml frontend docker-compose.dev-hetzner.yml; do
  if [[ ! -e "$STAGING_DIR/$required_path" ]]; then
    echo "ERROR: archive is missing $required_path" >&2
    exit 1
  fi
done

cp "$RELEASE_ENV" "$STAGING_DIR/release.env"
chmod 600 "$STAGING_DIR/release.env"

if [[ -n "$IMAGE_PINS_FILE" ]]; then
  pins_real="$(realpath -m "$IMAGE_PINS_FILE")"
  case "$pins_real" in
    /home/gmed/deploy/*.pins) ;;
    *) echo "ERROR: refusing unexpected image pins path." >&2; exit 1 ;;
  esac
  verify_dev_image_pins "$pins_real"
  cp "$pins_real" "$STAGING_DIR/.release-images.pins"
fi

# Keep the optional public model archive across source-only releases. The image
# build verifies its pinned checksum before using it, so an unavailable model
# download host does not block subsequent DEV deployments.
model_archive="services/clinical-document-parser/translation-model.argosmodel"
if [[ -f "$REPO_DIR/$model_archive" ]]; then
  cp "$REPO_DIR/$model_archive" "$STAGING_DIR/$model_archive"
fi

upsert_env() {
  local key="$1"
  local value="$2"
  if grep -q "^${key}=" "$STAGING_DIR/release.env"; then
    sed -i "s#^${key}=.*#${key}=${value}#" "$STAGING_DIR/release.env"
  else
    printf '%s=%s\n' "$key" "$value" >> "$STAGING_DIR/release.env"
  fi
}

upsert_env CADDY_HOSTNAME "$CADDY_HOSTNAME_VALUE"
upsert_env GMED_CORS_ORIGIN "$GMED_CORS_ORIGIN_VALUE"

# Generate internal OCR and machine-translation credentials on DEV, never in the browser bundle.
if ! grep -q '^GMED_INVOICE_PARSER_API_KEY=.' "$STAGING_DIR/release.env"; then
  upsert_env GMED_INVOICE_PARSER_API_KEY "$(openssl rand -hex 32)"
fi
if ! grep -q '^GMED_MT_API_KEY=.' "$STAGING_DIR/release.env"; then
  upsert_env GMED_MT_API_KEY "$(openssl rand -hex 32)"
fi
# Video calls (LiveKit): key pair shared by the livekit service and the backend.
if ! grep -q '^GMED_LIVEKIT_API_KEY=.' "$STAGING_DIR/release.env"; then
  upsert_env GMED_LIVEKIT_API_KEY gmed-dev
fi
if ! grep -q '^GMED_LIVEKIT_API_SECRET=.' "$STAGING_DIR/release.env"; then
  upsert_env GMED_LIVEKIT_API_SECRET "$(openssl rand -hex 32)"
fi
# The address LiveKit advertises for media: the source address of the default
# route, read locally (no packet is sent). A failure here must not stop the
# deploy: without a public address calls cannot connect, everything else runs.
# The 127.0.0.1 fallback is looked up again on the next deploy.
if ! grep -q '^GMED_LIVEKIT_NODE_IP=.' "$STAGING_DIR/release.env" ||
   grep -qx 'GMED_LIVEKIT_NODE_IP=127\.0\.0\.1' "$STAGING_DIR/release.env"; then
  livekit_node_ip="$(ip -4 -o route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' || true)"
  if [[ ! "$livekit_node_ip" =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ||
        "$livekit_node_ip" =~ ^(10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.|127\.) ]]; then
    echo "WARNING: no public IPv4 for LiveKit (got '${livekit_node_ip}'); video calls will not connect until GMED_LIVEKIT_NODE_IP is set in $RELEASE_ENV."
    livekit_node_ip=127.0.0.1
  fi
  upsert_env GMED_LIVEKIT_NODE_IP "$livekit_node_ip"
fi

required_keys=(
  GMED_DATABASE_URL
  GMED_JWT_SECRET
  GMED_MESSAGE_ENCRYPTION_KEYS
  GMED_MESSAGE_ENCRYPTION_KEY_ACTIVE
  GMED_AUDIT_IP_SALT
  GMED_CORS_ORIGIN
  GMED_LEAD_INTAKE_TOKEN
  CADDY_HOSTNAME
  ACME_EMAIL
)
for key in "${required_keys[@]}"; do
  if ! grep -q "^${key}=" "$STAGING_DIR/release.env"; then
    echo "ERROR: release.env is missing required key: $key" >&2
    exit 1
  fi
done

compose "$STAGING_DIR" config >/dev/null

ROLLBACK_OVERRIDE="$DEPLOY_DIR/docker-compose.rollback-$STAMP.yml"
tag_running_image() {
  local container="$1"
  local tag="$2"
  local fallback_image="$3"
  local image_id
  image_id="$(docker inspect --format '{{.Image}}' "$container")"
  if docker image inspect "$image_id" >/dev/null 2>&1; then
    docker image tag "$image_id" "$tag"
  else
    # A local rebuild can replace the Compose tag and prune the immutable
    # image object while its old container is still running. Preserve that
    # exact running filesystem as the rollback image instead of aborting the
    # deployment before staging starts.
    if ! docker commit "$container" "$tag" >/dev/null 2>&1; then
      # Some BuildKit/Garbage Collection combinations can also remove a
      # content layer referenced by the live container. Fall back to the
      # latest successfully built Compose image, which is still a bootable
      # rollback target and leaves the running service untouched.
      docker image inspect "$fallback_image" >/dev/null
      docker image tag "$fallback_image" "$tag"
    fi
  fi
}

tag_running_image gmed-crm-backend-1 "gmed-dev-rollback-backend:$STAMP" gmed-crm-backend
tag_running_image gmed-crm-frontend-1 "gmed-dev-rollback-frontend:$STAMP" gmed-crm-frontend
tag_running_image gmed-crm-clinical-document-parser-1 "gmed-dev-rollback-parser:$STAMP" gmed-crm-clinical-document-parser
tag_running_image gmed-crm-invoice-parser-1 "gmed-dev-rollback-invoice-parser:$STAMP" gmed-crm-invoice-parser
{
  printf 'services:\n'
  printf '  backend:\n    image: gmed-dev-rollback-backend:%s\n    pull_policy: never\n' "$STAMP"
  printf '  frontend:\n    image: gmed-dev-rollback-frontend:%s\n    pull_policy: never\n' "$STAMP"
  printf '  clinical-document-parser:\n    image: gmed-dev-rollback-parser:%s\n    pull_policy: never\n' "$STAMP"
  printf '  invoice-parser:\n    image: gmed-dev-rollback-invoice-parser:%s\n    pull_policy: never\n' "$STAMP"
  printf '  machine-translation:\n    image: gmed-dev-rollback-parser:%s\n    pull_policy: never\n' "$STAMP"
} > "$ROLLBACK_OVERRIDE"

if [[ -n "$IMAGE_PINS_FILE" ]]; then
  echo "Pulling four verified DEV images; no server-side build..."
  compose "$STAGING_DIR" pull backend frontend clinical-document-parser invoice-parser
elif [[ -n "${GMED_DEV_PREBUILT_TAG:-}" ]]; then
  # Images built on the publishing workstation and pushed to the DEV-local
  # registry (127.0.0.1:5000, reachable only through SSH). Only changed layers
  # travel, and the DEV host skips the memory-heavy build entirely.
  if [[ ! "$GMED_DEV_PREBUILT_TAG" =~ ^[A-Za-z0-9_.-]{1,128}$ ]]; then
    echo "ERROR: invalid prebuilt image tag." >&2
    exit 1
  fi
  echo "Pulling workstation-built DEV images ($GMED_DEV_PREBUILT_TAG); no server-side build..."
  for service in backend frontend clinical-document-parser invoice-parser; do
    docker pull -q "127.0.0.1:5000/gmed-crm-$service:$GMED_DEV_PREBUILT_TAG" >/dev/null
    docker image tag "127.0.0.1:5000/gmed-crm-$service:$GMED_DEV_PREBUILT_TAG" "gmed-crm-$service:latest"
  done
else
  echo "Building DEV images with the host Docker cache..."
  export COMPOSE_BAKE=true
  # Do not overlap Vite/OCR image builds with Rust's peak release/LTO memory use.
  build_with_memory_guard "$STAGING_DIR" backend
  build_with_memory_guard "$STAGING_DIR" frontend clinical-document-parser invoice-parser
  unset COMPOSE_BAKE
fi

# Direct mode retains a backup file but creates no temporary databases.
# The new backend applies pending migrations to DEV during startup.
(
  export POSTGRES_USER POSTGRES_PASSWORD POSTGRES_DB
  POSTGRES_USER="$(docker exec gmed-postgres printenv POSTGRES_USER)"
  POSTGRES_PASSWORD="$(docker exec gmed-postgres printenv POSTGRES_PASSWORD)"
  POSTGRES_DB="$(docker exec gmed-postgres printenv POSTGRES_DB)"
  if [[ "$GMED_DEV_MIGRATION_MODE" == "direct" ]]; then
    echo "DEV migrations: direct application on backend startup; no database clone."
    umask 077
    mkdir -p "$BACKUP_DIR/database-$STAMP"
    docker exec gmed-postgres pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Fc \
      > "$BACKUP_DIR/database-$STAMP/database-before-upgrade.dump"
  else
    python3 "$STAGING_DIR/scripts/preflight-prod-migrations.py" \
      --migrations "$STAGING_DIR/migrations" \
      --backup-dir "$BACKUP_DIR/database-$STAMP"
  fi
)
prepare_upload_volume "$STAGING_DIR"

BACKUP_PATH="$BACKUP_DIR/gmed-crm.before-$STAMP"
mv "$REPO_DIR" "$BACKUP_PATH"
mv "$STAGING_DIR" "$REPO_DIR"
STAGING_DIR=""
SWAPPED=1

# Start the data and API tier first. The frontend declares a healthy-backend
# dependency, and asking Compose to start everything at once can fail before
# the backend's migrations and first health probe have had time to complete.
compose "$REPO_DIR" up -d --no-build postgres clinical-document-parser invoice-parser backend

backend_healthy=0
# Migrations and the first ClamAV-backed startup can occasionally take longer
# than one minute on the DEV host. Keep the old release serving while allowing
# the staged backend up to three minutes to pass its first health probe.
for _attempt in $(seq 1 90); do
  backend_status="$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' gmed-crm-backend-1)"
  if [[ "$backend_status" == "healthy" ]]; then
    backend_healthy=1
    break
  fi
  if [[ "$backend_status" == "exited" || "$backend_status" == "dead" ]]; then
    docker logs --tail 120 gmed-crm-backend-1 >&2 || true
    break
  fi
  sleep 2
done
if [[ "$backend_healthy" -ne 1 ]]; then
  echo "ERROR: DEV backend did not become healthy." >&2
  exit 1
fi

compose "$REPO_DIR" up -d --no-build --remove-orphans
# The Caddyfile is a single-file bind mount: a rewritten file stays invisible
# to the running container. Recreate Caddy when the served file differs.
repo_caddyfile_sum="$(sha256sum "$REPO_DIR/Caddyfile" | cut -d" " -f1)"
served_caddyfile_sum="$(compose "$REPO_DIR" exec -T caddy sha256sum /etc/caddy/Caddyfile 2>/dev/null | cut -d" " -f1 || true)"
if [[ -n "$repo_caddyfile_sum" && "$repo_caddyfile_sum" != "$served_caddyfile_sum" ]]; then
  echo "Caddyfile changed: recreating caddy."
  compose "$REPO_DIR" up -d --no-build --no-deps --force-recreate caddy
fi

healthy=0
for _attempt in $(seq 1 30); do
  if dev_http_healthy; then
    healthy=1
    break
  fi
  sleep 2
done
if [[ "$healthy" -ne 1 ]]; then
  echo "ERROR: DEV health check failed: $HEALTH_URL or $API_PROBE_URL" >&2
  exit 1
fi

date -u +%Y-%m-%dT%H:%M:%SZ > "$DEPLOY_DIR/deploy-dev-current.last"
compose "$REPO_DIR" ps

echo "DEV deploy complete; rollback backup: $BACKUP_PATH"
SWAPPED=0

# Video calls are optional: LiveKit (compose profile `video`) starts only now,
# after the release is final, and any failure (pull, port, start, answer) is
# reported, never fatal; even a hangup here rolls nothing back.
livekit_ready=0
if compose "$REPO_DIR" --profile video up -d --no-build livekit; then
  for _attempt in $(seq 1 30); do
    if compose "$REPO_DIR" exec -T caddy wget -q -T 3 --spider http://livekit:7880/ >/dev/null 2>&1; then
      livekit_ready=1
      break
    fi
    sleep 2
  done
fi
if [[ "$livekit_ready" -eq 1 ]]; then
  echo "livekit: reachable from caddy."
else
  echo "WARNING: livekit did not start or answer within 60 s; video calls are unavailable (docker logs gmed-crm-livekit-1)."
fi
compose "$REPO_DIR" --profile video ps livekit || true
