pub mod bfarm_rote_hand;
pub mod bmp_import;
pub mod drug_matching;
pub mod gba_ais;
pub mod medication_ai_provider;
pub mod medication_benefit_evidence;
pub mod medication_identity;
pub mod medication_intelligence_sources;

pub(crate) fn hex_encode(bytes: impl AsRef<[u8]>) -> String {
    const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
    let bytes = bytes.as_ref();
    let mut output = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        output.push(HEX_DIGITS[(byte >> 4) as usize] as char);
        output.push(HEX_DIGITS[(byte & 0x0f) as usize] as char);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::hex_encode;

    #[test]
    fn hex_encode_matches_lowercase_hex() {
        assert_eq!(hex_encode([]), "");
        assert_eq!(hex_encode([0x00, 0x0a, 0x5f, 0xff]), "000a5fff");
    }
}
