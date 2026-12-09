import unittest

import generate_api_contracts as gen


class GenerateApiContractsTests(unittest.TestCase):
    def test_strip_cfg_test_skips_middle_module_without_truncating_rest(self) -> None:
        sample = """
#[derive(Deserialize)]
struct Before {
    a: String,
}

#[cfg(test)]
mod tests {
    #[derive(Deserialize)]
    struct TestOnly {
        x: i32,
    }
}

#[derive(Deserialize)]
struct After {
    b: Option<i32>,
}
"""
        items = gen.parse_route_items("Sample", sample)
        names = [it.rust_name for it in items]
        self.assertEqual(names, ["Before", "After"])

    def test_flatten_emits_index_signature_not_literal_key(self) -> None:
        sample = """
#[derive(Deserialize)]
struct StatusBody {
    status: String,
    #[serde(flatten)]
    confirmations: ExtraFlags,
}
"""
        items = gen.parse_route_items("Invoices", sample)
        rendered = gen.render_item(items[0], {"StatusBody": "InvoicesStatusBody"}, "invoices.rs")
        self.assertIn("status: string;", rendered)
        self.assertIn("[flattenedKey: string]: unknown;", rendered)
        self.assertNotIn("confirmations:", rendered.split("/** Additional")[0])

    def test_untagged_enum_renders_union(self) -> None:
        sample = """
#[derive(Deserialize)]
#[serde(untagged)]
enum MoneyInput {
    String(String),
    Number(JsonNumber),
}
"""
        items = gen.parse_route_items("Invoices", sample)
        rendered = gen.render_item(items[0], {"MoneyInput": "InvoicesMoneyInput"}, "invoices.rs")
        self.assertIn("export type InvoicesMoneyInput = string | number;", rendered)

    def test_committed_contracts_match_rust_sources(self) -> None:
        generated = gen.generate_contracts_ts()
        self.assertTrue(gen.OUTPUT_FILE.exists(), "generated-contracts.ts must exist")
        self.assertEqual(gen.OUTPUT_FILE.read_text(encoding="utf-8"), generated)


if __name__ == "__main__":
    unittest.main()
