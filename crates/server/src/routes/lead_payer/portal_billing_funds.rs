use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaymentRouteBy {
    Patient,
    Guardian,
    Payer,
}

impl PaymentRouteBy {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Patient => "patient",
            Self::Guardian => "guardian",
            Self::Payer => "payer",
        }
    }

    pub(crate) fn asks(self) -> bool {
        !matches!(self, Self::Payer)
    }
}

#[derive(Debug)]
pub(crate) enum PortalBillingError {
    Invalid {
        field: String,
        message: &'static str,
    },
    RouteByPayer,
    NotDeclared,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for PortalBillingError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortalBillingPatch {
    #[serde(default, deserialize_with = "sent")]
    pub(super) payment_method: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) payment_method_details: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) account_country: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) account_holder: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) bank_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) via_third_party: Option<Option<bool>>,
    #[serde(default, deserialize_with = "sent")]
    pub(super) via_third_party_details: Option<Option<String>>,
}

impl PortalBillingPatch {
    pub(crate) fn parse(body: &Value) -> Result<Self, PortalBillingError> {
        let invalid = |field: &str, message: &'static str| PortalBillingError::Invalid {
            field: field.to_string(),
            message,
        };
        let Some(object) = body.as_object() else {
            return Err(invalid("body", "A JSON object is expected"));
        };
        for (key, value) in object {
            let key = key.as_str();
            if !BILLING_PORTAL_FIELDS[SECTION_SEVEN_FIELDS..].contains(&key) {
                return Err(invalid(key, "Unknown field"));
            }
            let expected = match (key, value) {
                (_, Value::Null) => true,
                ("via_third_party", Value::Bool(_)) => true,
                ("via_third_party", _) => false,
                (_, Value::String(_)) => true,
                _ => false,
            };
            if !expected {
                return Err(invalid(
                    key,
                    if key == "via_third_party" {
                        "true, false or null is expected"
                    } else {
                        "A text is expected"
                    },
                ));
            }
        }
        serde_json::from_value(body.clone())
            .map_err(|_| invalid("body", "The body could not be read"))
    }

    pub(crate) fn touches_payment_route(&self) -> bool {
        self.payment_method.is_some()
            || self.payment_method_details.is_some()
            || self.account_country.is_some()
            || self.account_holder.is_some()
            || self.bank_name.is_some()
            || self.via_third_party.is_some()
            || self.via_third_party_details.is_some()
    }
}

pub(super) fn billing_text(
    value: Option<&str>,
    max: usize,
) -> Result<Option<String>, &'static str> {
    let value = value
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if value.chars().count() > max {
        return Err("Too long");
    }
    if value.chars().any(char::is_control) {
        return Err("Invalid characters");
    }
    Ok((!value.is_empty()).then_some(value))
}

pub(super) fn billing_long_text(
    value: Option<&str>,
    max: usize,
) -> Result<Option<String>, &'static str> {
    let value = value
        .unwrap_or_default()
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let value = value.trim();
    if value.chars().count() > max {
        return Err("Too long");
    }
    if value
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err("Invalid characters");
    }
    Ok((!value.is_empty()).then(|| value.to_string()))
}

pub(super) fn billing_choice(
    value: Option<&str>,
    values: &[&str],
) -> Result<Option<String>, &'static str> {
    let value = value.map(str::trim).unwrap_or_default();
    if value.is_empty() {
        return Ok(None);
    }
    if values.contains(&value) {
        Ok(Some(value.to_string()))
    } else {
        Err("Not one of the allowed values")
    }
}

impl Declaration {
    pub(crate) fn carry_billing(&mut self, previous: Option<&Declaration>) {
        let Some(previous) = previous else {
            return;
        };
        self.invoice_to = previous.invoice_to.clone();
        self.invoice_name = previous.invoice_name.clone();
        self.invoice_address_supplement = previous.invoice_address_supplement.clone();
        self.invoice_street = previous.invoice_street.clone();
        self.invoice_zip = previous.invoice_zip.clone();
        self.invoice_city = previous.invoice_city.clone();
        self.invoice_country = previous.invoice_country.clone();
        self.invoice_email = previous.invoice_email.clone();
        self.invoice_vat_id = previous.invoice_vat_id.clone();
        self.invoice_tax_number = previous.invoice_tax_number.clone();
        self.payment_method = previous.payment_method.clone();
        self.payment_method_details = previous.payment_method_details.clone();
        self.account_country = previous.account_country.clone();
        self.account_holder = previous.account_holder.clone();
        self.bank_name = previous.bank_name.clone();
        self.via_third_party = previous.via_third_party;
        self.via_third_party_details = previous.via_third_party_details.clone();
        if !self.is_third_party() && self.invoice_to.as_deref() == Some(INVOICE_TO_PAYER) {
            self.invoice_to = None;
        }
        let same_payer = previous.payer_kind == self.payer_kind
            && previous.payer_representative_id == self.payer_representative_id
            && (!self.is_third_party() || previous.same_payer(self));
        if !same_payer {
            self.clear_payment_route();
        }
        self.clear_dependent_billing();
    }

    pub(crate) fn carry_self_funds(&mut self, previous: Option<&Declaration>) {
        let kept = previous.filter(|previous| {
            self.payer_kind == PAYER_KIND_SELF && previous.payer_kind == PAYER_KIND_SELF
        });
        self.self_funds_source = kept.and_then(|previous| previous.self_funds_source.clone());
        self.self_funds_description =
            kept.and_then(|previous| previous.self_funds_description.clone());
        self.self_funds_entered_by =
            kept.and_then(|previous| previous.self_funds_entered_by.clone());
    }

    pub(super) fn apply_staff_self_funds(
        &mut self,
        input: &DeclarationInput,
    ) -> Result<(), &'static str> {
        let before = (
            self.self_funds_source.clone(),
            self.self_funds_description.clone(),
        );
        if let Some(value) = &input.self_funds_source {
            let source = text(value, SHORT_TEXT_MAX).map_err(|_| "self_funds_source_invalid")?;
            if source
                .as_deref()
                .is_some_and(|source| !STATED_FUNDS_SOURCES.contains(&source))
            {
                return Err("self_funds_source_invalid");
            }
            self.self_funds_source = source;
        }
        if let Some(value) = &input.self_funds_description {
            self.self_funds_description = text(value, LONG_TEXT_MAX)?;
        }
        if self.self_funds_source.is_none() && self.self_funds_description.is_none() {
            self.self_funds_entered_by = None;
        } else if (
            self.self_funds_source.clone(),
            self.self_funds_description.clone(),
        ) != before
        {
            self.self_funds_entered_by =
                Some(crate::routes::lead_funds::ENTERED_BY_STAFF.to_string());
        }
        Ok(())
    }

    pub(crate) fn carry_payer_funds_stated(&mut self, previous: Option<&Declaration>) {
        let kept = previous.filter(|previous| {
            self.is_third_party() && previous.is_third_party() && previous.same_payer(self)
        });
        self.payer_funds_source_stated =
            kept.and_then(|previous| previous.payer_funds_source_stated.clone());
        self.payer_funds_description_stated =
            kept.and_then(|previous| previous.payer_funds_description_stated.clone());
    }

    pub(crate) fn carry_identity_adoption(&mut self, previous: Option<&Declaration>) {
        let same_payer = previous
            .filter(|previous| previous.payer_kind == self.payer_kind && previous.same_payer(self));
        self.identity_adopted_at = same_payer.and_then(|previous| previous.identity_adopted_at);
        self.identity_adopted_key =
            same_payer.and_then(|previous| previous.identity_adopted_key.clone());
    }

    pub(crate) fn identity_adopted_for_current_payer(&self) -> bool {
        self.is_third_party()
            && self.identity_adopted_at.is_some()
            && self
                .identity_adopted_key
                .as_ref()
                .is_some_and(|key| same_payer_key(key, &self.payer_key()))
    }

    pub(crate) fn take_payment_route(&mut self) -> Vec<&'static str> {
        let before = self.clone();
        self.clear_payment_route();
        changed_billing_fields(&before, self)
    }

    pub(crate) fn has_payment_route(&self) -> bool {
        self.payment_method.is_some()
            || self.payment_method_details.is_some()
            || self.account_country.is_some()
            || self.account_holder.is_some()
            || self.bank_name.is_some()
            || self.via_third_party.is_some()
            || self.via_third_party_details.is_some()
    }

    pub(super) fn clear_payment_route(&mut self) {
        self.payment_method = None;
        self.payment_method_details = None;
        self.account_country = None;
        self.account_holder = None;
        self.bank_name = None;
        self.via_third_party = None;
        self.via_third_party_details = None;
    }

    pub(super) fn clear_dependent_billing(&mut self) {
        if self.invoice_to.as_deref() != Some(INVOICE_TO_OTHER) {
            self.invoice_name = None;
            self.invoice_address_supplement = None;
            self.invoice_street = None;
            self.invoice_zip = None;
            self.invoice_city = None;
            self.invoice_country = None;
        }
        if self.invoice_to.as_deref() == Some(INVOICE_TO_PAYER) {
            self.invoice_email = None;
        }
        if self.payment_method.as_deref() != Some(PAYMENT_METHOD_OTHER) {
            self.payment_method_details = None;
        }
        if !matches!(
            self.payment_method.as_deref(),
            Some(PAYMENT_METHOD_BANK_TRANSFER | PAYMENT_METHOD_CARD)
        ) {
            self.account_country = None;
            self.account_holder = None;
            self.bank_name = None;
        }
        if self.via_third_party != Some(true) {
            self.via_third_party_details = None;
        }
    }

    pub(crate) fn payment_route_flags(&self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        match self.payment_method.as_deref() {
            Some(PAYMENT_METHOD_CASH) => flags.push("cash_payment"),
            Some(PAYMENT_METHOD_CRYPTO) => flags.push("crypto_payment"),
            Some(PAYMENT_METHOD_OTHER) => flags.push("other_method"),
            _ => {}
        }
        if self.via_third_party == Some(true) {
            flags.push("third_party_payment");
        }
        flags
    }

    pub(crate) fn billing_portal_json(
        &self,
        payment_route_by: PaymentRouteBy,
        account_holder_suggestion: Option<&str>,
    ) -> Value {
        let shown = payment_route_by.asks();
        let route = |value: Value| if shown { value } else { Value::Null };
        json!({
            "invoice_to": self.invoice_to,
            "invoice_name": self.invoice_name,
            "invoice_address_supplement": self.invoice_address_supplement,
            "invoice_street": self.invoice_street,
            "invoice_zip": self.invoice_zip,
            "invoice_city": self.invoice_city,
            "invoice_country": self.invoice_country,
            "invoice_email": self.invoice_email,
            "payer_declared": self.is_third_party(),
            "payment_route_by": payment_route_by.as_str(),
            "payment_method": route(json!(self.payment_method)),
            "payment_method_details": route(json!(self.payment_method_details)),
            "account_country": route(json!(self.account_country)),
            "account_holder": route(json!(self.account_holder)),
            "bank_name": route(json!(self.bank_name)),
            "via_third_party": route(json!(self.via_third_party)),
            "via_third_party_details": route(json!(self.via_third_party_details)),
            "account_holder_suggestion": account_holder_suggestion,
        })
    }

    pub(crate) fn billing_staff_json(&self, payment_route_by: PaymentRouteBy) -> Value {
        json!({
            "invoice_to": self.invoice_to,
            "invoice_name": self.invoice_name,
            "invoice_address_supplement": self.invoice_address_supplement,
            "invoice_street": self.invoice_street,
            "invoice_zip": self.invoice_zip,
            "invoice_city": self.invoice_city,
            "invoice_country": self.invoice_country,
            "invoice_email": self.invoice_email,
            "invoice_vat_id": self.invoice_vat_id,
            "invoice_tax_number": self.invoice_tax_number,
            "payment_route_by": payment_route_by.as_str(),
            "payment_method": self.payment_method,
            "payment_method_details": self.payment_method_details,
            "account_country": self.account_country,
            "account_holder": self.account_holder,
            "bank_name": self.bank_name,
            "via_third_party": self.via_third_party,
            "via_third_party_details": self.via_third_party_details,
            "compliance_flags": self.payment_route_flags(),
        })
    }

    pub(crate) fn billing_marker_value(&self) -> String {
        let answers = self.to_json();
        BILLING_PORTAL_FIELDS
            .iter()
            .map(|field| answers[*field].to_string())
            .collect::<Vec<_>>()
            .join("|")
    }

    pub(crate) fn payment_route_marker_value(&self) -> String {
        let answers = self.to_json();
        BILLING_PORTAL_FIELDS[SECTION_SEVEN_FIELDS..]
            .iter()
            .map(|field| answers[*field].to_string())
            .collect::<Vec<_>>()
            .join("|")
    }
}

pub(crate) fn portal_billing_payload(
    declaration: Option<&Declaration>,
    payment_route_by: PaymentRouteBy,
    account_holder_suggestion: Option<&str>,
) -> Value {
    declaration
        .cloned()
        .unwrap_or_default()
        .billing_portal_json(payment_route_by, account_holder_suggestion)
}

pub(crate) fn apply_billing_patch(
    current: &Declaration,
    patch: &PortalBillingPatch,
) -> Result<Declaration, PortalBillingError> {
    let invalid = |field: &str, message: &'static str| PortalBillingError::Invalid {
        field: field.to_string(),
        message,
    };
    let short = |value: &Option<String>, field: &str, max: usize| {
        billing_text(value.as_deref(), max).map_err(|message| invalid(field, message))
    };
    let country = |value: &Option<String>, field: &str| {
        normalize_country_code(value.as_deref())
            .map_err(|_| invalid(field, "Use an ISO 3166-1 alpha-2 country code"))
    };
    let mut next = current.clone();
    if let Some(value) = &patch.payment_method {
        next.payment_method = billing_choice(value.as_deref(), PAYMENT_METHODS)
            .map_err(|message| invalid("payment_method", message))?;
    }
    if let Some(value) = &patch.payment_method_details {
        next.payment_method_details = short(value, "payment_method_details", SHORT_TEXT_MAX)?;
    }
    if let Some(value) = &patch.account_country {
        next.account_country = country(value, "account_country")?;
    }
    if let Some(value) = &patch.account_holder {
        next.account_holder = short(value, "account_holder", SHORT_TEXT_MAX)?;
    }
    if let Some(value) = &patch.bank_name {
        next.bank_name = short(value, "bank_name", SHORT_TEXT_MAX)?;
    }
    if let Some(value) = patch.via_third_party {
        next.via_third_party = value;
    }
    if let Some(value) = &patch.via_third_party_details {
        next.via_third_party_details = billing_long_text(value.as_deref(), LONG_TEXT_MAX)
            .map_err(|message| invalid("via_third_party_details", message))?;
    }
    next.clear_dependent_billing();
    Ok(next)
}

pub(super) fn changed_billing_fields(
    before: &Declaration,
    after: &Declaration,
) -> Vec<&'static str> {
    let (before, after) = (before.to_json(), after.to_json());
    BILLING_PORTAL_FIELDS
        .iter()
        .copied()
        .chain(["invoice_vat_id", "invoice_tax_number"])
        .filter(|field| before[*field] != after[*field])
        .collect()
}

pub(crate) async fn save_billing_from_portal(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
    access_kind: &str,
    patch: &PortalBillingPatch,
    payment_route_by: PaymentRouteBy,
) -> Result<Option<Declaration>, PortalBillingError> {
    let Some(previous) = load_declaration(conn, lead_id).await? else {
        return Err(PortalBillingError::NotDeclared);
    };
    if !payment_route_by.asks() && patch.touches_payment_route() {
        return Err(PortalBillingError::RouteByPayer);
    }
    let next = apply_billing_patch(&previous, patch)?;
    let changed = changed_billing_fields(&previous, &next);
    if changed.is_empty() {
        return Ok(None);
    }
    store_declaration(conn, lead_id, &next, Some(actor), false).await?;
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            "lead_portal_update_billing",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({ "fields": changed, "access_kind": access_kind }),
        ),
    )
    .await?;
    Ok(Some(next))
}

pub(crate) fn portal_missing_billing(
    declaration: Option<&Declaration>,
    payment_route_by: PaymentRouteBy,
) -> Vec<&'static str> {
    let empty = Declaration::default();
    let declaration = declaration.unwrap_or(&empty);
    let mut missing = Vec::new();
    if !payment_route_by.asks() {
        return missing;
    }
    match declaration.payment_method.as_deref() {
        None | Some(PAYMENT_METHOD_CRYPTO | PAYMENT_METHOD_OTHER) => {
            missing.push("payment_method");
        }
        Some(method @ (PAYMENT_METHOD_BANK_TRANSFER | PAYMENT_METHOD_CARD)) => {
            if declaration.account_country.is_none() {
                missing.push("account_country");
            }
            if blank(&declaration.account_holder) {
                missing.push("account_holder");
            }
            if method == PAYMENT_METHOD_BANK_TRANSFER && blank(&declaration.bank_name) {
                missing.push("bank_name");
            }
        }
        Some(_) => {}
    }
    match declaration.via_third_party {
        None => missing.push("via_third_party"),
        Some(true) if blank(&declaration.via_third_party_details) => {
            missing.push("via_third_party_details");
        }
        Some(_) => {}
    }
    missing
}

#[derive(Debug)]
pub(crate) enum PortalFundsError {
    Invalid {
        field: &'static str,
        message: &'static str,
    },
    NotDeclared,
    NotSelf,
    NotThirdParty,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for PortalFundsError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PortalFundsPatch {
    pub funds_source: Option<Option<String>>,
    pub funds_description: Option<Option<String>>,
    pub payer_funds_source: Option<Option<String>>,
    pub payer_funds_description: Option<Option<String>>,
}

impl PortalFundsPatch {
    pub(crate) fn is_empty(&self) -> bool {
        self.funds_source.is_none()
            && self.funds_description.is_none()
            && self.payer_funds_source.is_none()
            && self.payer_funds_description.is_none()
    }

    pub(super) fn touches_own_funds(&self) -> bool {
        self.funds_source.is_some() || self.funds_description.is_some()
    }

    pub(super) fn touches_payer_funds(&self) -> bool {
        self.payer_funds_source.is_some() || self.payer_funds_description.is_some()
    }
}

pub(super) fn stated_source(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<String>, PortalFundsError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) if STATED_FUNDS_SOURCES.contains(&value) => Ok(Some(value.to_string())),
        Some(_) => Err(PortalFundsError::Invalid {
            field,
            message: "Not one of the sources of funds",
        }),
    }
}

pub(crate) fn apply_funds_patch(
    current: &Declaration,
    patch: &PortalFundsPatch,
) -> Result<Declaration, PortalFundsError> {
    if patch.touches_own_funds() && current.payer_kind != PAYER_KIND_SELF {
        return Err(PortalFundsError::NotSelf);
    }
    if patch.touches_payer_funds() && !current.is_third_party() {
        return Err(PortalFundsError::NotThirdParty);
    }
    let long_text = |value: &Option<String>, field: &'static str| {
        billing_long_text(value.as_deref(), LONG_TEXT_MAX)
            .map_err(|message| PortalFundsError::Invalid { field, message })
    };
    let mut next = current.clone();
    if let Some(value) = &patch.funds_source {
        next.self_funds_source = stated_source(value.as_deref(), "funds_source")?;
    }
    if let Some(value) = &patch.funds_description {
        next.self_funds_description = long_text(value, "funds_description")?;
    }
    if let Some(value) = &patch.payer_funds_source {
        next.payer_funds_source_stated = stated_source(value.as_deref(), "payer_funds_source")?;
    }
    if let Some(value) = &patch.payer_funds_description {
        next.payer_funds_description_stated = long_text(value, "payer_funds_description")?;
    }
    if next.self_funds_source.is_none() && next.self_funds_description.is_none() {
        next.self_funds_entered_by = None;
    } else if next.self_funds_source != current.self_funds_source
        || next.self_funds_description != current.self_funds_description
    {
        next.self_funds_entered_by = Some(crate::routes::lead_funds::ENTERED_BY_LEAD.to_string());
    }
    Ok(next)
}

pub(crate) fn changed_funds_fields(before: &Declaration, after: &Declaration) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if before.self_funds_source != after.self_funds_source {
        changed.push("funds_source");
    }
    if before.self_funds_description != after.self_funds_description {
        changed.push("funds_description");
    }
    if before.payer_funds_source_stated != after.payer_funds_source_stated {
        changed.push("payer_funds_source");
    }
    if before.payer_funds_description_stated != after.payer_funds_description_stated {
        changed.push("payer_funds_description");
    }
    changed
}

impl Declaration {
    #[cfg(test)]
    pub(crate) fn funds_marker_value(&self) -> String {
        json!([
            self.self_funds_source,
            self.self_funds_description,
            self.payer_funds_source_stated,
            self.payer_funds_description_stated,
        ])
        .to_string()
    }
}

pub(crate) async fn save_funds_from_portal(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
    patch: &PortalFundsPatch,
) -> Result<Option<(Declaration, Vec<&'static str>)>, PortalFundsError> {
    let Some(previous) = load_declaration(conn, lead_id).await? else {
        return Err(PortalFundsError::NotDeclared);
    };
    let next = apply_funds_patch(&previous, patch)?;
    let changed = changed_funds_fields(&previous, &next);
    if changed.is_empty() {
        return Ok(None);
    }
    store_declaration(conn, lead_id, &next, Some(actor), false).await?;
    Ok(Some((next, changed)))
}
