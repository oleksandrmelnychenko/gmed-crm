use super::*;

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub(super) struct ScrubbedFreeText {
    pub(super) tasks: u64,
    pub(super) task_comments: u64,
    pub(super) task_checklist_items: u64,
    pub(super) task_events: u64,
    pub(super) appointments: u64,
    pub(super) appointment_checklists: u64,
    pub(super) appointment_communications: u64,
    pub(super) interpreter_reports: u64,
    pub(super) appointment_requests: u64,
    pub(super) internal_notes: u64,
    pub(super) recommendations: u64,
    pub(super) reminders: u64,
    pub(super) clinical_notes: u64,
    pub(super) clinical_versions: u64,
    pub(super) feedback: u64,
    pub(super) order_notes: u64,
    pub(super) task_attachments_deleted: u64,
    pub(super) removed_notifications: u64,
    pub(super) removed_realtime_events: u64,
}

pub(super) struct IdentityTerms {
    pub(super) all: Vec<String>,
    pub(super) strong: Vec<String>,
}

pub(super) async fn load_identity_terms_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<IdentityTerms, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT patient_id, first_name, last_name, email, phone_primary, phone_secondary,
                  passport_number, insurance_number, address_supplement, address_street,
                  emergency_contact_name, emergency_contact_phone
           FROM patients WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(IdentityTerms {
            all: Vec::new(),
            strong: Vec::new(),
        });
    };
    let text = |column: &str| {
        row.try_get::<Option<String>, _>(column)
            .ok()
            .flatten()
            .map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|value| !value.is_empty())
    };
    let first = text("first_name");
    let last = text("last_name");
    let mut terms: Vec<String> = Vec::new();
    if let (Some(first), Some(last)) = (&first, &last) {
        terms.push(format!("{first} {last}"));
        terms.push(format!("{last} {first}"));
        terms.push(format!("{last}, {first}"));
    }
    for column in [
        "patient_id",
        "email",
        "phone_primary",
        "phone_secondary",
        "passport_number",
        "insurance_number",
        "emergency_contact_name",
        "emergency_contact_phone",
    ] {
        terms.extend(text(column));
    }
    let contacts: Vec<String> =
        sqlx::query_scalar("SELECT value FROM patient_contacts WHERE patient_id = $1")
            .bind(patient_id)
            .fetch_all(&mut **tx)
            .await?;
    terms.extend(contacts.into_iter().map(|value| value.trim().to_string()));
    let tidy = |mut terms: Vec<String>| {
        let mut seen = std::collections::HashSet::new();
        terms.retain(|term| term.chars().count() >= 2 && seen.insert(term.to_lowercase()));
        terms.sort_by_key(|term| std::cmp::Reverse(term.chars().count()));
        terms
    };
    let strong = tidy(terms.clone());
    terms.extend(text("address_supplement"));
    terms.extend(text("address_street"));
    terms.extend(first);
    terms.extend(last);
    Ok(IdentityTerms {
        all: tidy(terms),
        strong,
    })
}

pub(super) fn scrub_statement(
    table: &str,
    columns: &[(&str, Option<u32>)],
    filter: &str,
) -> String {
    let set = columns
        .iter()
        .map(|(column, limit)| match limit {
            Some(limit) => {
                format!("{column} = left(regexp_replace({column}, $2, $3, 'gi'), {limit})")
            }
            None => format!("{column} = regexp_replace({column}, $2, $3, 'gi')"),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let matches = columns
        .iter()
        .map(|(column, _)| format!("{column} ~* $2"))
        .collect::<Vec<_>>()
        .join(" OR ");
    format!("UPDATE {table} SET {set} WHERE ({filter}) AND ({matches})")
}

pub(super) fn scrub_jsonb_statement(table: &str, columns: &[&str], filter: &str) -> String {
    let scrubbed = |column: &str| format!("gmed_scrub_jsonb_text({column}, $2, $3)");
    let set = columns
        .iter()
        .map(|column| format!("{column} = {}", scrubbed(column)))
        .collect::<Vec<_>>()
        .join(", ");
    let changed = columns
        .iter()
        .map(|column| format!("{column} IS DISTINCT FROM {}", scrubbed(column)))
        .collect::<Vec<_>>()
        .join(" OR ");
    format!("UPDATE {table} SET {set} WHERE ({filter}) AND ({changed})")
}

pub(super) fn identity_terms_pattern(terms: &[String]) -> Option<String> {
    if terms.is_empty() {
        return None;
    }
    let escaped: Vec<String> = terms
        .iter()
        .map(|term| {
            term.chars()
                .flat_map(|ch| {
                    let special = matches!(
                        ch,
                        '\\' | '^'
                            | '$'
                            | '.'
                            | '|'
                            | '?'
                            | '*'
                            | '+'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '{'
                            | '}'
                    );
                    special
                        .then_some('\\')
                        .into_iter()
                        .chain(std::iter::once(ch))
                })
                .collect()
        })
        .collect();
    Some(format!(
        "(^|[^[:alnum:]_])({})(?=[^[:alnum:]_]|$)",
        escaped.join("|")
    ))
}

pub(super) fn build_identity_terms_regexes(
    terms: &[String],
) -> Option<(regex::Regex, Vec<regex::Regex>)> {
    if terms.is_empty() {
        return None;
    }
    let escaped: Vec<String> = terms.iter().map(|term| regex::escape(term)).collect();
    let combined = regex::Regex::new(&format!("(?i)(?:{})", escaped.join("|"))).ok()?;
    let anchored = escaped
        .into_iter()
        .filter_map(|part| regex::Regex::new(&format!("(?i)\\A(?:{part})")).ok())
        .collect();
    Some((combined, anchored))
}

pub(super) fn is_identity_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

pub(super) fn scrub_text_whole_words(
    text: &str,
    combined: &regex::Regex,
    anchored: &[regex::Regex],
    anon: &str,
    limit: Option<usize>,
) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut last_copied = 0usize;
    let mut cursor = 0usize;
    let mut changed = false;

    while cursor < text.len() {
        let Some(m) = combined.find_at(text, cursor) else {
            break;
        };
        let left_ok = text[..m.start()]
            .chars()
            .next_back()
            .is_none_or(|c| !is_identity_word_char(c));
        let matched_end = if left_ok {
            let right_ok = text[m.end()..]
                .chars()
                .next()
                .is_none_or(|c| !is_identity_word_char(c));
            if right_ok {
                Some(m.end())
            } else {
                anchored.iter().find_map(|re| {
                    let sub = re.find(&text[m.start()..])?;
                    let abs_end = m.start() + sub.end();
                    let sub_right_ok = text[abs_end..]
                        .chars()
                        .next()
                        .is_none_or(|c| !is_identity_word_char(c));
                    sub_right_ok.then_some(abs_end)
                })
            }
        } else {
            None
        };

        if let Some(end) = matched_end {
            out.push_str(&text[last_copied..m.start()]);
            out.push_str(anon);
            last_copied = end;
            cursor = end;
            changed = true;
        } else {
            let step = text[m.start()..].chars().next().map_or(1, char::len_utf8);
            cursor = m.start() + step;
        }
    }

    if !changed {
        return None;
    }
    out.push_str(&text[last_copied..]);
    if let Some(max_chars) = limit
        && out.chars().count() > max_chars
    {
        out = out.chars().take(max_chars).collect();
    }
    Some(out)
}

pub(super) async fn scrub_patient_free_text_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    keys: &crate::crypto::KeyRegistry,
    patient_id: Uuid,
    anon: &str,
) -> Result<ScrubbedFreeText, sqlx::Error> {
    let terms = load_identity_terms_in_tx(tx, patient_id).await?;
    let mut scrubbed = ScrubbedFreeText::default();
    let appointment_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM appointments WHERE patient_id = $1")
            .bind(patient_id)
            .fetch_all(&mut **tx)
            .await?;
    let task_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM tasks
           WHERE patient_id = $1
              OR appointment_id = ANY($2)
              OR order_id IN (SELECT id FROM orders WHERE patient_id = $1)"#,
    )
    .bind(patient_id)
    .bind(&appointment_ids)
    .fetch_all(&mut **tx)
    .await?;
    scrubbed.removed_notifications = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE (entity_type = 'task' AND entity_id = ANY($1))
              OR (entity_type IN ('appointment', 'appointment_request') AND entity_id = ANY($2))
              OR (entity_type = 'appointment_request'
                  AND entity_id IN (SELECT id FROM patient_appointment_requests
                                    WHERE patient_id = $3))"#,
    )
    .bind(&task_ids)
    .bind(&appointment_ids)
    .bind(patient_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    scrubbed.removed_realtime_events = sqlx::query(
        r#"DELETE FROM realtime_events
           WHERE patient_id = $3
              OR (entity_type = 'task' AND entity_id = ANY($1))
              OR (entity_type IN ('appointment', 'appointment_request') AND entity_id = ANY($2))
              OR (entity_type = 'appointment_request'
                  AND entity_id IN (SELECT id FROM patient_appointment_requests
                                    WHERE patient_id = $3))"#,
    )
    .bind(&task_ids)
    .bind(&appointment_ids)
    .bind(patient_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    let Some(pattern) = identity_terms_pattern(&terms.all) else {
        return Ok(scrubbed);
    };
    let replacement = format!("\\1{anon}");
    let statements = [
        (
            scrub_statement(
                "tasks",
                &[("title", None), ("description", None), ("location", None)],
                "id = ANY($1)",
            ),
            &task_ids,
        ),
        (
            scrub_statement(
                "concierge_operational_task_comments",
                &[("body", Some(4000))],
                "task_id = ANY($1)",
            ),
            &task_ids,
        ),
        (
            scrub_statement(
                "concierge_operational_task_checklist_items",
                &[("label", Some(500))],
                "task_id = ANY($1)",
            ),
            &task_ids,
        ),
        (
            scrub_statement(
                "appointments",
                &[
                    ("title", None),
                    ("location", None),
                    ("notes", None),
                    ("preparation_notes", None),
                    ("followup_notes", None),
                    ("interpreter_response_comment", Some(1000)),
                ],
                "id = ANY($1)",
            ),
            &appointment_ids,
        ),
        (
            scrub_statement(
                "appointment_checklists",
                &[("item_text", None)],
                "appointment_id = ANY($1)",
            ),
            &appointment_ids,
        ),
        (
            scrub_statement(
                "appointment_communications",
                &[("subject", None), ("message", None)],
                "appointment_id = ANY($1)",
            ),
            &appointment_ids,
        ),
        (
            scrub_statement(
                "interpreter_reports",
                &[("report_text", None), ("notes", None)],
                "appointment_id = ANY($1)",
            ),
            &appointment_ids,
        ),
    ];
    let mut counts = Vec::with_capacity(statements.len());
    for (statement, ids) in &statements {
        counts.push(
            sqlx::query(sqlx::AssertSqlSafe::<&str>(statement))
                .bind(*ids)
                .bind(&pattern)
                .bind(&replacement)
                .execute(&mut **tx)
                .await?
                .rows_affected(),
        );
    }
    scrubbed.tasks = counts[0];
    scrubbed.task_comments = counts[1];
    scrubbed.task_checklist_items = counts[2];
    scrubbed.appointments = counts[3];
    scrubbed.appointment_checklists = counts[4];
    scrubbed.appointment_communications = counts[5];
    scrubbed.interpreter_reports = counts[6];
    scrubbed.task_events = scrub_task_history_in_tx(tx, &task_ids, &pattern, &replacement).await?;
    scrubbed.appointment_requests = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "patient_appointment_requests",
        &[
            ("reason", None),
            ("notes", None),
            ("review_note", None),
            ("cancellation_reason", None),
        ],
        "patient_id = $1",
    )))
    .bind(patient_id)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    scrubbed.recommendations = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "patient_recommendations",
        &[
            ("title", None),
            ("description", None),
            ("decision_note", None),
            ("outcome_note", None),
            ("note_intern", None),
        ],
        "patient_id = $1",
    )))
    .bind(patient_id)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    scrubbed.recommendations += sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "patient_recommendation_decisions",
        &[("note", None)],
        "recommendation_id IN (SELECT id FROM patient_recommendations WHERE patient_id = $1)",
    )))
    .bind(patient_id)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    scrubbed.reminders = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "reminders",
        &[("title", None), ("description", None)],
        "appointment_id = ANY($1)",
    )))
    .bind(&appointment_ids)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    let clinical_notes = [
        scrub_statement(
            "patient_card_entries",
            &[("content", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_clinical_verlauf",
            &[("note", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_clinical_narrative",
            &[
                ("anamnese_aktuelle", None),
                ("anamnese_vorgeschichte", None),
                ("anamnese_vegetative", None),
                ("anamnese_sozial", None),
                ("untersuchungsbefund", None),
                ("beurteilung", None),
                ("verlauf", None),
                ("red_flags", None),
                ("anamnese_familie", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_narrative_specializations",
            &[("narrative_text", None), ("assessment_text", None)],
            "narrative_id IN (SELECT id FROM patient_clinical_narrative WHERE patient_id = $1)",
        ),
        scrub_statement(
            "patient_diagnoses",
            &[("label", None), ("note", None), ("red_flags", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_medications",
            &[
                ("hinweis", None),
                ("grund", None),
                ("sonstige_vermerke", None),
                ("hold_note", None),
                ("source_raw_text", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_examinations",
            &[
                ("title", None),
                ("result", None),
                ("note", None),
                ("red_flags", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_procedures",
            &[("label", None), ("note", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_clinical_warnings",
            &[("label", None), ("reaction", None), ("note", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_medical_orders",
            &[("title", None), ("instructions", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_lab_results",
            &[
                ("result_text", None),
                ("correction_note", Some(500)),
                ("deletion_note", Some(500)),
                ("interpretation_note", Some(4000)),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_vital_measurements",
            &[("notes", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_impfstatus",
            &[("status_text", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_vaccinations",
            &[
                ("note", Some(2000)),
                ("administered_by", Some(200)),
                ("administered_doctor", Some(200)),
                ("deletion_note", Some(500)),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "cases",
            &[
                ("hauptanfragegrund", None),
                ("notes", None),
                ("closed_reason", None),
            ],
            "patient_id = $1",
        ),
        scrub_jsonb_statement("cases", &["intake_snapshot"], "patient_id = $1"),
        scrub_statement(
            "pain_records",
            &[
                ("lokalisierung", None),
                ("ursache", None),
                ("qualitaet", None),
                ("entwicklung", None),
                ("ausstrahlung", None),
                ("auftreten", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement("symptome", &[("beschreibung", None)], "patient_id = $1"),
        scrub_statement(
            "case_cardiology_assessments",
            &[
                ("known_diagnosis", None),
                ("prior_cardiac_workup", None),
                ("cardiovascular_risk_factors", None),
                ("anticoagulation", None),
                ("family_history", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_gastroenterology_assessments",
            &[
                ("prior_endoscopy", None),
                ("bowel_habits", None),
                ("liver_history", None),
                ("food_intolerance", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_neurology_assessments",
            &[
                ("prior_neuro_imaging", None),
                ("prior_neurology_workup", None),
                ("cognitive_changes", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_orthopedics_assessments",
            &[
                ("prior_imaging", None),
                ("assistive_devices", None),
                ("physiotherapy_history", None),
                ("pain_triggers", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_pulmonology_assessments",
            &[
                ("smoking_history", None),
                ("prior_chest_imaging", None),
                ("inhaler_therapy", None),
                ("sleep_apnea_history", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_urology_assessments",
            &[
                ("prior_urology_workup", None),
                ("catheter_history", None),
                ("stone_history", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_clinical_reconciliation_items",
            &[("resolution_note", None)],
            "case_id IN (SELECT id FROM cases WHERE patient_id = $1)",
        ),
        scrub_jsonb_statement(
            "case_clinical_reconciliation_items",
            &["source_payload", "target_payload"],
            "case_id IN (SELECT id FROM cases WHERE patient_id = $1)",
        ),
    ];
    for statement in &clinical_notes {
        scrubbed.clinical_notes += sqlx::query(sqlx::AssertSqlSafe::<&str>(statement))
            .bind(patient_id)
            .bind(&pattern)
            .bind(&replacement)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    }
    scrubbed.clinical_versions =
        scrub_clinical_history_in_tx(tx, patient_id, &pattern, &replacement).await?;
    scrubbed.feedback = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "patient_feedback_forms",
        &[
            ("comments", None),
            ("improvement_notes", None),
            ("internal_note", None),
            ("review_note", None),
        ],
        "patient_id = $1",
    )))
    .bind(patient_id)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    let order_filter = "order_id IN (SELECT id FROM orders WHERE patient_id = $1)";
    let order_notes = [
        scrub_statement(
            "orders",
            &[
                ("needs_description", None),
                ("notes", None),
                ("package_coverage_note", None),
                ("cancellation_reason", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "order_leistungen",
            &[
                ("notes", None),
                ("cancellation_reason", None),
                ("invoice_note", Some(300)),
                ("not_billable_reason", Some(300)),
            ],
            order_filter,
        ),
        scrub_statement(
            "order_planning_preparation",
            &[("treatment_plan_note", None)],
            order_filter,
        ),
        scrub_statement(
            "order_execution_flows",
            &[("deviation_note", None), ("execution_summary", None)],
            order_filter,
        ),
        scrub_statement(
            "order_followup_flows",
            &[("followup_summary", None)],
            order_filter,
        ),
        scrub_statement(
            "order_debt_management",
            &[("note", None), ("resolution_note", None)],
            order_filter,
        ),
        scrub_statement(
            "order_amendments",
            &[("agreed_note", None), ("decision_note", None)],
            order_filter,
        ),
        scrub_statement(
            "interpreter_patient_preferences",
            &[("note", None)],
            "patient_id = $1",
        ),
    ];
    for statement in &order_notes {
        scrubbed.order_notes += sqlx::query(sqlx::AssertSqlSafe::<&str>(statement))
            .bind(patient_id)
            .bind(&pattern)
            .bind(&replacement)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    }
    if let Some(strong_pattern) = identity_terms_pattern(&terms.strong) {
        scrubbed.internal_notes = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
            "internal_notes",
            &[("title", Some(255)), ("body", Some(20000))],
            "$1::uuid IS NOT NULL AND encryption_key_id IS NULL",
        )))
        .bind(patient_id)
        .bind(&strong_pattern)
        .bind(&replacement)
        .execute(&mut **tx)
        .await?
        .rows_affected();

        if let Some((strong_re, strong_anchored)) = build_identity_terms_regexes(&terms.strong) {
            let encrypted_rows = sqlx::query(
                r#"SELECT id, title, body,
                          title_ciphertext, title_nonce,
                          body_ciphertext, body_nonce,
                          encryption_key_id
                   FROM internal_notes
                   WHERE encryption_key_id IS NOT NULL
                   FOR UPDATE"#,
            )
            .fetch_all(&mut **tx)
            .await?;

            for row in encrypted_rows {
                let note_id: Uuid = row.try_get("id")?;
                let Some(key_id) = row.try_get::<Option<String>, _>("encryption_key_id")? else {
                    continue;
                };
                let title_aad = crate::routes::internal_notes::note_title_aad(note_id);
                let body_aad = crate::routes::internal_notes::note_body_aad(note_id);

                let title_ct: Option<Vec<u8>> = row.try_get("title_ciphertext")?;
                let title_nonce: Option<Vec<u8>> = row.try_get("title_nonce")?;
                let title = match (title_ct.as_deref(), title_nonce.as_deref()) {
                    (Some(ct), Some(nonce)) => keys
                        .decrypt_to_string_aad(
                            &key_id,
                            crate::crypto::Domain::InternalNotes,
                            title_aad.as_bytes(),
                            ct,
                            nonce,
                        )
                        .map_err(|e| {
                            sqlx::Error::Protocol(format!(
                                "decrypt internal_notes title {note_id}: {e}"
                            ))
                        })?,
                    _ => row.try_get::<String, _>("title")?,
                };

                let body_ct: Option<Vec<u8>> = row.try_get("body_ciphertext")?;
                let body_nonce: Option<Vec<u8>> = row.try_get("body_nonce")?;
                let body: Option<String> = match (body_ct.as_deref(), body_nonce.as_deref()) {
                    (Some(ct), Some(nonce)) => Some(
                        keys.decrypt_to_string_aad(
                            &key_id,
                            crate::crypto::Domain::InternalNotes,
                            body_aad.as_bytes(),
                            ct,
                            nonce,
                        )
                        .map_err(|e| {
                            sqlx::Error::Protocol(format!(
                                "decrypt internal_notes body {note_id}: {e}"
                            ))
                        })?,
                    ),
                    _ => row.try_get("body")?,
                };

                let new_title =
                    scrub_text_whole_words(&title, &strong_re, &strong_anchored, anon, Some(255));
                let new_body = body.as_deref().and_then(|text| {
                    scrub_text_whole_words(text, &strong_re, &strong_anchored, anon, Some(20000))
                });

                if new_title.is_none() && new_body.is_none() {
                    continue;
                }

                let final_title = new_title.as_deref().unwrap_or(&title);
                let final_body = match (&new_body, &body) {
                    (Some(scrubbed_body), _) => Some(scrubbed_body.as_str()),
                    (None, Some(orig_body)) => Some(orig_body.as_str()),
                    (None, None) => None,
                };

                let (enc_title_ct, enc_title_nonce, active_key_id) = keys
                    .encrypt_str_aad(
                        crate::crypto::Domain::InternalNotes,
                        title_aad.as_bytes(),
                        final_title,
                    )
                    .map_err(|e| {
                        sqlx::Error::Protocol(format!(
                            "encrypt internal_notes title {note_id}: {e}"
                        ))
                    })?;

                let (enc_body_ct, enc_body_nonce) = match final_body {
                    Some(text) if !text.is_empty() => {
                        let (ct, nonce, _) = keys
                            .encrypt_str_aad(
                                crate::crypto::Domain::InternalNotes,
                                body_aad.as_bytes(),
                                text,
                            )
                            .map_err(|e| {
                                sqlx::Error::Protocol(format!(
                                    "encrypt internal_notes body {note_id}: {e}"
                                ))
                            })?;
                        (Some(ct), Some(nonce))
                    }
                    _ => (None, None),
                };

                sqlx::query(
                    r#"UPDATE internal_notes
                       SET title = '', body = NULL,
                           title_ciphertext = $1, title_nonce = $2,
                           body_ciphertext = $3, body_nonce = $4,
                           encryption_key_id = $5
                       WHERE id = $6"#,
                )
                .bind(enc_title_ct)
                .bind(enc_title_nonce)
                .bind(enc_body_ct.as_deref())
                .bind(enc_body_nonce.as_deref())
                .bind(active_key_id)
                .bind(note_id)
                .execute(&mut **tx)
                .await?;
                scrubbed.internal_notes += 1;
            }
        }
    }
    Ok(scrubbed)
}

pub(super) async fn scrub_clinical_history_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    pattern: &str,
    replacement: &str,
) -> Result<u64, sqlx::Error> {
    let statements = [
        scrub_jsonb_statement(
            "patient_clinical_versions",
            &["old_value", "new_value"],
            "patient_id = $1",
        ),
        scrub_jsonb_statement(
            "case_versions",
            &["old_value", "new_value"],
            "patient_id = $1 OR case_id IN (SELECT id FROM cases WHERE patient_id = $1)",
        ),
        scrub_jsonb_statement(
            "patient_medication_import_history",
            &["old_value", "new_value", "source_identifiers"],
            "patient_id = $1",
        ),
        scrub_jsonb_statement(
            "patient_medications",
            &["source_identifiers"],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_medication_import_history",
            &[("source_raw_text", None)],
            "patient_id = $1",
        ),
    ];
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'on', true)")
        .execute(&mut **tx)
        .await?;
    let mut scrubbed = 0;
    for statement in &statements {
        scrubbed += sqlx::query(sqlx::AssertSqlSafe::<&str>(statement))
            .bind(patient_id)
            .bind(pattern)
            .bind(replacement)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    }
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'off', true)")
        .execute(&mut **tx)
        .await?;
    Ok(scrubbed)
}

pub(super) async fn scrub_task_history_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    task_ids: &[Uuid],
    pattern: &str,
    replacement: &str,
) -> Result<u64, sqlx::Error> {
    if task_ids.is_empty() {
        return Ok(0);
    }
    let limits = json!({
        "body": 4000,
        "previous_body": 4000,
        "label": 500,
        "previous_label": 500,
        "file_name": 255,
    });
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'on', true)")
        .execute(&mut **tx)
        .await?;
    let scrubbed = sqlx::query(
        r#"WITH scrubbed AS (
               SELECT id, gmed_scrub_jsonb_text(payload, $2, $3, $4) AS payload
               FROM concierge_operational_task_events
               WHERE task_id = ANY($1)
           )
           UPDATE concierge_operational_task_events event
           SET payload = scrubbed.payload
           FROM scrubbed
           WHERE event.id = scrubbed.id
             AND event.payload IS DISTINCT FROM scrubbed.payload"#,
    )
    .bind(task_ids)
    .bind(pattern)
    .bind(replacement)
    .bind(&limits)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'off', true)")
        .execute(&mut **tx)
        .await?;
    Ok(scrubbed)
}
