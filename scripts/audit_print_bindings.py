from __future__ import annotations

import hashlib
import json
import re
import sys
from pathlib import Path
from xml.etree import ElementTree as ET
from zipfile import BadZipFile, ZipFile


ROOT = Path(__file__).resolve().parent.parent
PRINT_DIR = ROOT / "docs" / "print"
MANIFEST_PATH = PRINT_DIR / "bindings-manifest.json"
BACKEND_PATH = ROOT / "crates" / "server" / "src" / "routes" / "documents.rs"
FRONTEND_PATH = (
    ROOT / "frontend" / "src" / "pages" / "documents" / "model" / "document-bindings.ts"
)
LEAD_WIZARD_PATH = (
    ROOT / "frontend" / "src" / "pages" / "leads" / "ui" / "lead-wizard.tsx"
)
DOCUMENTS_PAGE_PATH = ROOT / "frontend" / "src" / "pages" / "documents" / "page.tsx"
PATIENT_DOCUMENT_FORM_PATH = (
    ROOT
    / "frontend"
    / "src"
    / "pages"
    / "patients"
    / "ui"
    / "sheets"
    / "patient-document-generate-dialog.tsx"
)
DOCUMENT_BINDING_FIELDS_FORM_PATH = (
    ROOT
    / "frontend"
    / "src"
    / "pages"
    / "documents"
    / "ui"
    / "document-template-binding-fields.tsx"
)
WORD_NS = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
NS = {"w": WORD_NS}
YELLOW_VALUES = {"yellow", "darkYellow"}


def extract_yellow_groups(path: Path) -> list[str]:
    with ZipFile(path) as archive:
        root = ET.fromstring(archive.read("word/document.xml"))

    groups: list[str] = []
    for paragraph in root.findall(".//w:p", NS):
        current: list[str] = []
        for run in paragraph.findall(".//w:r", NS):
            highlight = run.find("./w:rPr/w:highlight", NS)
            is_yellow = (
                highlight is not None
                and highlight.get(f"{{{WORD_NS}}}val") in YELLOW_VALUES
            )
            text = "".join(node.text or "" for node in run.findall(".//w:t", NS))
            if is_yellow:
                current.append(text)
            elif current:
                value = "".join(current).strip()
                if value:
                    groups.append(value)
                current = []
        if current:
            value = "".join(current).strip()
            if value:
                groups.append(value)
    return groups


def groups_digest(groups: list[str]) -> str:
    return hashlib.sha256("\n".join(groups).encode("utf-8")).hexdigest()


def contains_token(source: str, token: str) -> bool:
    return re.search(rf"(?<![A-Za-z0-9_]){re.escape(token)}(?![A-Za-z0-9_])", source) is not None


def validate_generated_template_registration(
    entry: dict[str, object],
    backend: str,
    frontend: str,
    lead_wizard: str,
    generation_forms: str,
    errors: list[str],
) -> None:
    template_id = entry.get("template_id")
    wizard_kind = entry.get("wizard_kind")
    label = entry.get("file") or template_id or "generated template"
    if not isinstance(template_id, str) or not isinstance(wizard_kind, str):
        errors.append(f"Invalid generated template entry: {entry!r}")
        return

    if f'id: "{template_id}"' not in backend:
        errors.append(f"{label}: backend template is missing: {template_id}")
    if entry.get("requires_binding_schema", True):
        if f"{template_id}: [" not in frontend and f"{template_id}: " not in frontend:
            errors.append(f"{label}: frontend binding schema is missing: {template_id}")
    if f'"{wizard_kind}"' not in lead_wizard:
        errors.append(f"{label}: lead wizard kind is missing: {wizard_kind}")
    if (
        f'generateLeadComplianceDocument("{template_id}")' not in lead_wizard
        and f'onGenerateLeadComplianceDocument("{template_id}")' not in lead_wizard
    ):
        errors.append(f"{label}: lead wizard generation action is missing: {template_id}")
    if f"wizardDocuments.{wizard_kind}" not in lead_wizard:
        errors.append(f"{label}: lead wizard document list is missing: {wizard_kind}")

    for heading in entry.get("wizard_heading_tokens", []):
        if heading not in lead_wizard:
            errors.append(f"{label}: lead wizard heading is missing: {heading}")
    for key in entry.get("manual_binding_keys", []):
        if not contains_token(backend, key):
            errors.append(f"{label}: backend PDF binding key is missing: {key}")
        if not contains_token(frontend, key):
            errors.append(f"{label}: frontend PDF binding key is missing: {key}")
    for token in entry.get("frontend_form_tokens", []):
        if token not in generation_forms:
            errors.append(f"{label}: generation form token is missing: {token}")
    for token in entry.get("runtime_tokens", []):
        if not contains_token(backend, token):
            errors.append(f"{label}: backend PDF builder is missing: {token}")


def read_source_tree(root_file: Path, extra_dirs: tuple[Path, ...] = ()) -> str:
    parts = [root_file.read_text(encoding="utf-8")]
    for directory in extra_dirs:
        if not directory.is_dir():
            continue
        for child in sorted(directory.rglob("*")):
            if not child.is_file():
                continue
            if child == root_file:
                continue
            if child.suffix not in {".rs", ".ts", ".tsx"}:
                continue
            if child.name == "tests.rs" or ".test." in child.name:
                continue
            parts.append(child.read_text(encoding="utf-8"))
    return "\n".join(parts)


def main() -> int:
    errors: list[str] = []
    if not MANIFEST_PATH.is_file():
        print(f"Missing manifest: {MANIFEST_PATH.relative_to(ROOT)}", file=sys.stderr)
        return 1

    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    entries = manifest.get("documents")
    if not isinstance(entries, list) or not entries:
        print("Print binding manifest contains no documents", file=sys.stderr)
        return 1

    backend = read_source_tree(
        BACKEND_PATH,
        (
            BACKEND_PATH.with_suffix(""),
            ROOT / "crates" / "doc-pdfs" / "src",
        ),
    )
    frontend = FRONTEND_PATH.read_text(encoding="utf-8")
    lead_wizard = read_source_tree(
        LEAD_WIZARD_PATH,
        (
            LEAD_WIZARD_PATH.parent / "wizard",
            LEAD_WIZARD_PATH.parent.parent / "model",
        ),
    )
    generation_forms = "\n".join(
        (
            read_source_tree(DOCUMENTS_PAGE_PATH, (DOCUMENTS_PAGE_PATH.parent,)),
            PATIENT_DOCUMENT_FORM_PATH.read_text(encoding="utf-8"),
            DOCUMENT_BINDING_FIELDS_FORM_PATH.read_text(encoding="utf-8"),
        )
    )
    manifest_files = {entry.get("file") for entry in entries}
    actual_files = {path.name for path in PRINT_DIR.glob("*.docx")}
    for name in sorted(actual_files - manifest_files):
        errors.append(f"DOCX is not registered in manifest: {name}")
    for name in sorted(manifest_files - actual_files):
        errors.append(f"Manifest DOCX is missing: {name}")

    total_highlights = 0
    for entry in entries:
        name = entry.get("file")
        template_id = entry.get("template_id")
        if not isinstance(name, str) or not isinstance(template_id, str):
            errors.append(f"Invalid manifest entry: {entry!r}")
            continue
        path = PRINT_DIR / name
        if not path.is_file():
            continue
        try:
            groups = extract_yellow_groups(path)
        except (BadZipFile, KeyError, ET.ParseError) as error:
            errors.append(f"Cannot inspect {name}: {error}")
            continue
        total_highlights += len(groups)
        expected_count = entry.get("highlight_count")
        if len(groups) != expected_count:
            errors.append(
                f"{name}: yellow group count changed ({len(groups)} != {expected_count})"
            )
        digest = groups_digest(groups)
        if digest != entry.get("highlight_sha256"):
            errors.append(f"{name}: yellow binding fingerprint changed ({digest})")
        if not groups and not entry.get("allow_no_highlights", False):
            errors.append(f"{name}: no yellow bindings found")

        if f'id: "{template_id}"' not in backend:
            errors.append(f"{name}: backend template is missing: {template_id}")
        if f"{template_id}: [" not in frontend and f"{template_id}: " not in frontend:
            errors.append(f"{name}: frontend binding schema is missing: {template_id}")

        manual_keys = entry.get("manual_binding_keys", [])
        runtime_tokens = entry.get("runtime_tokens", [])
        if groups and not manual_keys and not runtime_tokens:
            errors.append(f"{name}: highlighted values have no runtime mapping")
        for key in manual_keys:
            if not contains_token(backend, key):
                errors.append(f"{name}: backend binding key is missing: {key}")
            frontend_key = "service_lines_text" if key == "service_lines" else (
                "clinics_text" if key == "clinics" else key
            )
            if not contains_token(frontend, frontend_key):
                errors.append(f"{name}: frontend binding key is missing: {frontend_key}")
        for token in runtime_tokens:
            if not contains_token(backend, token):
                errors.append(f"{name}: runtime token is missing: {token}")

    pdf_entries = manifest.get("pdf_references")
    if not isinstance(pdf_entries, list) or not pdf_entries:
        errors.append("Print binding manifest contains no PDF references")
        pdf_entries = []

    pdf_manifest_files = {entry.get("file") for entry in pdf_entries}
    actual_pdf_files = {path.name for path in PRINT_DIR.glob("*.pdf")}
    for name in sorted(actual_pdf_files - pdf_manifest_files):
        errors.append(f"PDF is not registered in manifest: {name}")
    for name in sorted(pdf_manifest_files - actual_pdf_files):
        errors.append(f"Manifest PDF is missing: {name}")

    for entry in pdf_entries:
        name = entry.get("file")
        template_id = entry.get("template_id")
        wizard_kind = entry.get("wizard_kind")
        if not all(isinstance(value, str) for value in (name, template_id, wizard_kind)):
            errors.append(f"Invalid PDF manifest entry: {entry!r}")
            continue

        path = PRINT_DIR / name
        if not path.is_file():
            continue
        data = path.read_bytes()
        if not data.startswith(b"%PDF-"):
            errors.append(f"{name}: invalid PDF header")
        digest = hashlib.sha256(data).hexdigest()
        if digest != entry.get("sha256"):
            errors.append(f"{name}: PDF fingerprint changed ({digest})")
        page_count = len(re.findall(rb"/Type\s*/Page\b", data))
        if page_count != entry.get("page_count"):
            errors.append(
                f"{name}: PDF page count changed ({page_count} != {entry.get('page_count')})"
            )

        validate_generated_template_registration(
            entry,
            backend,
            frontend,
            lead_wizard,
            generation_forms,
            errors,
        )

    generated_entries = manifest.get("generated_templates", [])
    if not isinstance(generated_entries, list):
        errors.append("Print binding manifest generated_templates must be a list")
        generated_entries = []
    for entry in generated_entries:
        if not isinstance(entry, dict):
            errors.append(f"Invalid generated template entry: {entry!r}")
            continue
        validate_generated_template_registration(
            entry,
            backend,
            frontend,
            lead_wizard,
            generation_forms,
            errors,
        )

    for forbidden in ("Salesforce",):
        if forbidden in backend:
            errors.append(f"Hard-coded legal/document identity remains in backend: {forbidden}")

    if errors:
        print("Print binding audit failed:", file=sys.stderr)
        for error in errors:
            print(f" - {error}", file=sys.stderr)
        return 1

    print(
        f"Print binding audit passed: {len(entries)} DOCX references, "
        f"{len(pdf_entries)} PDF references, {total_highlights} grouped yellow bindings, "
        "all mapped."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
