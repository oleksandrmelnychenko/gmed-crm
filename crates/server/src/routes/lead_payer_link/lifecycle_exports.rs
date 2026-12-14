use super::*;

pub(crate) async fn link_sent_for(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer_key: &Value,
) -> Result<bool, sqlx::Error> {
    let informed_keys: Vec<Option<Value>> = sqlx::query_scalar(
        r#"SELECT k.payer_key FROM lead_payer_links k
           JOIN lead_payer_link_emails e
             ON e.link_id = k.id AND e.kind = 'invitation' AND e.status = 'sent'
           WHERE k.lead_id = $1
           UNION ALL
           SELECT s.payer_key FROM lead_payer_statements s
           WHERE s.lead_id = $1 AND s.source IN ('cabinet', 'staff', 'link')
             AND s.privacy_ack_at IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(informed_keys
        .iter()
        .flatten()
        .any(|key| lead_payer::same_payer_key(key, payer_key)))
}

pub(crate) async fn answered_by_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: Option<&Declaration>,
) -> Result<bool, sqlx::Error> {
    let Some(declaration) = declaration.filter(|declaration| declaration.is_third_party()) else {
        return Ok(false);
    };
    if declaration.identity_adopted_for_current_payer() {
        return Ok(true);
    }
    let payer_key = sqlx::query_scalar::<_, Option<Value>>(
        r#"SELECT payer_key FROM lead_payer_statements
           WHERE lead_id = $1 AND source = 'link'
             AND (submitted_at IS NOT NULL OR adopted_at IS NOT NULL)"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .flatten();
    Ok(payer_key.is_some_and(|key| lead_payer::same_payer_key(&key, &declaration.payer_key())))
}

pub(crate) async fn payer_submitted_at(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        "SELECT submitted_at FROM lead_payer_statements WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

pub(crate) async fn link_can_be_sent(state: &AppState, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    Ok(load_context(&mut conn, lead_id)
        .await?
        .is_some_and(|context| context.blocked_reason().is_none()))
}

pub(super) async fn payer_is_representative(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer: Option<&Declaration>,
) -> Result<bool, sqlx::Error> {
    let loaded = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    Ok(lead_representatives::payer_same_person(&loaded.representation, payer).is_some())
}

pub(super) async fn payer_has_cabinet_login(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer: Option<&Declaration>,
) -> Result<bool, sqlx::Error> {
    let loaded = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    Ok(
        lead_representatives::payer_same_person(&loaded.representation, payer)
            .and_then(|id| loaded.representation.find(id))
            .is_some_and(|parent| parent.has_login()),
    )
}

pub(crate) async fn revoke_for_cabinet_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let payer = lead_payer::load_declaration(conn, lead_id).await?;
    if payer_has_cabinet_login(conn, lead_id, payer.as_ref()).await? {
        revoke_active(conn, lead_id, "payer_has_cabinet_login", Some(actor)).await?;
    }
    Ok(())
}

pub(crate) async fn payer_changed_in_tx(
    conn: &mut PgConnection,
    lead_id: Uuid,
    previous: Option<&Declaration>,
    next: &mut Declaration,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let Some(previous) = previous else {
        return Ok(());
    };
    let mut payer_changed = previous.payer_kind != next.payer_kind
        || previous.payer_representative_id != next.payer_representative_id
        || (next.is_third_party() && !previous.same_payer(next));
    if payer_changed && previous.is_third_party() && next.is_representative() {
        let loaded = lead_representatives::load(conn, lead_id)
            .await?
            .unwrap_or_default();
        payer_changed =
            lead_representatives::payer_same_person(&loaded.representation, Some(previous))
                != next.payer_representative_id;
    }
    if payer_changed {
        sqlx::query("UPDATE lead_payer_declarations SET organisation_legal_form = NULL, organisation_register_number = NULL, organisation_contact_name = NULL WHERE lead_id = $1")
            .bind(lead_id).execute(&mut *conn).await?;
        let cleared = sqlx::query(
            r#"UPDATE leads
               SET wizard_state = wizard_state #- '{aml_enhanced_due_diligence,pepReviews,payer}'
               WHERE id = $1
                 AND wizard_state #> '{aml_enhanced_due_diligence,pepReviews,payer}' IS NOT NULL"#,
        )
        .bind(lead_id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if cleared > 0 {
            audit::write_in_transaction(
                conn,
                &audit::domain_event(
                    "lead_pep_review_changed",
                    actor,
                    "lead",
                    Some(lead_id),
                    json!({
                        "lead_id": lead_id,
                        "subject": crate::services::pep_review::SUBJECT_PAYER,
                        "pep_status_checked": false,
                        "is_pep": false,
                        "reason": "payer_changed",
                    }),
                ),
            )
            .await?;
        }
        revoke_active(conn, lead_id, "payer_changed", actor).await?;
        return reset_statement(conn, lead_id, previous, "payer_changed", actor, &[]).await;
    }
    if !next.is_third_party() {
        revoke_active(conn, lead_id, "payer_changed", actor).await?;
    }
    if previous.contact_consent_at.is_some() && next.contact_consent_at.is_none() {
        revoke_active(conn, lead_id, "consent_withdrawn", actor).await?;
    }
    let previous_email = normalized_email(previous.email.as_deref());
    if !next.is_third_party()
        || previous_email.is_none()
        || previous_email == normalized_email(next.email.as_deref())
    {
        return Ok(());
    }
    revoke_active(conn, lead_id, "email_changed", actor).await?;
    let representation = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    let route_by = intake::payment_route_by(Some(&*next), &representation.representation, None);
    if route_by != PaymentRouteBy::Payer {
        return Ok(());
    }
    let route_cleared = next.take_payment_route();
    if !route_cleared.is_empty() {
        sqlx::query(
            r#"UPDATE lead_payer_declarations
               SET payment_method = NULL, payment_method_details = NULL,
                   account_country = NULL, account_holder = NULL, bank_name = NULL,
                   via_third_party = NULL, via_third_party_details = NULL, via_third_party_kind = NULL,
                   updated_at = now()
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .execute(&mut *conn)
        .await?;
    }
    reset_statement(
        conn,
        lead_id,
        previous,
        "email_changed",
        actor,
        &route_cleared,
    )
    .await
}

pub(crate) async fn payer_has_records(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (SELECT 1 FROM lead_payer_links k
                          WHERE k.lead_id = $1 AND k.revoked_at IS NULL)
               OR EXISTS (SELECT 1 FROM lead_payer_statements s
                          WHERE s.lead_id = $1
                            AND (s.submitted_at IS NOT NULL OR s.adopted_at IS NOT NULL))
               OR EXISTS (SELECT 1 FROM lead_portal_uploads u
                          WHERE u.lead_id = $1
                            AND u.kind IN ('payer_identity', 'payer_funds_proof')
                            AND u.withdrawn_at IS NULL)
               OR EXISTS (SELECT 1 FROM documents d
                          WHERE (d.lead_id = $1
                                 OR d.order_id IN (SELECT o.id FROM orders o
                                                   WHERE o.source_lead_id = $1))
                            AND d.status = 'active'
                            AND d.signed_at IS NULL
                            AND ((d.generated_template_id LIKE 'gwg_%'
                                  AND d.generated_bindings -> 'gwg_identification' ->> 'subject' = 'payer')
                                 OR d.generated_template_id IN ('cost_coverage_declaration',
                                                                'patient_payer_statement',
                                                                'payer_cost_estimate',
                                                                'payer_self_disclosure')))"#,
    )
    .bind(lead_id)
    .fetch_one(&mut *conn)
    .await
}

pub(crate) async fn names_another_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
    previous: &Declaration,
    next: &Declaration,
) -> Result<bool, sqlx::Error> {
    let changed = previous.payer_kind != next.payer_kind
        || previous.payer_representative_id != next.payer_representative_id
        || (next.is_third_party() && !previous.same_payer(next));
    if changed && previous.is_third_party() && next.is_representative() {
        let loaded = lead_representatives::load(&mut *conn, lead_id)
            .await?
            .unwrap_or_default();
        return Ok(
            lead_representatives::payer_same_person(&loaded.representation, Some(previous))
                != next.payer_representative_id,
        );
    }
    Ok(changed)
}

pub(super) async fn reset_statement(
    conn: &mut PgConnection,
    lead_id: Uuid,
    previous: &Declaration,
    reason: &str,
    actor: Option<Uuid>,
    payment_route_cleared: &[&'static str],
) -> Result<(), sqlx::Error> {
    let superseded = sent_statement_snapshot(conn, lead_id, previous).await?;
    let cleared: Option<bool> = sqlx::query_scalar(
        r#"UPDATE lead_payer_statements
               SET answered_by_user = NULL, link_id = NULL, payer_key = NULL,
                   privacy_ack_at = NULL, privacy_text_version = NULL, privacy_language = NULL,
                   privacy_ip = NULL, contact_channels = '{}', confirmed_email = NULL,
                   email_confirmed_at = NULL, salutation = NULL, first_name = NULL,
                   last_name = NULL, former_names = NULL, date_of_birth = NULL,
                   birth_place = NULL, birth_country = NULL, citizenships = '{}',
                   address_supplement = NULL, street = NULL, city = NULL, zip = NULL, country = NULL,
                   habitual_residence_country = NULL, phone = NULL, language = NULL,
                   id_document_type = NULL, id_document_number = NULL,
                   id_issuing_authority = NULL, id_issuing_country = NULL,
                   id_issued_on = NULL, id_valid_until = NULL, organisation_name = NULL,
                   register_court = NULL, register_number = NULL,
                   representative_first_name = NULL, representative_last_name = NULL,
                   representative_role = NULL, representative_citizenships = '{}',
                   beneficial_owners = '[]'::jsonb,
                   beneficial_owners_none = NULL, relationship_kind = NULL,
                   relationship = NULL, occupation = NULL, industry = NULL,
                   funds_sources = '{}', funds_description = NULL, pep_self = NULL,
                   pep_self_details = NULL, pep_related = NULL, pep_related_details = NULL,
                   high_risk_country = NULL, high_risk_country_code = NULL,
                   sanctions_links = NULL, sanctions_links_details = NULL,
                   legal_form = NULL, vat_id = NULL, payment_reason = NULL,
                   cleared_defaults = '{}',
                   declared_correct_at = NULL, submitted_at = NULL, adopted_at = NULL,
                   payment_route_marker = NULL, updated_at = now()
               WHERE lead_id = $1
               RETURNING true"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    let archived_copies: Vec<(Uuid, String)> = if matches!(
        reason,
        "payer_changed" | "email_changed"
    ) {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
                r#"UPDATE documents d
               SET status = 'archived',
                   auto_name = CASE WHEN d.auto_name LIKE '{PREVIOUS_PAYER_PREFIX}%' THEN d.auto_name
                                    ELSE '{PREVIOUS_PAYER_PREFIX}' || d.auto_name END,
                   notes = concat_ws(E'\n', NULLIF(d.notes, ''),
                       'Archiviert: Zahler oder E-Mail-Adresse des Zahlers geändert (' || to_char(now() AT TIME ZONE 'Europe/Berlin', 'DD.MM.YYYY') || ')'),
                   updated_at = now()
               FROM lead_portal_uploads u
               WHERE u.document_id = d.id
                 AND u.lead_id = $1
                 AND u.kind IN ('payer_identity', 'payer_funds_proof')
                 AND u.withdrawn_at IS NULL
                 AND d.lead_id = $1
               RETURNING d.id, u.kind"#
            )))
            .bind(lead_id)
            .fetch_all(&mut *conn)
            .await?
    } else {
        Vec::new()
    };
    if matches!(reason, "payer_changed" | "email_changed") {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"UPDATE documents d
               SET status = 'archived',
                   auto_name = '{PREVIOUS_PAYER_PREFIX}' || d.auto_name,
                   updated_at = now()
               WHERE (d.lead_id = $1
                      OR d.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = $1))
                 AND d.status = 'active'
                 AND d.signed_at IS NULL
                 AND NOT EXISTS (SELECT 1 FROM documents n WHERE n.replaces_document_id = d.id)
                 AND ((d.generated_template_id LIKE 'gwg_%'
                       AND d.generated_bindings -> 'gwg_identification' ->> 'subject' = 'payer')
                      OR d.generated_template_id IN ('cost_coverage_declaration',
                                                     'patient_payer_statement',
                                                     'payer_cost_estimate',
                                                     'payer_self_disclosure'))"#
        )))
        .bind(lead_id)
        .execute(&mut *conn)
        .await?;
    }
    let archived: Vec<Uuid> = archived_copies.iter().map(|(id, _)| *id).collect();
    let archived_statement: Option<Uuid> = match superseded {
        Some(snapshot) if matches!(reason, "payer_changed" | "email_changed") => {
            let document_id = archived_copies
                .iter()
                .find(|(_, kind)| kind == "payer_identity")
                .or_else(|| archived_copies.first())
                .map(|(id, _)| *id);
            Some(
                sqlx::query_scalar(
                    r#"INSERT INTO lead_payer_statement_archive
                       (lead_id, source, payer_kind, payer_type, payer_name, submitted_at,
                        archived_reason, archived_by, document_id, statement)
                       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                       RETURNING id"#,
                )
                .bind(lead_id)
                .bind(&snapshot.source)
                .bind(&snapshot.payer_kind)
                .bind(&snapshot.payer_type)
                .bind(&snapshot.payer_name)
                .bind(snapshot.submitted_at)
                .bind(reason)
                .bind(actor)
                .bind(document_id)
                .bind(&snapshot.statement)
                .fetch_one(&mut *conn)
                .await?,
            )
        }
        _ => None,
    };
    let withdrawn = sqlx::query(
        r#"UPDATE lead_portal_uploads SET withdrawn_at = now()
               WHERE lead_id = $1
                 AND kind IN ('payer_identity', 'payer_funds_proof')
                 AND withdrawn_at IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if cleared.is_some() || withdrawn > 0 || !payment_route_cleared.is_empty() {
        audit::write_in_transaction(
            conn,
            &audit::domain_event(
                "payer_questionnaire_reset",
                actor,
                "lead",
                Some(lead_id),
                json!({
                    "reason": reason,
                    "withdrawn_uploads": withdrawn,
                    "archived_previous_payer_documents": archived,
                    "archived_statement": archived_statement,
                    "payment_route_cleared": payment_route_cleared,
                }),
            ),
        )
        .await?;
    }
    Ok(())
}

pub(super) struct SentStatementSnapshot {
    pub(super) source: String,
    pub(super) payer_kind: String,
    pub(super) payer_type: String,
    pub(super) payer_name: Option<String>,
    pub(super) submitted_at: DateTime<Utc>,
    pub(super) statement: Value,
}

pub(super) async fn sent_statement_snapshot(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
) -> Result<Option<SentStatementSnapshot>, sqlx::Error> {
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT source, {STATEMENT_COLUMNS} FROM lead_payer_statements \
         WHERE lead_id = $1 AND submitted_at IS NOT NULL"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let statement = Statement::from_row(&row);
    let Some(submitted_at) = statement.submitted_at else {
        return Ok(None);
    };
    let organisation = declaration.is_organisation();
    let payer_type = declaration
        .payer_type
        .clone()
        .unwrap_or_else(|| lead_payer::PAYER_TYPE_PERSON.to_string());
    let payer_name = statement
        .answers
        .display_name(organisation)
        .or_else(|| declaration.payer_name());
    let source: String = row.try_get("source").unwrap_or_else(|_| "link".to_string());
    let snapshot = json!({
        "source": source,
        "payer_type": payer_type,
        "email": statement.confirmed_email,
        "email_confirmed_at": statement.email_confirmed_at,
        "privacy": {
            "acknowledged_at": statement.privacy_ack_at,
            "text_version": statement.privacy_text_version,
            "contact_channels": statement.contact_channels,
        },
        "answers": statement.answers.to_json(organisation),
        "declared_correct_at": statement.declared_correct_at,
        "submitted_at": submitted_at,
        "adopted_at": statement.adopted_at,
    });
    Ok(Some(SentStatementSnapshot {
        source,
        payer_kind: declaration.payer_kind.clone(),
        payer_type,
        payer_name,
        submitted_at,
        statement: snapshot,
    }))
}

pub(super) async fn previous_questionnaires(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT id, payer_kind, payer_type, payer_name, submitted_at, archived_at,
                  archived_reason, document_id
           FROM lead_payer_statement_archive
           WHERE lead_id = $1
           ORDER BY archived_at DESC, id DESC"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            json!({
                "statement_id": row.try_get::<Uuid, _>("id").ok(),
                "payer_name": row.try_get::<Option<String>, _>("payer_name").ok().flatten(),
                "payer_kind": row.try_get::<String, _>("payer_kind").ok(),
                "payer_type": row.try_get::<String, _>("payer_type").ok(),
                "submitted_at": row.try_get::<DateTime<Utc>, _>("submitted_at").ok(),
                "archived_at": row.try_get::<DateTime<Utc>, _>("archived_at").ok(),
                "archived_reason": row.try_get::<String, _>("archived_reason").ok(),
                "document_id": row.try_get::<Option<Uuid>, _>("document_id").ok().flatten(),
            })
        })
        .collect())
}

pub(crate) async fn revoke_for_conversion(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    revoke_active(conn, lead_id, "lead_converted", Some(actor))
        .await
        .map(|_| ())
}

pub(crate) async fn revoke_for_archive(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    revoke_active(conn, lead_id, "staff_revoked", Some(actor))
        .await
        .map(|_| ())
}

pub(crate) async fn purge_in_tx(conn: &mut PgConnection, lead_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"DELETE FROM lead_payer_signature_packages payer_package
           USING leads lead
           WHERE payer_package.lead_id = $1
             AND lead.id = payer_package.lead_id
             AND lead.converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        r#"DELETE FROM lead_payer_statements payer_statement
           USING leads lead
           WHERE payer_statement.lead_id = $1
             AND lead.id = payer_statement.lead_id
             AND lead.converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        r#"DELETE FROM lead_payer_statement_archive archived_statement
           USING leads lead
           WHERE archived_statement.lead_id = $1
             AND lead.id = archived_statement.lead_id
             AND lead.converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        r#"DELETE FROM lead_payer_links payer_link
           USING leads lead
           WHERE payer_link.lead_id = $1
             AND lead.id = payer_link.lead_id
             AND lead.converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[allow(dead_code)]
pub(crate) struct SubmittedPayer {
    pub email: Option<String>,
    pub submitted_at: DateTime<Utc>,
    pub source: String,
    pub link_id: Option<Uuid>,
}

pub(crate) async fn submitted_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<SubmittedPayer>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT confirmed_email, submitted_at, source, link_id
           FROM lead_payer_statements
           WHERE lead_id = $1 AND submitted_at IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.and_then(|row| {
        Some(SubmittedPayer {
            email: row
                .try_get::<Option<String>, _>("confirmed_email")
                .ok()
                .flatten(),
            submitted_at: row.try_get("submitted_at").ok()?,
            source: row.try_get("source").ok()?,
            link_id: row.try_get::<Option<Uuid>, _>("link_id").ok().flatten(),
        })
    }))
}

pub(crate) struct PackageSubject {
    pub mode: &'static str,
    pub submitted_at: Option<DateTime<Utc>>,
    pub confirmed_email: Option<String>,
    pub signer_first_name: Option<String>,
    pub signer_last_name: Option<String>,
    pub acting_for: Option<String>,
    pub signer_role: Option<String>,
    pub language: Option<String>,
    pub paper: bool,
}

pub(crate) async fn package_subject(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<PackageSubject>, sqlx::Error> {
    let Some(context) = load_context(conn, lead_id).await? else {
        return Ok(None);
    };
    let Some(mode) = context.mode() else {
        return Ok(None);
    };
    let built = questionnaire(
        &context,
        Viewer::Staff,
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    let answers = &built.answers;
    let (first_name, last_name, acting_for, role) = if built.organisation {
        (
            answers.representative_first_name.clone(),
            answers.representative_last_name.clone(),
            answers.display_name(true).or_else(|| {
                context
                    .declaration
                    .as_ref()
                    .and_then(|declaration| declaration.organisation_name.clone())
            }),
            answers.representative_role.clone(),
        )
    } else {
        (
            answers.first_name.clone(),
            answers.last_name.clone(),
            None,
            None,
        )
    };
    let statement = context.statement.as_ref();
    Ok(Some(PackageSubject {
        mode: mode.as_str(),
        submitted_at: statement.and_then(|statement| statement.submitted_at),
        confirmed_email: statement
            .and_then(|statement| normalized_email(statement.confirmed_email.as_deref())),
        signer_first_name: first_name,
        signer_last_name: last_name,
        acting_for,
        signer_role: role,
        language: answers.language.clone(),
        paper: statement.is_some_and(Statement::by_staff),
    }))
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PayerOwnerLine {
    pub name: String,
    pub date_of_birth: Option<NaiveDate>,
    pub birth_place: Option<String>,
    pub citizenships: Vec<String>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub share_percent: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PayerSelfDisclosure {
    pub mode: &'static str,
    pub organisation: bool,
    pub payer_type: String,
    pub submitted_at: DateTime<Utc>,
    pub confirmed_email: Option<String>,
    pub salutation: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub former_names: Option<String>,
    pub date_of_birth: Option<NaiveDate>,
    pub birth_place: Option<String>,
    pub birth_country: Option<String>,
    pub citizenships: Vec<String>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub habitual_residence_country: Option<String>,
    pub phone: Option<String>,
    pub occupation: Option<String>,
    pub organisation_name: Option<String>,
    pub legal_form: Option<String>,
    pub vat_id: Option<String>,
    pub payment_reason: Option<String>,
    pub register_court: Option<String>,
    pub register_number: Option<String>,
    pub industry: Option<String>,
    pub representative_first_name: Option<String>,
    pub representative_last_name: Option<String>,
    pub representative_role: Option<String>,
    pub representative_citizenships: Vec<String>,
    pub id_document_type: Option<String>,
    pub id_document_number: Option<String>,
    pub id_issuing_authority: Option<String>,
    pub id_issuing_country: Option<String>,
    pub id_issued_on: Option<NaiveDate>,
    pub id_valid_until: Option<NaiveDate>,
    pub id_copy_on_file: bool,
    pub register_extract_on_file: bool,
    pub beneficial_owners: Vec<PayerOwnerLine>,
    pub beneficial_owners_none: Option<bool>,
    pub relationship_kind: Option<String>,
    pub relationship: Option<String>,
    pub funds_sources: Vec<String>,
    pub funds_description: Option<String>,
    pub funds_proof_on_file: bool,
    pub payment_route: Declaration,
    pub pep_self: Option<bool>,
    pub pep_self_details: Option<String>,
    pub pep_related: Option<bool>,
    pub pep_related_details: Option<String>,
    pub high_risk_country: Option<bool>,
    pub high_risk_country_code: Option<String>,
    pub sanctions_links: Option<bool>,
    pub sanctions_links_details: Option<String>,
    pub privacy_ack_at: Option<DateTime<Utc>>,
    pub privacy_text_version: Option<String>,
    pub contact_channels: Vec<String>,
    pub paper: bool,
}

pub(crate) async fn self_disclosure(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<PayerSelfDisclosure>, sqlx::Error> {
    let Some(context) = load_context(conn, lead_id).await? else {
        return Ok(None);
    };
    let (Some(mode), Some(submitted_at)) = (context.mode(), context.submitted_at()) else {
        return Ok(None);
    };
    Ok(Some(disclosure_of(&context, mode, submitted_at, false)))
}

pub(crate) async fn paper_self_disclosure(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<PayerSelfDisclosure>, sqlx::Error> {
    let Some(context) = load_context(conn, lead_id).await? else {
        return Ok(None);
    };
    if context.mode() != Some(Mode::Link) || context.paying_parent().is_some() {
        return Ok(None);
    }
    Ok(Some(match context.submitted_at() {
        Some(submitted_at) => disclosure_of(&context, Mode::Link, submitted_at, false),
        None => disclosure_of(&context, Mode::Link, Utc::now(), true),
    }))
}

pub(super) fn disclosure_of(
    context: &LeadContext,
    mode: Mode,
    submitted_at: DateTime<Utc>,
    paper: bool,
) -> PayerSelfDisclosure {
    let built = questionnaire(
        context,
        Viewer::Staff,
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    let answers = built.answers.clone();
    let statement = &built.statement;
    let owner = |owner: &Owner| PayerOwnerLine {
        name: format!("{} {}", owner.first_name.trim(), owner.last_name.trim())
            .trim()
            .to_string(),
        date_of_birth: owner.date_of_birth,
        birth_place: owner.birth_place.clone(),
        citizenships: owner.citizenships.clone(),
        address_supplement: owner.address_supplement.clone(),
        street: owner.street.clone(),
        zip: owner.zip.clone(),
        city: owner.city.clone(),
        country: owner.country.clone(),
        share_percent: cents_text(owner.share_cents),
    };
    PayerSelfDisclosure {
        mode: if statement.by_staff() && !paper {
            SOURCE_STAFF
        } else {
            mode.as_str()
        },
        organisation: built.organisation,
        payer_type: built.payer_type.clone(),
        submitted_at,
        confirmed_email: statement.confirmed_email.clone().or_else(|| {
            context
                .declaration
                .as_ref()
                .and_then(|declaration| normalized_email(declaration.email.as_deref()))
        }),
        beneficial_owners: answers.beneficial_owners.iter().map(owner).collect(),
        funds_sources: answers
            .funds_sources
            .iter()
            .map(|source| funds_source_label(source).to_string())
            .collect(),
        id_copy_on_file: !built.identity_documents.is_empty(),
        register_extract_on_file: context.register_extract_on_file,
        funds_proof_on_file: !built.funds_proof_documents.is_empty(),
        payment_route: built.route.clone(),
        privacy_ack_at: statement.privacy_ack_at,
        privacy_text_version: statement.privacy_text_version.clone(),
        contact_channels: statement.contact_channels.clone(),
        salutation: answers.salutation,
        first_name: answers.first_name,
        last_name: answers.last_name,
        former_names: answers.former_names,
        date_of_birth: answers.date_of_birth,
        birth_place: answers.birth_place,
        birth_country: answers.birth_country,
        citizenships: answers.citizenships,
        address_supplement: answers.address_supplement,
        street: answers.street,
        zip: answers.zip,
        city: answers.city,
        country: answers.country,
        habitual_residence_country: answers.habitual_residence_country,
        phone: answers.phone,
        occupation: answers.occupation,
        organisation_name: answers.organisation_name,
        legal_form: answers.legal_form,
        vat_id: answers.vat_id,
        payment_reason: answers.payment_reason,
        register_court: answers.register_court,
        register_number: answers.register_number,
        industry: answers.industry,
        representative_first_name: answers.representative_first_name,
        representative_last_name: answers.representative_last_name,
        representative_role: answers.representative_role,
        representative_citizenships: answers.representative_citizenships,
        id_document_type: answers.id_document_type,
        id_document_number: answers.id_document_number,
        id_issuing_authority: answers.id_issuing_authority,
        id_issuing_country: answers.id_issuing_country,
        id_issued_on: answers.id_issued_on,
        id_valid_until: answers.id_valid_until,
        beneficial_owners_none: answers.beneficial_owners_none,
        relationship_kind: answers.relationship_kind,
        relationship: answers.relationship,
        funds_description: answers.funds_description,
        pep_self: answers.pep_self,
        pep_self_details: answers.pep_self_details,
        pep_related: answers.pep_related,
        pep_related_details: answers.pep_related_details,
        high_risk_country: answers.high_risk_country,
        high_risk_country_code: answers.high_risk_country_code,
        sanctions_links: answers.sanctions_links,
        sanctions_links_details: answers.sanctions_links_details,
        paper,
    }
}

pub(crate) async fn intake_summary(state: &AppState, lead_id: Uuid) -> Result<Value, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(context) = load_context(&mut conn, lead_id).await? else {
        return Ok(Value::Null);
    };
    let link = newest_link(&mut conn, lead_id).await?;
    let submitted = submitted_payer(&mut conn, lead_id).await?;
    let mode = context.mode();
    if mode.is_none() && link.is_none() && context.statement.is_none() {
        return Ok(Value::Null);
    }
    let now = Utc::now();
    let level = match context.statement.as_ref() {
        Some(_) => {
            let check = lead_enhanced_check::payer_form_check(&mut conn, lead_id).await?;
            Some(questionnaire(&context, Viewer::Staff, &check, crate::app_time::today()).level)
        }
        None => None,
    };
    let route_by_staff: bool = sqlx::query_scalar(
        "SELECT COALESCE(payment_route_entered_by = 'staff', false) FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or(false);
    Ok(json!({
        "mode": mode.map(Mode::as_str),
        "status": link
            .as_ref()
            .map(|(link, _, _)| link.status(context.statement.as_ref(), now)),
        "sent_at": link.as_ref().map(|(link, _, _)| link.created_at),
        "submitted_at": submitted.map(|payer| payer.submitted_at),
        "check_level": level,
        "entered_by_staff": context.statement.as_ref().is_some_and(Statement::by_staff),
        "payment_route_by_staff": route_by_staff,
    }))
}

pub(crate) async fn cabinet_summary(
    state: &AppState,
    lead_id: Uuid,
    user_id: Uuid,
) -> Result<Value, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(context) = load_context(&mut conn, lead_id)
        .await?
        .and_then(|context| parent_context(context, user_id))
    else {
        return Ok(Value::Null);
    };
    let check = lead_enhanced_check::payer_form_check(&mut conn, lead_id).await?;
    if !check.required {
        return Ok(Value::Null);
    }
    let built = questionnaire(
        &context,
        Viewer::Parent(user_id),
        &check,
        crate::app_time::today(),
    );
    let signature_package = crate::routes::lead_payer_package::payer_view(
        &mut conn,
        lead_id,
        built.statement.confirmed_email.as_deref(),
    )
    .await?;
    Ok(json!({
        "available": true,
        "submitted_at": built.statement.submitted_at,
        "missing_count": built.missing.len(),
        "signature_package": signature_package,
    }))
}
