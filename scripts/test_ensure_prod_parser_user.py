"""Verify the least-privilege clinical-document-parser DB role configuration."""

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
GRANTS_SQL = ROOT / "scripts/sql/ensure-parser-role-grants.sql"
ENSURE_SCRIPT = ROOT / "scripts/ensure-prod-parser-user.sh"
PROD_COMPOSE = ROOT / "docker-compose.prod-hetzner.yml"
DEPLOY_PROD = ROOT / "scripts/deploy-prod.sh"


class ParserDbRoleTests(unittest.TestCase):
    def test_grants_sql_enforces_least_privilege_without_broad_writes(self) -> None:
        sql = GRANTS_SQL.read_text(encoding="utf-8")
        # Role starts from clean revoked baseline and non-privileged attributes.
        self.assertIn("NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION", sql)
        self.assertIn('REVOKE ALL ON ALL TABLES IN SCHEMA public FROM :"parser_user";', sql)
        self.assertIn('REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM :"parser_user";', sql)

        # Must never grant INSERT, DELETE, TRUNCATE, or access to auth/audit/finance tables.
        self.assertNotRegex(sql, r"\bGRANT\b[^;]*\b(INSERT|DELETE|TRUNCATE|ALL)\b")
        for forbidden in ("users", "refresh_tokens", "token_families", "audit_log", "invoices", "messages", "leads"):
            self.assertNotRegex(sql, rf"\bON\s+{forbidden}\b")

        # Patients table must only expose the 4 non-sensitive display/id columns.
        self.assertIn(
            'GRANT SELECT (id, first_name, last_name, patient_id) ON patients TO :"parser_user";',
            sql,
        )
        # Worker tables and column-scoped documents UPDATE must be granted.
        self.assertIn('GRANT SELECT, UPDATE ON clinical_document_imports TO :"parser_user";', sql)
        self.assertIn('GRANT SELECT, UPDATE ON document_auto_naming_jobs TO :"parser_user";', sql)
        self.assertIn('GRANT SELECT ON documents TO :"parser_user";', sql)
        self.assertRegex(sql, r"GRANT UPDATE \(\s*extracted_text,")

    def test_ensure_script_passes_password_via_getenv_and_rejects_same_user(self) -> None:
        script = ENSURE_SCRIPT.read_text(encoding="utf-8")
        self.assertIn(r"\getenv parser_password GMED_PARSER_ROLE_PASSWORD", script)
        self.assertIn('"$POSTGRES_PARSER_USER" == "$POSTGRES_USER"', script)

    def test_prod_compose_and_deploy_wire_parser_database_url_with_safe_fallback(self) -> None:
        compose = PROD_COMPOSE.read_text(encoding="utf-8")
        self.assertIn(
            'DATABASE_URL: "${GMED_PARSER_DATABASE_URL:-${GMED_DATABASE_URL:-postgres://gmed:gmed@postgres:5432/gmed}}"',
            compose,
        )
        deploy = DEPLOY_PROD.read_text(encoding="utf-8")
        self.assertIn('ensure-prod-parser-user.sh', deploy)


if __name__ == "__main__":
    unittest.main()
