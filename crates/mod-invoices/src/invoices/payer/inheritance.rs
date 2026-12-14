use super::*;

#[derive(Clone, Debug, Default)]
pub struct InheritedPayer {
    pub record: PayerRecord,
    pub source: &'static str,
    pub minor_without_payer: bool,
}

pub async fn inherited_invoice_payer<D: PayerLeadDeps>(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    patient_id: Uuid,
    deps: &D,
) -> Result<InheritedPayer, sqlx::Error> {
    inherit(conn, order_id, patient_id, true, deps).await
}

pub async fn inherited_cost_bearer<D: PayerLeadDeps>(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    patient_id: Uuid,
    deps: &D,
) -> Result<InheritedPayer, sqlx::Error> {
    inherit(conn, order_id, patient_id, false, deps).await
}

struct DeclaredRecipient {
    synced_records: Vec<PayerRecord>,
    synced_parent: Option<PayerRecord>,
    record: Option<PayerRecord>,
    source: &'static str,
}

async fn inherit<D: PayerLeadDeps>(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    patient_id: Uuid,
    recipient: bool,
    deps: &D,
) -> Result<InheritedPayer, sqlx::Error> {
    let snapshot = deps
        .load_declared_payer_snapshot(conn, patient_id, recipient)
        .await?;
    let declared = match snapshot {
        Some(snapshot) => {
            let invoice_to = snapshot.invoice_to.as_deref();
            let other = recipient && invoice_to == Some(INVOICE_TO_OTHER);
            let to_self = recipient && invoice_to == Some(INVOICE_TO_SELF);
            let address = other.then_some(snapshot.invoice_address_record).flatten();
            let synced_records = if to_self || other {
                [
                    snapshot.order_payer_record_with_legal_form.clone(),
                    snapshot.order_payer_record_without_legal_form,
                ]
                .into_iter()
                .flatten()
                .collect()
            } else {
                Vec::new()
            };
            let (record, source) = if let Some(address) = address {
                (Some(address), "invoice_address")
            } else if to_self || other {
                (None, "payer_declaration")
            } else {
                (
                    snapshot.order_payer_record_with_legal_form,
                    "payer_declaration",
                )
            };
            DeclaredRecipient {
                synced_records,
                synced_parent: snapshot.synced_parent_record,
                record,
                source,
            }
        }
        None => DeclaredRecipient {
            synced_records: Vec::new(),
            synced_parent: None,
            record: None,
            source: "payer_declaration",
        },
    };

    if let Some(order_id) = order_id {
        let sql = format!(
            "SELECT {}, {} FROM orders o LEFT JOIN orders h ON h.id = o.head_order_id WHERE o.id = $1",
            payer_columns("o", "own_"),
            payer_columns("h", "head_"),
        );
        if let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(order_id)
            .fetch_optional(&mut *conn)
            .await?
        {
            for (prefix, source) in [("head_", "head_order"), ("own_", "order")] {
                let record = PayerRecord::from_row(&row, prefix);
                if !record.is_set() {
                    continue;
                }
                if declared.synced_records.iter().any(|written| {
                    PayerRecord {
                        notes: record.notes.clone(),
                        ..written.clone()
                    }
                    .same_apart_from_organisation_box(&record)
                }) {
                    continue;
                }
                if declared.synced_parent.as_ref().is_some_and(|written| {
                    PayerRecord {
                        notes: record.notes.clone(),
                        ..written.clone()
                    }
                    .same_apart_from_organisation_box(&record)
                }) {
                    continue;
                }
                let record = adapt_payer_to_patient(conn, record, patient_id).await?;
                let record = party_relation_of_contact(conn, record, patient_id, order_id).await?;
                if record.is_set() {
                    return Ok(InheritedPayer {
                        record,
                        source,
                        minor_without_payer: false,
                    });
                }
            }
        }
    }

    let party = contracting_party::resolve(
        conn,
        patient_id,
        order_id,
        None,
        gmed_doc_engine::app_time::today(),
    )
    .await?;
    let default_relation = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM patient_relations WHERE patient_id = $1 AND is_default_payer",
    )
    .bind(patient_id)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(relation_id) = default_relation {
        let is_party = party.kind == PartyKind::LegalRepresentatives
            && party
                .representatives
                .iter()
                .any(|representative| representative.relation_id == relation_id);
        return Ok(InheritedPayer {
            record: PayerRecord {
                payer_patient_relation_id: Some(relation_id),
                payer_role: is_party.then(|| PAYER_ROLE_CONTRACTING_PARTY.to_string()),
                ..PayerRecord::default()
            },
            source: "default_payer",
            minor_without_payer: false,
        });
    }
    if let Some(record) = declared.record {
        return Ok(InheritedPayer {
            record,
            source: declared.source,
            minor_without_payer: false,
        });
    }
    if party.kind == PartyKind::LegalRepresentatives
        && let Some(representative) = party.billing_representative()
    {
        return Ok(InheritedPayer {
            record: PayerRecord {
                payer_patient_relation_id: Some(representative.relation_id),
                payer_role: Some(PAYER_ROLE_CONTRACTING_PARTY.to_string()),
                ..PayerRecord::default()
            },
            source: "contracting_party",
            minor_without_payer: false,
        });
    }
    Ok(InheritedPayer {
        record: PayerRecord::default(),
        source: "none",
        minor_without_payer: party.patient_is_minor,
    })
}

async fn party_relation_of_contact(
    conn: &mut PgConnection,
    record: PayerRecord,
    patient_id: Uuid,
    order_id: Uuid,
) -> Result<PayerRecord, sqlx::Error> {
    if record.payer_role.as_deref() != Some(PAYER_ROLE_CONTRACTING_PARTY)
        || record.payer_patient_relation_id.is_some()
        || record.payer_patient_id.is_some()
    {
        return Ok(record);
    }
    let Some(name) = record.contact_name.clone() else {
        return Ok(record);
    };
    let party = contracting_party::resolve(
        conn,
        patient_id,
        Some(order_id),
        None,
        gmed_doc_engine::app_time::today(),
    )
    .await?;
    if party.kind != PartyKind::LegalRepresentatives {
        return Ok(record);
    }
    Ok(
        match party
            .representatives
            .iter()
            .find(|representative| same_name(&representative.name, &name))
        {
            Some(representative) => PayerRecord {
                payer_patient_relation_id: Some(representative.relation_id),
                payer_role: Some(PAYER_ROLE_CONTRACTING_PARTY.to_string()),
                notes: record.notes,
                ..PayerRecord::default()
            },
            None => record,
        },
    )
}

pub(super) enum DeclaredAddressee {
    Party,
    Named(String),
}

impl DeclaredAddressee {
    pub(super) fn of_snapshot(snapshot: &DeclaredPayerSnapshot) -> Option<Self> {
        match snapshot.invoice_to.as_deref() {
            Some(INVOICE_TO_SELF) => Some(Self::Party),
            Some(INVOICE_TO_OTHER) => snapshot
                .invoice_address_record
                .as_ref()?
                .contact_name
                .clone()
                .map(Self::Named),
            _ if snapshot.is_third_party => snapshot.payer_name.clone().map(Self::Named),
            _ => Some(Self::Party),
        }
    }
}

pub(super) fn same_name(left: &str, right: &str) -> bool {
    let normal = |value: &str| {
        value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let left = normal(left);
    !left.is_empty() && left == normal(right)
}

pub async fn add_declared_recipient_details<D: PayerLeadDeps>(
    conn: &mut PgConnection,
    recipient: &mut Value,
    patient_id: Uuid,
    order_id: Option<Uuid>,
    deps: &D,
) -> Result<(), sqlx::Error> {
    if !recipient.is_object() {
        return Ok(());
    }
    let Some(snapshot) = deps
        .load_declared_payer_snapshot(conn, patient_id, false)
        .await?
    else {
        return Ok(());
    };
    let email = normalize_optional(snapshot.invoice_email.as_deref());
    let vat_id = normalize_optional(snapshot.invoice_vat_id.as_deref());
    let tax_number = normalize_optional(snapshot.invoice_tax_number.as_deref());
    if email.is_none() && vat_id.is_none() && tax_number.is_none() {
        return Ok(());
    }
    let Some(addressee) = DeclaredAddressee::of_snapshot(&snapshot) else {
        return Ok(());
    };
    let kind = recipient
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("patient");
    let named_by_declaration = match &addressee {
        DeclaredAddressee::Party if kind == "patient" => true,
        DeclaredAddressee::Party => contracting_party::resolve(
            conn,
            patient_id,
            order_id,
            None,
            gmed_doc_engine::app_time::today(),
        )
        .await?
        .is_recipient(recipient),
        DeclaredAddressee::Named(name) => {
            kind == "contact"
                && recipient
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|recipient_name| same_name(recipient_name, name))
        }
    };
    if !named_by_declaration {
        return Ok(());
    }
    let Some(map) = recipient.as_object_mut() else {
        return Ok(());
    };
    if let Some(email) = email {
        let replace = snapshot.invoice_to.as_deref() == Some(INVOICE_TO_SELF);
        let fill = snapshot.invoice_to.as_deref() == Some(INVOICE_TO_OTHER)
            && map
                .get("email")
                .and_then(Value::as_str)
                .is_none_or(|current| current.trim().is_empty());
        if replace || fill {
            map.insert("email".into(), json!(email));
        }
    }
    for (key, value) in [("vat_id", vat_id), ("tax_number", tax_number)] {
        if let Some(value) = value {
            map.insert(key.into(), json!(value));
        }
    }
    Ok(())
}

pub fn recipient_is_named_party(recipient_name: Option<&str>, party: &ContractingParty) -> bool {
    let party_name = party.debtor_name().trim().to_lowercase();
    recipient_name
        .map(|name| name.trim().to_lowercase())
        .is_some_and(|name| !name.is_empty() && name == party_name)
}

pub async fn store_invoice_payer(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    record: &PayerRecord,
    actor_id: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let updated = sqlx::query(
        r#"UPDATE invoices
           SET payer_patient_id = $2,
               payer_patient_relation_id = $3,
               payer_contact_name = $4,
               payer_contact_email = $5,
               payer_contact_phone = $6,
               payer_contact_relationship = $7,
               payer_notes = $8,
               payer_address_street = $9,
               payer_address_zip = $10,
               payer_address_city = $11,
               payer_address_country = $12,
               payer_role = $13,
               payer_updated_by = COALESCE($14, payer_updated_by),
               payer_updated_at = CASE WHEN $14::uuid IS NULL THEN payer_updated_at ELSE now() END,
               payer_contact_is_organisation = $15,
               payer_address_supplement = $16
           WHERE id = $1"#,
    )
    .bind(invoice_id)
    .bind(record.payer_patient_id)
    .bind(record.payer_patient_relation_id)
    .bind(&record.contact_name)
    .bind(&record.contact_email)
    .bind(&record.contact_phone)
    .bind(&record.contact_relationship)
    .bind(&record.notes)
    .bind(&record.address_street)
    .bind(&record.address_zip)
    .bind(&record.address_city)
    .bind(&record.address_country)
    .bind(&record.payer_role)
    .bind(actor_id)
    .bind(record.contact_is_organisation)
    .bind(&record.address_supplement)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if record.is_set()
        && !matches!(
            record.payer_role.as_deref(),
            Some(PAYER_ROLE_INVOICE_ADDRESS | PAYER_ROLE_CONTRACTING_PARTY)
        )
    {
        hide_payer_invoice_from_minor_portal(conn, invoice_id).await?;
    }
    Ok(updated)
}

async fn hide_payer_invoice_from_minor_portal(
    conn: &mut PgConnection,
    invoice_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE invoices invoice
           SET portal_visible = false,
               pdf_visible_to_patient = false,
               hide_amounts_from_patient = true
           FROM patients patient
           WHERE invoice.id = $1
             AND patient.id = invoice.patient_id
             AND invoice.visibility_updated_at IS NULL
             AND invoice.payer_role IS DISTINCT FROM 'invoice_address'
             AND invoice.payer_role IS DISTINCT FROM 'contracting_party'
             AND patient.birth_date > ($2::date - INTERVAL '18 years')
             -- A parent or guardian who pays is no third party: the invoice
             -- addressed to them stays in the minor's portal, which they use
             -- (owner 2026-11-04 «Показувати», QA A-6).
             AND NOT EXISTS (
                 SELECT 1 FROM patient_relations relation
                 WHERE relation.patient_id = invoice.patient_id
                   AND relation.relation_type IN ('mother', 'father', 'parent', 'guardian')
                   AND (relation.id = invoice.payer_patient_relation_id
                        OR (invoice.payer_patient_id IS NOT NULL
                            AND relation.related_patient_id = invoice.payer_patient_id))
             )"#,
    )
    .bind(invoice_id)
    .bind(gmed_doc_engine::app_time::today())
    .execute(conn)
    .await
    .map(|_| ())
}
