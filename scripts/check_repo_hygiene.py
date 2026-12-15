from __future__ import annotations

import subprocess
import sys
import unicodedata
from pathlib import Path, PurePosixPath


FORBIDDEN_TRACKED_PATHS = (
    ".claude/settings.local.json",
    "target",
    "target-test-run",
    "target-patient-slice",
    "dist",
    "frontend/dist",
    "node_modules",
    "frontend/node_modules",
    "artifacts",
    "output",
    "audit-orders-gates",
    "design-qa-artifacts",
    "qa",
    "design-qa.md",
    "docker-compose.override.yml",
)


# =============================================================================
# Audit migration ratchet
# =============================================================================
#
# The repository is migrating every direct `INSERT INTO audit_log` out of
# handler bodies and onto the `AuditContext` API in `crates/server/src/audit.rs`.
# Every migration commit must LOWER this number. Every commit that leaves it
# unchanged is fine. A commit that RAISES it fails CI with a pointer to the
# migration policy at the top of `crates/server/src/audit.rs`.
#
# When you migrate N handler-side inserts, count the remaining occurrences
# with `git grep -c "INSERT INTO audit_log" -- crates/server/src/routes/` and
# update this constant in the same commit.
# Data-only migrations leave this ratchet unchanged; touching this policy block
# keeps the migration visible during review without weakening the audit budget.
# 20260927131600 closes checklist items of completed tasks and writes their
# audit rows inside the migration transaction (no handler insert).
# 20260928100000 marks interpreter booking links and audits them inside the
# migration transaction; runtime link changes write their audit rows through
# `audit::write_in_transaction` (no handler insert).
# 20260928172437 withdraws the orders of failed leads and audits them inside
# the migration transaction; the failed-lead workflow withdraws and reopens
# lead orders through `audit::write_in_transaction` (no handler insert).
# 20261114120001 repairs legacy cancelled orders (cancelled_at, planned lines,
# open checklist items and tasks) and audits them inside the migration
# transaction (no handler insert).
# 20261116150005 drops the stored key of the earlier mail provider and audits
# the switch to eusend inside the migration transaction (no handler insert).
AUDIT_INSERT_BUDGET = 6
AUDIT_SEARCH_PATHS = (
    "crates/server/src/routes/",
    "crates/mod-ops/src/",
    "crates/mod-finance-ops/src/",
    "crates/mod-analytics/src/",
    "crates/mod-clinical/src/",
    "crates/mod-platform/src/",
    "crates/mod-concierge/src/",
    "crates/mod-appointments/src/",
    "crates/mod-invoices/src/",
    "crates/mod-contracts/src/",
    "crates/mod-orders/src/",
)
AUDIT_SEARCH_PATH = ", ".join(AUDIT_SEARCH_PATHS)
AUDIT_PATTERN = "INSERT INTO audit_log"

# Non-increasing RBAC capability ratchet: new route handlers must authorize via
# `auth.require_capability(Capability::...)` instead of adding new legacy
# `require_any_role(&[...])` lists (remaining entries are Patient-portal checks
# and narrow domain-specific exceptions).
REQUIRE_ANY_ROLE_BUDGET = 109
REQUIRE_ANY_ROLE_PATTERN = ".require_any_role("


def git_ls_files() -> list[str]:
    result = subprocess.run(
        ["git", "-c", "core.quotePath=false", "ls-files"],
        check=True,
        capture_output=True,
        text=True,
    )
    return [line.strip() for line in result.stdout.splitlines() if line.strip()]


def is_forbidden(path: str) -> bool:
    posix_path = PurePosixPath(path)
    path_str = posix_path.as_posix()
    for forbidden in FORBIDDEN_TRACKED_PATHS:
        if path_str == forbidden or path_str.startswith(f"{forbidden}/"):
            return True
    if len(posix_path.parts) == 1 and posix_path.suffix.lower() == ".png":
        return True
    if posix_path.suffix.lower() in {".pyc", ".pyo"} or "__pycache__" in posix_path.parts:
        return True
    return False


def count_route_pattern(pattern: str) -> int:
    """Count lines that contain `pattern` under the handler routes directory.
    `git grep -c` reports per-file match counts as `path:N`; we sum the
    right-hand side."""
    result = subprocess.run(
        ["git", "grep", "-c", "-F", pattern, "--", *AUDIT_SEARCH_PATHS],
        capture_output=True,
        text=True,
    )
    # Exit code 1 means "no matches found". Anything else is a real error.
    if result.returncode not in (0, 1):
        print(
            f"git grep for `{pattern}` failed with code {result.returncode}: "
            f"{result.stderr.strip()}",
            file=sys.stderr,
        )
        return -1
    total = 0
    for line in result.stdout.splitlines():
        _, _, count_str = line.rpartition(":")
        try:
            total += int(count_str)
        except ValueError:
            continue
    return total


def check_audit_ratchet() -> int:
    actual = count_route_pattern(AUDIT_PATTERN)
    if actual < 0:
        return 1
    if actual > AUDIT_INSERT_BUDGET:
        print(
            f"Audit migration ratchet FAILED: {actual} `{AUDIT_PATTERN}` "
            f"occurrences found under {AUDIT_SEARCH_PATH}, budget is "
            f"{AUDIT_INSERT_BUDGET}. New handler-side audit inserts are "
            f"forbidden — use `AuditContext` via `Extension<AuditContext>` "
            f"instead. See the migration policy at the top of "
            f"crates/server/src/audit.rs.",
            file=sys.stderr,
        )
        return 1
    if actual < AUDIT_INSERT_BUDGET:
        print(
            f"Audit migration ratchet: budget is {AUDIT_INSERT_BUDGET} but "
            f"only {actual} `{AUDIT_PATTERN}` occurrences remain. Tighten "
            f"the ratchet by setting AUDIT_INSERT_BUDGET = {actual} in "
            f"scripts/check_repo_hygiene.py in this commit.",
            file=sys.stderr,
        )
        return 1
    return 0


def check_rbac_capability_ratchet() -> int:
    actual = count_route_pattern(REQUIRE_ANY_ROLE_PATTERN)
    if actual < 0:
        return 1
    if actual > REQUIRE_ANY_ROLE_BUDGET:
        print(
            f"RBAC capability ratchet FAILED: {actual} `{REQUIRE_ANY_ROLE_PATTERN}` "
            f"occurrences found under {AUDIT_SEARCH_PATH}, budget is "
            f"{REQUIRE_ANY_ROLE_BUDGET}. Use `auth.require_capability(Capability::...)` "
            f"for new route authorization.",
            file=sys.stderr,
        )
        return 1
    return 0


def main() -> int:
    tracked = git_ls_files()
    forbidden = sorted(path for path in tracked if is_forbidden(path))
    if forbidden:
        print("Tracked runtime/build artifacts are not allowed:", file=sys.stderr)
        for path in forbidden:
            print(f" - {path}", file=sys.stderr)
        return 1

    non_nfc = sorted(path for path in tracked if unicodedata.normalize("NFC", path) != path)
    if non_nfc:
        print(
            "Tracked non-NFC Unicode filenames are not allowed (causes phantom untracked files on macOS):",
            file=sys.stderr,
        )
        for path in non_nfc:
            print(f" - {path}", file=sys.stderr)
        return 1

    versions: dict[str, str] = {}
    for migration in sorted(Path("migrations").glob("*.sql")):
        version = migration.name.split("_", 1)[0]
        if not version.isdigit():
            print(f"Invalid migration version: {migration.name}", file=sys.stderr)
            return 1
        if version in versions:
            print(f"Duplicate migration version {version}: {versions[version]} and {migration.name}",
                  file=sys.stderr)
            return 1
        versions[version] = migration.name

    ratchet_status = check_audit_ratchet()
    if ratchet_status != 0:
        return ratchet_status

    rbac_status = check_rbac_capability_ratchet()
    if rbac_status != 0:
        return rbac_status

    print("Repo hygiene check passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
