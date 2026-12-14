pub const PASSTHROUGH_REASON: &str = "Durchlaufender Posten gemäß § 10 Abs. 1 Satz 5 UStG";
pub const MEDICAL_REASON: &str = "Steuerfreie Heilbehandlung nach § 4 Nr. 14 UStG";
pub const MEDICAL_REASON_CODE: &str = "VATEX-EU-132";
pub const GENERIC_REASON: &str = "Steuerfreie Leistung";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exemption {
    pub reason: String,
    pub code: Option<String>,
    pub pass_through: bool,
}

impl Exemption {
    pub fn pass_through() -> Self {
        Self {
            reason: PASSTHROUGH_REASON.to_string(),
            code: None,
            pass_through: true,
        }
    }

    pub fn medical() -> Self {
        Self {
            reason: MEDICAL_REASON.to_string(),
            code: Some(MEDICAL_REASON_CODE.to_string()),
            pass_through: false,
        }
    }
}
