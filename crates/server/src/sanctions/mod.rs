pub mod download;
pub use gmed_sanctions_core::{fsf, matching, normalize};
pub mod gate;
pub mod policy;
pub mod screening;
pub mod store;

pub const POSSIBLE_MATCH_NOTIFICATION_KIND: &str = "sanctions_possible_match";
pub const HIT_ENTITY_TYPE: &str = "sanctions_hit";
pub const MIN_REASON_CHARS: usize = 10;
pub const MAX_REASON_CHARS: usize = 2_000;

pub fn normalized_reason(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let length = trimmed.chars().count();
    if (MIN_REASON_CHARS..=MAX_REASON_CHARS).contains(&length) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_need_ten_to_two_thousand_characters() {
        assert_eq!(normalized_reason("  too short "), None);
        assert_eq!(
            normalized_reason("  Different birth date and city  ").as_deref(),
            Some("Different birth date and city")
        );
        assert_eq!(normalized_reason(&"x".repeat(2_001)), None);
    }
}
