#!/usr/bin/env python3
"""Generate TypeScript API contracts directly from Rust domain & route DTOs.

Zero-dependency codegen for the GMed workspace:
- `crates/domain/src/role.rs` -> `GENERATED_ROLES`, `GeneratedRole`
- `crates/domain/src/access/capabilities.rs` -> `GENERATED_CAPABILITIES`, `GeneratedCapability`
- `crates/server/src/routes/{leads,orders,invoices}.rs` -> typed TS interfaces/unions
  for every non-test `#[derive(...Serialize/Deserialize...)]` struct and enum.

Usage:
    python3 scripts/generate_api_contracts.py          # regenerate file
    python3 scripts/generate_api_contracts.py --check  # fail if out of date (CI)
"""

from __future__ import annotations

import argparse
import difflib
import pathlib
import re
import sys
from dataclasses import dataclass

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
ROLE_SOURCE = REPO_ROOT / "crates/domain/src/role.rs"
CAPABILITIES_SOURCE = REPO_ROOT / "crates/domain/src/access/capabilities.rs"
ROUTE_SOURCES: list[tuple[str, pathlib.Path]] = [
    ("Leads", REPO_ROOT / "crates/server/src/routes/leads.rs"),
    ("Orders", REPO_ROOT / "crates/server/src/routes/orders.rs"),
    ("Invoices", REPO_ROOT / "crates/server/src/routes/invoices.rs"),
]
EXTRA_ROUTE_SOURCES: dict[str, list[pathlib.Path]] = {
    "Orders": [
        REPO_ROOT / "crates/mod-orders/src/orders.rs",
    ],
    "Invoices": [
        REPO_ROOT / "crates/mod-invoices/src/invoices.rs",
        REPO_ROOT / "crates/billing-core/src/document_terms.rs",
    ],
}
OUTPUT_FILE = REPO_ROOT / "frontend/src/lib/api/generated-contracts.ts"


def to_snake_case(name: str) -> str:
    s1 = re.sub(r"(.)([A-Z][a-z]+)", r"\1_\2", name)
    return re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", s1).lower()


def to_camel_case(name: str) -> str:
    parts = [p for p in name.split("_") if p]
    if not parts:
        return name
    return parts[0].lower() + "".join(p[:1].upper() + p[1:].lower() for p in parts[1:])


def apply_rename_all(name: str, rule: str | None) -> str:
    if not rule:
        return name
    if rule == "snake_case":
        return to_snake_case(name)
    if rule == "camelCase":
        return to_camel_case(to_snake_case(name))
    if rule == "lowercase":
        return name.lower()
    if rule == "UPPERCASE":
        return name.upper()
    if rule == "kebab-case":
        return to_snake_case(name).replace("_", "-")
    return name


def strip_comments(source: str) -> str:
    """Remove Rust line and block comments while preserving string literals."""
    out: list[str] = []
    i = 0
    n = len(source)
    block_depth = 0
    in_string = False
    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""
        if block_depth > 0:
            if ch == "/" and nxt == "*":
                block_depth += 1
                i += 2
            elif ch == "*" and nxt == "/":
                block_depth -= 1
                i += 2
            else:
                if ch == "\n":
                    out.append("\n")
                i += 1
            continue
        if in_string:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(source[i + 1])
                i += 2
                continue
            if ch == '"':
                in_string = False
            i += 1
            continue
        if ch == '"':
            in_string = True
            out.append(ch)
            i += 1
            continue
        if ch == "/" and nxt == "/":
            while i < n and source[i] != "\n":
                i += 1
            continue
        if ch == "/" and nxt == "*":
            block_depth = 1
            i += 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def find_matching_delim(source: str, open_idx: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    i = open_idx
    n = len(source)
    in_string = False
    while i < n:
        ch = source[i]
        if in_string:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_string = False
            i += 1
            continue
        if ch == '"':
            in_string = True
            i += 1
            continue
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def strip_cfg_test_items(source: str) -> str:
    """Remove every `#[cfg(test)]` module/item block cleanly by brace matching."""
    out: list[str] = []
    pos = 0
    pattern = re.compile(r"#\[cfg\(test\)\]")
    while True:
        match = pattern.search(source, pos)
        if not match:
            out.append(source[pos:])
            break
        out.append(source[pos : match.start()])
        # Scan forward past attributes until `{` or `;`
        i = match.end()
        n = len(source)
        while i < n and source[i] not in "{;":
            if source[i] == "#":
                bracket = source.find("[", i)
                if bracket != -1:
                    end_b = find_matching_delim(source, bracket, "[", "]")
                    if end_b != -1:
                        i = end_b + 1
                        continue
            i += 1
        if i >= n:
            break
        if source[i] == ";":
            pos = i + 1
        else:
            end_brace = find_matching_delim(source, i, "{", "}")
            if end_brace == -1:
                break
            pos = end_brace + 1
    return "".join(out)


def split_top_level(text: str, sep: str = ",") -> list[str]:
    parts: list[str] = []
    cur: list[str] = []
    angle = paren = bracket = brace = 0
    in_string = False
    i = 0
    while i < len(text):
        ch = text[i]
        if in_string:
            cur.append(ch)
            if ch == "\\" and i + 1 < len(text):
                cur.append(text[i + 1])
                i += 2
                continue
            if ch == '"':
                in_string = False
            i += 1
            continue
        if ch == '"':
            in_string = True
            cur.append(ch)
        elif ch == "<":
            angle += 1
            cur.append(ch)
        elif ch == ">":
            angle = max(0, angle - 1)
            cur.append(ch)
        elif ch == "(":
            paren += 1
            cur.append(ch)
        elif ch == ")":
            paren = max(0, paren - 1)
            cur.append(ch)
        elif ch == "[":
            bracket += 1
            cur.append(ch)
        elif ch == "]":
            bracket = max(0, bracket - 1)
            cur.append(ch)
        elif ch == "{":
            brace += 1
            cur.append(ch)
        elif ch == "}":
            brace = max(0, brace - 1)
            cur.append(ch)
        elif ch == sep and angle == paren == bracket == brace == 0:
            part = "".join(cur).strip()
            if part:
                parts.append(part)
            cur = []
        else:
            cur.append(ch)
        i += 1
    tail = "".join(cur).strip()
    if tail:
        parts.append(tail)
    return parts


def parse_roles(role_src: str) -> list[str]:
    clean = strip_cfg_test_items(strip_comments(role_src))
    m = re.search(r"pub\s+enum\s+Role\s*\{([^}]*)\}", clean, re.S)
    if not m:
        raise ValueError("Could not find `pub enum Role` in role.rs")
    variants: list[str] = []
    for raw in split_top_level(m.group(1)):
        # Strip leading attributes
        cleaned = re.sub(r"#\[[^\]]*\]", "", raw).strip()
        if cleaned:
            variants.append(to_snake_case(cleaned))
    if not variants:
        raise ValueError("Parsed zero Role variants from role.rs")
    return variants


def parse_capabilities(cap_src: str) -> list[str]:
    clean = strip_cfg_test_items(strip_comments(cap_src))
    m = re.search(r"capabilities!\s*\{", clean)
    if not m:
        raise ValueError("Could not find `capabilities! { ... }` in capabilities.rs")
    end = find_matching_delim(clean, m.end() - 1, "{", "}")
    if end == -1:
        raise ValueError("Unclosed `capabilities!` macro in capabilities.rs")
    body = clean[m.end() : end]
    caps = re.findall(r"\b[A-Z][A-Za-z0-9_]*\s*=>\s*\"([^\"]+)\"", body)
    if not caps:
        raise ValueError("Parsed zero capabilities from capabilities.rs")
    return caps


def extract_attributes_and_rest(chunk: str) -> tuple[list[str], str]:
    attrs: list[str] = []
    i = 0
    n = len(chunk)
    while i < n:
        while i < n and chunk[i].isspace():
            i += 1
        if i + 1 < n and chunk[i] == "#" and chunk[i + 1] == "[":
            end = find_matching_delim(chunk, i + 1, "[", "]")
            if end == -1:
                break
            attrs.append(chunk[i : end + 1])
            i = end + 1
        else:
            break
    return attrs, chunk[i:].strip()


def parse_serde_meta(attrs: list[str]) -> dict[str, object]:
    meta: dict[str, object] = {
        "derive_serialize": False,
        "derive_deserialize": False,
        "rename": None,
        "rename_all": None,
        "skip": False,
        "default": False,
        "flatten": False,
        "untagged": False,
    }
    for attr in attrs:
        if attr.startswith("#[derive("):
            if re.search(r"\bSerialize\b", attr):
                meta["derive_serialize"] = True
            if re.search(r"\bDeserialize\b", attr):
                meta["derive_deserialize"] = True
        elif attr.startswith("#[serde("):
            inner = attr[len("#[serde(") : -2]
            if re.search(r"\bskip\b", inner):
                meta["skip"] = True
            if re.search(r"\bdefault\b", inner):
                meta["default"] = True
            if re.search(r"\bflatten\b", inner):
                meta["flatten"] = True
            if re.search(r"\buntagged\b", inner):
                meta["untagged"] = True
            m_rename_all = re.search(r'rename_all\s*=\s*"([^"]+)"', inner)
            if m_rename_all:
                meta["rename_all"] = m_rename_all.group(1)
            m_rename = re.search(r'(?<!_)\brename\s*=\s*"([^"]+)"', inner)
            if m_rename:
                meta["rename"] = m_rename.group(1)
    return meta


def rust_type_to_ts(rust_ty: str, local_types: dict[str, str]) -> tuple[str, bool]:
    """Convert a Rust field type into `(ts_type, is_option)`."""
    ty = " ".join(rust_ty.strip().split())
    # Strip lifetimes / references
    ty = re.sub(r"^&\s*(?:'[a-z_]+\s+)?(?:mut\s+)?", "", ty)

    if ty.startswith("Option<") and ty.endswith(">"):
        inner = ty[len("Option<") : -1].strip()
        inner_ts, inner_opt = rust_type_to_ts(inner, local_types)
        if inner_opt or inner_ts.endswith("| null") or inner_ts == "unknown":
            return inner_ts, True
        return f"{inner_ts} | null", True

    if ty.startswith("Vec<") and ty.endswith(">"):
        inner = ty[len("Vec<") : -1].strip()
        inner_ts, _ = rust_type_to_ts(inner, local_types)
        if " | " in inner_ts:
            return f"({inner_ts})[]", False
        return f"{inner_ts}[]", False

    for map_prefix in ("HashMap<", "BTreeMap<", "IndexMap<", "std::collections::HashMap<", "std::collections::BTreeMap<"):
        if ty.startswith(map_prefix) and ty.endswith(">"):
            inner = ty[len(map_prefix) : -1]
            args = split_top_level(inner)
            if len(args) == 2:
                k_ts, _ = rust_type_to_ts(args[0], local_types)
                v_ts, _ = rust_type_to_ts(args[1], local_types)
                k_norm = "string" if k_ts not in ("string", "number") else k_ts
                return f"Record<{k_norm}, {v_ts}>", False

    if ty.startswith("Box<") and ty.endswith(">"):
        return rust_type_to_ts(ty[4:-1], local_types)

    if ty.startswith("(") and ty.endswith(")"):
        inner = ty[1:-1].strip()
        if not inner:
            return "null", False
        elems = [rust_type_to_ts(p, local_types)[0] for p in split_top_level(inner)]
        return f"[{', '.join(elems)}]", False

    # Base identifier (last path segment)
    base = ty.split("::")[-1]
    if base in {"String", "str", "Uuid", "NaiveDate", "NaiveTime", "NaiveDateTime", "Decimal", "BigDecimal"}:
        return "string", False
    if ty.startswith("DateTime<") or ty.startswith("chrono::DateTime<") or base == "DateTime":
        return "string", False
    if base in {"bool"}:
        return "boolean", False
    if base in {
        "i8",
        "i16",
        "i32",
        "i64",
        "i128",
        "isize",
        "u8",
        "u16",
        "u32",
        "u64",
        "u128",
        "usize",
        "f32",
        "f64",
        "JsonNumber",
        "Number",
    }:
        return "number", False
    if base == "Value" or ty == "serde_json::Value":
        return "unknown", False
    if base == "Role":
        return "GeneratedRole", False
    if base == "Capability":
        return "GeneratedCapability", False
    if base in local_types:
        return local_types[base], False
    return "unknown", False


@dataclass
class ParsedItem:
    kind: str  # "struct" | "enum"
    rust_name: str
    ts_name: str
    attrs: list[str]
    meta: dict[str, object]
    body: str


def parse_route_items(prefix: str, source: str) -> list[ParsedItem]:
    clean = strip_cfg_test_items(strip_comments(source))
    items: list[ParsedItem] = []

    # Scan for item-level `#[derive(...)]` blocks followed by struct/enum
    pos = 0
    n = len(clean)
    header_re = re.compile(
        r"(?:pub(?:\([^)]*\))?\s+)?(struct|enum)\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:<[^>]*>\s*)?\{"
    )
    while pos < n:
        idx = clean.find("#[", pos)
        if idx == -1:
            break
        # Collect contiguous attributes starting at idx
        attrs: list[str] = []
        cursor = idx
        while cursor < n:
            while cursor < n and clean[cursor].isspace():
                cursor += 1
            if cursor + 1 < n and clean[cursor] == "#" and clean[cursor + 1] == "[":
                end = find_matching_delim(clean, cursor + 1, "[", "]")
                if end == -1:
                    break
                attrs.append(clean[cursor : end + 1])
                cursor = end + 1
            else:
                break
        while cursor < n and clean[cursor].isspace():
            cursor += 1
        m = header_re.match(clean, cursor)
        if not m:
            pos = max(cursor, idx + 2)
            continue
        open_brace = m.end() - 1
        close_brace = find_matching_delim(clean, open_brace, "{", "}")
        if close_brace == -1:
            break
        meta = parse_serde_meta(attrs)
        if meta["derive_serialize"] or meta["derive_deserialize"]:
            kind = m.group(1)
            rust_name = m.group(2)
            items.append(
                ParsedItem(
                    kind=kind,
                    rust_name=rust_name,
                    ts_name=f"{prefix}{rust_name}",
                    attrs=attrs,
                    meta=meta,
                    body=clean[open_brace + 1 : close_brace],
                )
            )
        pos = close_brace + 1
    return items


def render_item(item: ParsedItem, local_types: dict[str, str], source_rel: str) -> str:
    rename_all = item.meta["rename_all"]
    rename_all_str = rename_all if isinstance(rename_all, str) else None

    if item.kind == "enum":
        variants = split_top_level(item.body)
        if item.meta["untagged"]:
            ts_parts: list[str] = []
            for raw in variants:
                v_attrs, rest = extract_attributes_and_rest(raw)
                v_meta = parse_serde_meta(v_attrs)
                if v_meta["skip"] or not rest:
                    continue
                m_tuple = re.match(r"^[A-Za-z_][A-Za-z0-9_]*\((.+)\)$", rest, re.S)
                if m_tuple:
                    ts_t, _ = rust_type_to_ts(m_tuple.group(1), local_types)
                    if ts_t not in ts_parts:
                        ts_parts.append(ts_t)
                else:
                    if "unknown" not in ts_parts:
                        ts_parts.append("unknown")
            union_expr = " | ".join(ts_parts) if ts_parts else "unknown"
            return f"/** Source: `{source_rel}` (`enum {item.rust_name}`) */\nexport type {item.ts_name} = {union_expr};"

        literals: list[str] = []
        for raw in variants:
            v_attrs, rest = extract_attributes_and_rest(raw)
            v_meta = parse_serde_meta(v_attrs)
            if v_meta["skip"] or not rest:
                continue
            m_name = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)", rest)
            if not m_name:
                continue
            v_name = m_name.group(1)
            wire = (
                str(v_meta["rename"])
                if v_meta["rename"]
                else apply_rename_all(v_name, rename_all_str)
            )
            literals.append(f'"{wire}"')
        union_expr = " | ".join(literals) if literals else "string"
        return f"/** Source: `{source_rel}` (`enum {item.rust_name}`) */\nexport type {item.ts_name} = {union_expr};"

    # struct
    lines: list[str] = [
        f"/** Source: `{source_rel}` (`struct {item.rust_name}`) */",
        f"export interface {item.ts_name} {{",
    ]
    flattened_fields: list[str] = []
    for raw in split_top_level(item.body):
        f_attrs, rest = extract_attributes_and_rest(raw)
        f_meta = parse_serde_meta(f_attrs)
        if f_meta["skip"] or not rest:
            continue
        # Remove leading visibility
        rest = re.sub(r"^pub(?:\([^)]*\))?\s+", "", rest)
        if ":" not in rest:
            continue
        field_name_raw, field_ty_raw = rest.split(":", 1)
        field_name_raw = field_name_raw.strip().removeprefix("r#")
        if f_meta["flatten"]:
            flattened_fields.append(f"{field_name_raw}: {field_ty_raw.strip()}")
            continue
        ts_type, is_option = rust_type_to_ts(field_ty_raw, local_types)
        wire_name = (
            str(f_meta["rename"])
            if f_meta["rename"]
            else apply_rename_all(field_name_raw, rename_all_str)
        )
        optional = bool(is_option or f_meta["default"])
        prop = wire_name if re.match(r"^[A-Za-z_$][A-Za-z0-9_$]*$", wire_name) else f'"{wire_name}"'
        opt_mark = "?" if optional else ""
        lines.append(f"  {prop}{opt_mark}: {ts_type};")
    if flattened_fields:
        joined = ", ".join(flattened_fields)
        lines.append(f"  /** Additional fields flattened from Rust ({joined}). */")
        lines.append("  [flattenedKey: string]: unknown;")
    lines.append("}")
    return "\n".join(lines)


def generate_contracts_ts() -> str:
    roles = parse_roles(ROLE_SOURCE.read_text(encoding="utf-8"))
    capabilities = parse_capabilities(CAPABILITIES_SOURCE.read_text(encoding="utf-8"))

    blocks: list[str] = [
        "// @generated by scripts/generate_api_contracts.py — DO NOT EDIT BY HAND.",
        "// Re-run `python3 scripts/generate_api_contracts.py` after changing Rust roles,",
        "// capabilities, or core route request DTOs.",
        "",
        "export const GENERATED_ROLES = [",
        *[f'  "{r}",' for r in roles],
        "] as const;",
        "",
        "export type GeneratedRole = (typeof GENERATED_ROLES)[number];",
        "",
        "export const GENERATED_CAPABILITIES = [",
        *[f'  "{c}",' for c in capabilities],
        "] as const;",
        "",
        "export type GeneratedCapability = (typeof GENERATED_CAPABILITIES)[number];",
        "",
    ]

    for prefix, path in ROUTE_SOURCES:
        rel = path.relative_to(REPO_ROOT).as_posix()
        source_files = [path]
        sub_dir = path.with_suffix("")
        if sub_dir.is_dir():
            for child in sorted(sub_dir.rglob("*.rs")):
                if child.name == "tests.rs" or child.name.endswith("_tests.rs"):
                    continue
                source_files.append(child)
        for extra in EXTRA_ROUTE_SOURCES.get(prefix, []):
            if extra.is_file():
                source_files.append(extra)
            extra_sub_dir = extra.with_suffix("")
            if extra_sub_dir.is_dir():
                for child in sorted(extra_sub_dir.rglob("*.rs")):
                    if child.name == "tests.rs" or child.name.endswith("_tests.rs"):
                        continue
                    source_files.append(child)
        items: list[RustItem] = []
        seen_names: set[str] = set()
        for src in source_files:
            for it in parse_route_items(prefix, src.read_text(encoding="utf-8")):
                if it.rust_name in seen_names:
                    continue
                seen_names.add(it.rust_name)
                items.append(it)
        local_types = {it.rust_name: it.ts_name for it in items}
        blocks.append(f"// {'-' * 75}")
        blocks.append(f"// {rel} ({len(items)} contracts)")
        blocks.append(f"// {'-' * 75}")
        blocks.append("")
        for it in items:
            blocks.append(render_item(it, local_types, rel))
            blocks.append("")

    return "\n".join(blocks).rstrip() + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Generate TS API contracts from Rust sources.")
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify the committed contract file is up to date without modifying it.",
    )
    args = parser.parse_args(argv)

    generated = generate_contracts_ts()

    if args.check:
        if not OUTPUT_FILE.exists():
            print(
                f"ERROR: {OUTPUT_FILE.relative_to(REPO_ROOT)} is missing. "
                "Run `python3 scripts/generate_api_contracts.py`.",
                file=sys.stderr,
            )
            return 1
        current = OUTPUT_FILE.read_text(encoding="utf-8")
        if current != generated:
            diff = "".join(
                difflib.unified_diff(
                    current.splitlines(keepends=True),
                    generated.splitlines(keepends=True),
                    fromfile=str(OUTPUT_FILE.relative_to(REPO_ROOT)),
                    tofile="generated",
                    n=2,
                )
            )
            print(
                "ERROR: frontend/src/lib/api/generated-contracts.ts is out of date with Rust DTOs.\n"
                "Run `python3 scripts/generate_api_contracts.py` and commit the result.\n"
                + diff[:4000],
                file=sys.stderr,
            )
            return 1
        print("API contract check passed: frontend/src/lib/api/generated-contracts.ts is in sync.")
        return 0

    OUTPUT_FILE.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT_FILE.write_text(generated, encoding="utf-8")
    print(f"Wrote {OUTPUT_FILE.relative_to(REPO_ROOT)} ({len(generated.splitlines())} lines).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
