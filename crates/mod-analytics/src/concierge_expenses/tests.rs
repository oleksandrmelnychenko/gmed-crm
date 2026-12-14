use super::*;

fn day(value: &str) -> NaiveDate {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
}

#[test]
fn concierge_external_invoice_numbers_use_yearly_sequential_format() {
    assert_eq!(
        concierge_external_invoice_number_on(day("2026-12-09"), 1),
        "CON-2026-0001"
    );
    assert_eq!(
        concierge_external_invoice_number_on(day("2026-06-15"), 42),
        "CON-2026-0042"
    );
    assert_eq!(
        concierge_external_invoice_number_on(day("2026-12-31"), 9999),
        "CON-2026-9999"
    );
    assert_eq!(
        concierge_external_invoice_number_on(day("2026-12-31"), 10_000),
        "CON-2026-10000"
    );
    assert_eq!(
        concierge_external_invoice_number_on(day("2027-01-01"), 1),
        "CON-2027-0001"
    );
}
