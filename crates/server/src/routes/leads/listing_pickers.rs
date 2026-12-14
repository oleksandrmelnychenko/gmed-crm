use super::*;

pub(super) async fn list_guardian_candidates(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<GuardianCandidatesQuery>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::LeadsEdit)?;
    let sql = format!(
        r#"WITH candidates AS (
            SELECT id, 'patient'::text AS source, id AS patient_record_id,
                   patient_id AS display_id, first_name, last_name, birth_date, email,
                   phone_primary AS phone,
                   concat_ws(', ', NULLIF(address_supplement, ''), NULLIF(address_street, ''), NULLIF(address_zip, ''),
                             NULLIF(address_city, ''), NULLIF(address_country, '')) AS address
            FROM patients WHERE is_active AND lifecycle_status = 'active'
            UNION ALL
            SELECT id, 'lead', NULL::uuid, NULL::text, first_name, last_name,
                   date_of_birth, email, phone,
                   concat_ws(', ', NULLIF(address_supplement, ''), NULLIF(street_address, ''), NULLIF(zip_code, ''), NULLIF(city, ''), NULLIF(country, ''))
            FROM leads
            WHERE converted_patient_id IS NULL
              AND qualification_status NOT IN ('converted', 'archived', 'deleted')
              AND ($3::uuid IS NULL OR id <> $3)
        ), picked AS (
            SELECT * FROM candidates
            WHERE (birth_date IS NULL OR birth_date <= ($2::date - INTERVAL '18 years')::date)
              AND ($1::text = '%%' OR de_normalize(
                      CASE WHEN source = 'patient' AND NOT $4::bool
                           THEN concat_ws(' ', display_id, first_name, last_name)
                           ELSE concat_ws(' ', display_id, first_name, last_name, email, phone)
                      END) LIKE de_normalize($1))
            ORDER BY lower(last_name), lower(first_name), source, id LIMIT 50
        )
        SELECT c.*, CASE WHEN c.source = 'patient' THEN (
                SELECT {identity} FROM patients p {gwg} WHERE p.id = c.id
            ) ELSE (
                SELECT jsonb_build_object(
                    'address_supplement', l.address_supplement,
                    'street', l.street_address, 'zip', l.zip_code, 'city', l.city,
                    'country', l.country, 'citizenships', to_jsonb(l.citizenships),
                    'birth_place', g.birth_place, 'birth_country', g.birth_country)
                FROM leads l LEFT JOIN lead_gwg_declarations g ON g.lead_id = l.id
                WHERE l.id = c.id
            ) END AS details
        FROM picked c
        ORDER BY lower(c.last_name), lower(c.first_name), c.source, c.id"#,
        identity = crate::services::lead_guardian_identity::PATIENT_IDENTITY_JSON,
        gwg = crate::services::lead_guardian_identity::PATIENT_GWG_JOIN,
    );
    let search = like_contains_pattern(&query.search.unwrap_or_default());
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, "list guardian candidates");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load guardian candidates",
        )
    };
    let patients_view = auth.can(Capability::PatientsView);
    let full_patient_contact =
        patients_view && !crate::access::requires_patient_assignment(auth.role);
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(&search)
        .bind(crate::app_time::today())
        .bind(query.exclude_lead_id)
        .bind(full_patient_contact)
        .fetch_all(&state.db)
        .await
        .map_err(failed)?;
    let mut conn = state.db.acquire().await.map_err(failed)?;
    let contacts = guardian_contact_candidates(&mut conn, &search, query.exclude_lead_id)
        .await
        .map_err(failed)?;
    drop(conn);
    let known: std::collections::HashSet<(String, Option<NaiveDate>)> = rows
        .iter()
        .map(|row| {
            (
                person_key(
                    &row.get::<String, _>("first_name"),
                    &row.get::<String, _>("last_name"),
                ),
                row.get::<Option<NaiveDate>, _>("birth_date"),
            )
        })
        .collect();
    let contacts = contacts.into_iter().filter(|candidate| {
        !known.contains(&(
            person_key(&candidate.first_name, &candidate.last_name),
            candidate.birth_date,
        ))
    });
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let candidate = GuardianCandidate {
            id: row.get("id"),
            source: row.get("source"),
            patient_record_id: row.get("patient_record_id"),
            display_id: row.get("display_id"),
            first_name: row.get("first_name"),
            last_name: row.get("last_name"),
            birth_date: row.get("birth_date"),
            email: row.get("email"),
            phone: row.get("phone"),
            address: row.get("address"),
            details: row
                .get::<Option<Value>, _>("details")
                .unwrap_or(Value::Null),
        };
        let patient_open = candidate.source == "patient"
            && patients_view
            && crate::routes::patients::has_patient_access(&state, &auth, candidate.id).await?;
        items.push(guardian_candidate_value(candidate, patient_open));
    }
    items.extend(contacts.map(|candidate| guardian_candidate_value(candidate, true)));
    Ok(Json(Value::Array(items)))
}

pub(super) fn like_contains_pattern(search: &str) -> String {
    let mut pattern = String::with_capacity(search.len() + 2);
    pattern.push('%');
    for ch in search.trim().chars() {
        if matches!(ch, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern.push('%');
    pattern
}

pub(super) fn person_key(first: &str, last: &str) -> String {
    format!("{} {}", first.trim(), last.trim()).to_lowercase()
}

pub(super) async fn guardian_contact_candidates(
    conn: &mut sqlx::PgConnection,
    search: &str,
    exclude_lead_id: Option<Uuid>,
) -> Result<Vec<GuardianCandidate>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (Uuid, Uuid)>(
        r#"SELECT l.id, (c.value ->> 'id')::uuid
           FROM leads l
           CROSS JOIN LATERAL jsonb_array_elements(
               CASE WHEN jsonb_typeof(l.trusted_contacts) = 'array'
                    THEN l.trusted_contacts ELSE '[]'::jsonb END) c(value)
           WHERE ($2::uuid IS NULL OR l.id <> $2)
             AND l.qualification_status NOT IN ('deleted')
             AND c.value ->> 'relation' IN ('mother', 'father', 'guardian', 'representative')
             AND COALESCE(c.value ->> 'related_patient_id', '') = ''
             AND COALESCE(c.value ->> 'id', '') ~* '^[0-9a-f-]{36}$'
             AND ($1::text = '%%' OR de_normalize(concat_ws(' ', c.value ->> 'name', c.value ->> 'email', c.value ->> 'phone')) LIKE de_normalize($1))
           ORDER BY l.created_at DESC
           LIMIT 40"#,
    )
    .bind(search)
    .bind(exclude_lead_id)
    .fetch_all(&mut *conn)
    .await?;
    let today = crate::app_time::today();
    let mut seen = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    for (lead_id, contact_id) in rows {
        let Some(identity) =
            crate::services::lead_guardian_identity::load_contact(conn, lead_id, contact_id)
                .await?
        else {
            continue;
        };
        let text = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let (first_name, last_name) = crate::routes::lead_representatives::name_parts(
            &identity.name,
            text(&identity.extras, "first_name").as_deref(),
            text(&identity.extras, "last_name").as_deref(),
        );
        let birth_date = text(&identity.contact, "birth_date")
            .or_else(|| text(&identity.contact, "date_of_birth"))
            .and_then(|value| NaiveDate::parse_from_str(&value, "%Y-%m-%d").ok());
        if birth_date.is_some_and(|born| is_minor_on(Some(born), today))
            || !seen.insert((person_key(&first_name, &last_name), birth_date))
        {
            continue;
        }
        let mut details = identity.extras.clone();
        if details.get("citizenships").is_none_or(Value::is_null) {
            details["citizenships"] = json!(identity.citizenships);
        }
        candidates.push(GuardianCandidate {
            id: contact_id,
            source: "contact".to_string(),
            patient_record_id: None,
            display_id: None,
            first_name,
            last_name,
            birth_date,
            email: text(&identity.contact, "email"),
            phone: text(&identity.contact, "phone"),
            address: text(&identity.contact, "address").unwrap_or_default(),
            details,
        });
        if candidates.len() >= 20 {
            break;
        }
    }
    Ok(candidates)
}

pub(super) struct GuardianCandidate {
    pub(super) id: Uuid,
    pub(super) source: String,
    pub(super) patient_record_id: Option<Uuid>,
    pub(super) display_id: Option<String>,
    pub(super) first_name: String,
    pub(super) last_name: String,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) address: String,
    pub(super) details: Value,
}

pub(super) fn guardian_candidate_value(
    candidate: GuardianCandidate,
    full_patient_contact: bool,
) -> Value {
    use crate::services::lead_guardian_identity::{empty_person_details, person_details};
    if candidate.source == "patient" && !full_patient_contact {
        let mut value = empty_person_details();
        let base = json!({
            "id": candidate.id,
            "source": candidate.source,
            "patient_record_id": candidate.patient_record_id,
            "display_id": candidate.display_id,
            "first_name": candidate.first_name,
            "last_name": candidate.last_name,
            "birth_date": Value::Null,
            "email": Value::Null,
            "phone": Value::Null,
            "address": Value::Null,
            "contact_hidden": true,
        });
        merge_object(&mut value, base);
        return value;
    }
    let mut value = person_details(&candidate.details);
    let base = json!({
        "id": candidate.id,
        "source": candidate.source,
        "patient_record_id": candidate.patient_record_id,
        "display_id": candidate.display_id,
        "first_name": candidate.first_name,
        "last_name": candidate.last_name,
        "birth_date": candidate.birth_date,
        "email": candidate.email,
        "phone": candidate.phone,
        "address": candidate.address,
        "contact_hidden": false,
    });
    merge_object(&mut value, base);
    value
}

pub(super) fn merge_object(into: &mut Value, from: Value) {
    if let (Some(into), Value::Object(from)) = (into.as_object_mut(), from) {
        into.extend(from);
    }
}

pub(super) struct ReferrerPatient {
    pub(super) id: Uuid,
    pub(super) patient_id: String,
    pub(super) title: Option<String>,
    pub(super) first_name: String,
    pub(super) last_name: String,
    pub(super) birth_date: Option<NaiveDate>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
}

pub(super) fn referrer_patient_value(
    patient: ReferrerPatient,
    full_patient_contact: bool,
) -> Value {
    if !full_patient_contact {
        return json!({
            "id": patient.id,
            "patient_id": patient.patient_id,
            "title": patient.title,
            "first_name": patient.first_name,
            "last_name": patient.last_name,
        });
    }
    json!({
        "id": patient.id,
        "patient_id": patient.patient_id,
        "title": patient.title,
        "first_name": patient.first_name,
        "last_name": patient.last_name,
        "birth_date": patient.birth_date.map(|value| value.to_string()).unwrap_or_default(),
        "email": patient.email,
        "phone": patient.phone,
    })
}

pub(super) async fn list_lead_referrer_patients(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ReferrerPatientsQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsEdit) {
        return e;
    }

    let full_patient_contact = auth.can(Capability::PatientsView);
    let search_pattern = like_contains_pattern(&query.search.unwrap_or_default());
    match sqlx::query(
        r#"SELECT id, patient_id, title, first_name, last_name,
                  birth_date, email, phone_primary
           FROM patients
           WHERE is_active = true
             AND lifecycle_status = 'active'
             AND (
                 $1::text = '%%'
                 OR de_normalize(concat_ws(' ', patient_id, title, first_name, last_name))
                    LIKE de_normalize($1)
             )
           ORDER BY lower(last_name), lower(first_name), patient_id
           LIMIT 50"#,
    )
    .bind(search_pattern)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let patient = ReferrerPatient {
                    id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    patient_id: row.try_get::<String, _>("patient_id").unwrap_or_default(),
                    title: row
                        .try_get::<Option<String>, _>("title")
                        .unwrap_or_default(),
                    first_name: row.try_get::<String, _>("first_name").unwrap_or_default(),
                    last_name: row.try_get::<String, _>("last_name").unwrap_or_default(),
                    birth_date: row.try_get::<NaiveDate, _>("birth_date").ok(),
                    email: row
                        .try_get::<Option<String>, _>("email")
                        .unwrap_or_default(),
                    phone: row
                        .try_get::<Option<String>, _>("phone_primary")
                        .unwrap_or_default(),
                };
                let patient_open = full_patient_contact
                    && match crate::routes::patients::has_patient_access(&state, &auth, patient.id)
                        .await
                    {
                        Ok(open) => open,
                        Err(response) => return response,
                    };
                items.push(referrer_patient_value(patient, patient_open));
            }
            Json(Value::Array(items)).into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, "list lead referrer patients");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) fn lead_portal_account_summary(row: &sqlx::postgres::PgRow) -> Value {
    match row
        .try_get::<Option<Uuid>, _>("portal_user_id")
        .ok()
        .flatten()
    {
        Some(user_id) => json!({
            "user_id": user_id,
            "is_active": row
                .try_get::<Option<bool>, _>("portal_active")
                .ok()
                .flatten()
                .unwrap_or(false),
            "password_change_pending": row
                .try_get::<Option<bool>, _>("portal_password_change_pending")
                .ok()
                .flatten()
                .unwrap_or(false),
            "last_login_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_last_login_at")
                .ok()
                .flatten()
                .map(|value| value.to_rfc3339()),
            "login_emailed_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_login_emailed_at")
                .ok()
                .flatten()
                .map(|value| value.to_rfc3339()),
            "access_requested_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_access_requested_at")
                .ok()
                .flatten()
                .map(|value| value.to_rfc3339()),
            "login_email_delivery": row
                .try_get::<Option<String>, _>("portal_login_email_delivery")
                .ok()
                .flatten(),
        }),
        None => Value::Null,
    }
}

pub(super) async fn list_leads(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListLeadsQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsView) {
        return e;
    }

    if let Some(ref status) = query.status
        && !is_valid_lead_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    if let Some(ref lead_type) = query.lead_type
        && !is_valid_lead_type(lead_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid lead_type");
    }

    let include_archived = query.include_archived.unwrap_or(false);
    let search_text = query.search.unwrap_or_default().trim().to_string();
    let search_pattern = format!("%{search_text}%");
    let source_pattern = format!("%{}%", query.source.unwrap_or_default());
    let country_pattern = format!("%{}%", query.country.unwrap_or_default());
    let concierge_grid_only = lead_service_grid_only(&auth);
    let contact_search_only = concierge_grid_only || !lead_medical_visible(&auth);

    let (retention, rows_result) = tokio::join!(
        Box::pin(load_unqualified_lead_retention(&state.db)),
        Box::pin(async {
            sqlx::query(
                r#"WITH matched AS (
                       SELECT id, first_name, last_name, email, phone, source, country, citizenships,
                              date_of_birth,
                              intake_source, flow, qualification_status, compliance_status,
                              submitted_at, created_at, console_promoted_at, console_promoted_by,
                              failed_outcome_status, failed_reason, failed_processed_at, status_changed_at,
                              repeat_patient_id, portal_user_id, retention_warning_sent_at,
                              converted_patient_id
                       FROM leads
                       WHERE ($1::bool = true OR $2::text IS NOT NULL
                              OR qualification_status NOT IN ('archived', 'deleted'))
                         AND (converted_patient_id IS NULL
                              OR $1::bool = true OR $2::text = 'converted' OR $3::text <> '%%')
                         AND ($2::text IS NULL OR qualification_status = $2)
                         AND (
                            $3::text = '%%'
                            OR (
                                $9::bool = false
                                AND (
                                    search_tokens_match(concat_ws(' ',
                                         first_name, middle_name, last_name,
                                         email, phone, whatsapp_number,
                                         city, country, source,
                                         notes, message, primary_concern_text,
                                         additional_concerns, selected_program
                                       ), $10)
                                    OR (length(regexp_replace($3, '\D', '', 'g')) >= 3
                                        AND $3 !~ '[[:alpha:]]'
                                        AND phone_digits(concat_ws(' ', phone, whatsapp_number)) LIKE '%' || regexp_replace($3, '\D', '', 'g') || '%')
                                )
                            )
                            OR (
                                $9::bool = true
                                AND (
                                    search_tokens_match(concat_ws(' ',
                                         first_name, middle_name, last_name,
                                         email, phone, whatsapp_number,
                                         city, country, source
                                       ), $10)
                                    OR (length(regexp_replace($3, '\D', '', 'g')) >= 3
                                        AND $3 !~ '[[:alpha:]]'
                                        AND phone_digits(concat_ws(' ', phone, whatsapp_number)) LIKE '%' || regexp_replace($3, '\D', '', 'g') || '%')
                                )
                            )
                         )
                         AND ($4::text = '%%' OR COALESCE(source, '') ILIKE $4)
                         AND ($5::text = '%%' OR COALESCE(country, '') ILIKE $5)
                         AND ($6::text IS NULL OR intake_source = $6)
                         AND ($7::text IS NULL OR
                            CASE
                              WHEN console_promoted_at IS NOT NULL THEN 'console'
                              WHEN lower(replace(COALESCE(intake_source, ''), '-', '_')) IN ('manual', 'crm_manual', 'console') THEN 'console'
                              WHEN lower(replace(COALESCE(intake_source, ''), '-', '_')) IN ('website_contact', 'website_form', 'contact_form')
                                OR lower(replace(COALESCE(source, ''), ' ', '_')) IN ('website_contact_form', 'contact_form')
                                OR lower(COALESCE(flow, '')) = 'contact' THEN 'form'
                              WHEN lower(replace(COALESCE(intake_source, ''), '-', '_')) IN ('visitor_facade', 'website_wizard', 'wizard', 'questionnaire', 'oprosnik')
                                OR lower(replace(COALESCE(source, ''), ' ', '_')) IN ('website_wizard', 'website_questionnaire', 'visitor_facade') THEN 'questionnaire'
                              ELSE 'console'
                            END = $7)
                         AND ($8::text IS NULL OR flow = $8)
                       ORDER BY created_at DESC
                       LIMIT 2000
                   ),
                   portal_users AS (
                       SELECT DISTINCT portal_user_id AS user_id
                       FROM matched
                       WHERE portal_user_id IS NOT NULL
                   ),
                   last_logins AS (
                       SELECT tf.user_id, max(tf.created_at) AS last_login_at
                       FROM token_families tf
                       JOIN portal_users pu ON pu.user_id = tf.user_id
                       GROUP BY tf.user_id
                   ),
                   access_requests AS (
                       SELECT r.user_id, max(r.created_at) AS access_requested_at
                       FROM portal_access_requests r
                       JOIN portal_users pu ON pu.user_id = r.user_id
                       WHERE r.resolved_at IS NULL
                       GROUP BY r.user_id
                   ),
                   login_emails AS (
                       SELECT DISTINCT ON (e.lead_id, e.user_id)
                              e.lead_id, e.user_id,
                              e.created_at AS emailed_at,
                              e.delivery_status
                       FROM portal_login_emails e
                       JOIN matched m ON m.id = e.lead_id AND m.portal_user_id = e.user_id
                       WHERE e.status = 'sent'
                       ORDER BY e.lead_id, e.user_id, e.created_at DESC
                   ),
                   attachments AS (
                       SELECT a.lead_id,
                              COUNT(*) AS attachment_count,
                              COUNT(*) FILTER (WHERE a.import_refused_at IS NOT NULL)
                                  AS refused_attachment_count
                       FROM lead_attachments a
                       JOIN matched m ON m.id = a.lead_id
                       GROUP BY a.lead_id
                   ),
                   missing_identity AS (
                       SELECT DISTINCT u.lead_id
                       FROM lead_portal_uploads u
                       JOIN matched m ON m.id = u.lead_id
                       JOIN documents d ON d.id = u.document_id
                       LEFT JOIN lead_gwg_declarations g
                         ON u.kind = 'identity' AND g.lead_id = u.lead_id
                       LEFT JOIN lead_representatives r
                         ON u.kind = 'representative_identity'
                        AND r.lead_id = u.lead_id
                        AND r.contact_id = u.representative_id
                       WHERE u.kind IN ('identity', 'representative_identity')
                         AND u.withdrawn_at IS NULL
                         AND d.file_deleted_at IS NULL
                         AND (
                             (u.kind = 'identity'
                              AND (g.lead_id IS NULL
                                   OR g.id_document_number IS NULL
                                   OR g.id_valid_until IS NULL))
                             OR (u.kind = 'representative_identity'
                                 AND (r.id_document_number IS NULL
                                      OR r.id_valid_until IS NULL))
                         )
                   )
                   SELECT m.id, m.first_name, m.last_name, m.email, m.phone, m.source,
                          m.country, m.citizenships, m.date_of_birth,
                          m.intake_source, m.flow, m.qualification_status, m.compliance_status,
                          m.submitted_at, m.created_at, m.console_promoted_at, m.console_promoted_by,
                          m.failed_outcome_status, m.failed_reason, m.failed_processed_at, m.status_changed_at,
                          m.repeat_patient_id, m.portal_user_id, m.retention_warning_sent_at,
                          u.is_active AS portal_active,
                          u.password_reset_required AS portal_password_change_pending,
                          ll.last_login_at AS portal_last_login_at,
                          ar.access_requested_at AS portal_access_requested_at,
                          le.emailed_at AS portal_login_emailed_at,
                          le.delivery_status AS portal_login_email_delivery,
                          COALESCE(att.attachment_count, 0) AS attachment_count,
                          COALESCE(att.refused_attachment_count, 0) AS refused_attachment_count,
                          (mi.lead_id IS NOT NULL) AS identity_data_missing,
                          m.converted_patient_id
                   FROM matched m
                   LEFT JOIN users u ON u.id = m.portal_user_id
                   LEFT JOIN last_logins ll ON ll.user_id = m.portal_user_id
                   LEFT JOIN access_requests ar ON ar.user_id = m.portal_user_id
                   LEFT JOIN login_emails le ON le.lead_id = m.id AND le.user_id = m.portal_user_id
                   LEFT JOIN attachments att ON att.lead_id = m.id
                   LEFT JOIN missing_identity mi ON mi.lead_id = m.id
                   ORDER BY m.created_at DESC"#,
            )
            .bind(include_archived)
            .bind(query.status)
            .bind(search_pattern)
            .bind(source_pattern)
            .bind(country_pattern)
            .bind(query.intake_source)
            .bind(query.lead_type)
            .bind(query.flow)
            .bind(contact_search_only)
            .bind(&search_text)
            .fetch_all(&state.db)
            .await
        }),
    );

    match rows_result {
        Ok(rows) => {
            if rows.is_empty() {
                return Json(Vec::<Value>::new()).into_response();
            }
            let dated_ids: Vec<Uuid> = rows
                .iter()
                .filter(|row| {
                    !lead_retention_deadline_json(retention.as_ref(), row, false).is_null()
                })
                .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
                .collect();
            let lead_ids: Vec<Uuid> = if concierge_grid_only {
                Vec::new()
            } else {
                rows.iter()
                    .map(|row| row.try_get::<Uuid, _>("id").unwrap_or_default())
                    .collect()
            };
            let (outside_purge, readiness_flags, mut list_progress, mut open_requests) = match tokio::try_join!(
                Box::pin(async {
                    leads_outside_unqualified_purge(&state.db, &dated_ids)
                        .await
                        .map_err(|e| {
                            tracing::error!(error = %e, "list leads: purge exceptions");
                            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                        })
                }),
                Box::pin(async {
                    if concierge_grid_only {
                        Ok(std::collections::HashMap::new())
                    } else {
                        load_leads_conversion_readiness_flags(&state, &lead_ids).await
                    }
                }),
                Box::pin(async {
                    if concierge_grid_only {
                        Ok(std::collections::HashMap::new())
                    } else {
                        Ok(crate::routes::lead_portal_intake::load_list_progress(
                            &state.db, &lead_ids,
                        )
                        .await)
                    }
                }),
                Box::pin(async {
                    if concierge_grid_only {
                        Ok(std::collections::HashMap::new())
                    } else {
                        crate::routes::portal_requests::load_open_lead_requests(
                            &state.db, &lead_ids,
                        )
                        .await
                        .map_err(|error| {
                            tracing::error!(%error, "list leads: open portal requests");
                            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                        })
                    }
                }),
            ) {
                Ok(values) => values,
                Err(response) => return response,
            };
            let mut leads = Vec::with_capacity(rows.len());
            for r in rows {
                let lead_id = r.try_get::<Uuid, _>("id").unwrap_or_default();
                let (qualification_ready, conversion_ready) = if concierge_grid_only {
                    (false, false)
                } else {
                    let Some(flags) = readiness_flags.get(&lead_id).copied() else {
                        continue;
                    };
                    flags
                };
                let mut lead = json!({
                    "id": lead_id,
                    "first_name": r.try_get::<String, _>("first_name").unwrap_or_default(),
                    "last_name": r.try_get::<String, _>("last_name").unwrap_or_default(),
                    "email": r.try_get::<Option<String>, _>("email").unwrap_or_default(),
                    "phone": r.try_get::<Option<String>, _>("phone").unwrap_or_default(),
                    "source": r.try_get::<Option<String>, _>("source").unwrap_or_default(),
                    "country": r.try_get::<Option<String>, _>("country").unwrap_or_default(),
                    "citizenships": r.try_get::<Vec<String>, _>("citizenships").unwrap_or_default(),
                    "date_of_birth": r.try_get::<Option<chrono::NaiveDate>, _>("date_of_birth").unwrap_or_default(),
                    "intake_source": r.try_get::<Option<String>, _>("intake_source").unwrap_or_default(),
                    "flow": r.try_get::<Option<String>, _>("flow").unwrap_or_default(),
                    "lead_type": lead_type_from_origin(
                        r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("console_promoted_at")
                            .unwrap_or_default()
                            .is_some(),
                        r.try_get::<Option<String>, _>("intake_source").unwrap_or_default().as_deref(),
                        r.try_get::<Option<String>, _>("source").unwrap_or_default().as_deref(),
                        r.try_get::<Option<String>, _>("flow").unwrap_or_default().as_deref(),
                    ),
                    "console_promoted_at": r
                        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("console_promoted_at")
                        .unwrap_or_default()
                        .map(|value| value.to_rfc3339()),
                    "console_promoted_by": r.try_get::<Option<Uuid>, _>("console_promoted_by").unwrap_or_default(),
                    "qualification_status": r.try_get::<String, _>("qualification_status").unwrap_or_default(),
                    "status_changed_at": r
                        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("status_changed_at")
                        .unwrap_or_default()
                        .map(|value| value.to_rfc3339()),
                    "compliance_status": r.try_get::<String, _>("compliance_status").unwrap_or_default(),
                    "retention_deadline_at": lead_retention_deadline_json(
                        retention.as_ref(),
                        &r,
                        outside_purge.contains(&lead_id),
                    ),
                    "qualification_ready": qualification_ready,
                    "conversion_ready": conversion_ready,
                    "repeat_patient_id": r.try_get::<Option<Uuid>, _>("repeat_patient_id").unwrap_or_default(),
                    "portal_account": lead_portal_account_summary(&r),
                    "failed_outcome": {
                        "status": r
                            .try_get::<String, _>("failed_outcome_status")
                            .unwrap_or_else(|_| "none".to_string()),
                        "reason": r.try_get::<Option<String>, _>("failed_reason").unwrap_or_default(),
                        "processed_at": r
                            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("failed_processed_at")
                            .unwrap_or_default()
                            .map(|value| value.to_rfc3339()),
                    },
                    "submitted_at": r
                        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("submitted_at")
                        .unwrap_or_default()
                        .map(|v| v.to_rfc3339()),
                    "created_at": r
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                        .map(|v| v.to_rfc3339())
                        .unwrap_or_default(),
                    "attachment_count": r.try_get::<i64, _>("attachment_count").unwrap_or(0),
                    "refused_attachment_count": r.try_get::<i64, _>("refused_attachment_count").unwrap_or(0),
                    "identity_data_missing": r.try_get::<bool, _>("identity_data_missing").unwrap_or(false),
                    "converted_patient_id": r.try_get::<Option<Uuid>, _>("converted_patient_id").unwrap_or_default(),
                });
                if !lead_medical_visible(&auth)
                    && let Some(reason) = lead["failed_outcome"]["reason"].as_str()
                {
                    let code = anonymised_failure_reason(reason).to_string();
                    lead["failed_outcome"]["reason"] = json!(code);
                }
                if concierge_grid_only {
                    leads.push(lead_service_grid_projection(&lead));
                } else {
                    if let Value::Object(map) = &mut lead {
                        if let Some(progress) = list_progress.remove(&lead_id) {
                            map.insert("portal_intake".to_string(), progress);
                        }
                        map.insert(
                            "open_portal_requests".to_string(),
                            Value::Array(open_requests.remove(&lead_id).unwrap_or_default()),
                        );
                    }
                    leads.push(lead);
                }
            }
            Json(leads).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list leads");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn list_repeat_intakes(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::LeadsConvert)?;
    require_repeat_patient_access(&state, &auth, patient_id).await?;
    let rows = sqlx::query("SELECT id,created_at,updated_at,primary_concern_text FROM leads WHERE repeat_patient_id=$1 AND converted_patient_id IS NULL AND failed_outcome_status='none' ORDER BY updated_at DESC,id")
        .bind(patient_id).fetch_all(&state.db).await.map_err(|_|err(StatusCode::INTERNAL_SERVER_ERROR,"Failed to load repeat intakes"))?;
    Ok(Json(rows.iter().map(|row| json!({"id":row.get::<Uuid,_>("id"),"created_at":row.get::<chrono::DateTime<chrono::Utc>,_>("created_at"),"updated_at":row.get::<chrono::DateTime<chrono::Utc>,_>("updated_at"),"concern":row.get::<Option<String>,_>("primary_concern_text")})).collect()))
}

pub(super) async fn list_previous_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Query(query): Query<PreviousRequestsQuery>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::LeadsConvert)?;
    require_repeat_patient_access(&state, &auth, patient_id).await?;
    let rows = sqlx::query(
        "SELECT l.id, l.created_at, l.primary_concern_text, l.requested_specialties,
                o.order_number, o.date_from, o.date_to
           FROM leads l
           LEFT JOIN LATERAL (
                SELECT order_number, date_from, date_to
                  FROM orders
                 WHERE source_lead_id = l.id AND status <> 'cancelled'
                 ORDER BY created_at DESC, id
                 LIMIT 1
           ) o ON true
          WHERE (l.converted_patient_id = $1 OR l.repeat_patient_id = $1 OR l.prospect_patient_id = $1)
            AND l.id IS DISTINCT FROM $2
            AND l.qualification_status = 'converted'
            AND NULLIF(btrim(l.primary_concern_text), '') IS NOT NULL
          ORDER BY l.created_at DESC, l.id
          LIMIT 10",
    )
    .bind(patient_id)
    .bind(query.exclude_lead_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "load previous patient requests");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load previous requests",
        )
    })?;
    Ok(Json(
        rows.iter()
            .map(|row| {
                json!({
                    "id": row.get::<Uuid, _>("id"),
                    "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
                    "concern": row.get::<Option<String>, _>("primary_concern_text"),
                    "specialties": row
                        .get::<Option<Value>, _>("requested_specialties")
                        .unwrap_or_else(|| json!([])),
                    "order_number": row.get::<Option<String>, _>("order_number"),
                    "date_from": row.get::<Option<NaiveDate>, _>("date_from"),
                    "date_to": row.get::<Option<NaiveDate>, _>("date_to"),
                })
            })
            .collect(),
    ))
}

pub(super) async fn prefill_minor_repeat_representation(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let Some((birth_date, custody)) = sqlx::query_as::<_, (Option<NaiveDate>, Option<String>)>(
        r#"SELECT p.birth_date,
                  COALESCE(p.custody, (
                      SELECT g.custody
                      FROM lead_gwg_declarations g
                      JOIN leads e ON e.id = g.lead_id
                      WHERE (e.converted_patient_id = p.id OR e.repeat_patient_id = p.id)
                        AND e.qualification_status <> 'deleted'
                        AND g.custody IS NOT NULL
                      ORDER BY e.created_at DESC, e.id
                      LIMIT 1
                  )) AS custody
           FROM patients p WHERE p.id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(());
    };
    if !is_minor_on(birth_date, crate::app_time::today()) {
        return Ok(());
    }
    let relations = sqlx::query(
        r#"SELECT r.id, r.related_patient_id, r.relation_type,
                  COALESCE(NULLIF(btrim(concat_ws(' ', person.first_name, person.last_name)), ''),
                           NULLIF(btrim(r.related_name), '')) AS name,
                  COALESCE(NULLIF(btrim(r.email), ''), NULLIF(btrim(person.email), '')) AS email,
                  COALESCE(NULLIF(btrim(r.phone), ''), NULLIF(btrim(person.phone_primary), '')) AS phone,
                  COALESCE(person.birth_date, r.birth_date) AS birth_date,
                  NULLIF(btrim(r.address_supplement), '') AS address_supplement,
                  NULLIF(btrim(r.address_street), '') AS street,
                  NULLIF(btrim(r.address_zip), '') AS zip,
                  NULLIF(btrim(r.address_city), '') AS city,
                  NULLIF(btrim(r.address_country), '') AS country,
                  r.citizenships
           FROM patient_relations r
           JOIN patients child ON child.id = r.patient_id
           LEFT JOIN patients person ON person.id = r.related_patient_id
           WHERE r.patient_id = $1
             AND r.relation_type IN ('parent', 'mother', 'father', 'guardian')
           ORDER BY array_position(child.contracting_relation_ids, r.id) NULLS LAST,
                    r.is_default_payer DESC, r.created_at, r.id"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut contacts = Vec::new();
    let mut identity_documents_reused = 0usize;
    for relation in &relations {
        let Some(name) = relation.try_get::<Option<String>, _>("name")? else {
            continue;
        };
        let contact_id: Uuid = relation.try_get("id")?;
        let related_patient_id: Option<Uuid> = relation.try_get("related_patient_id")?;
        let address_supplement: Option<String> = relation.try_get("address_supplement")?;
        let street: Option<String> = relation.try_get("street")?;
        let zip: Option<String> = relation.try_get("zip")?;
        let city: Option<String> = relation.try_get("city")?;
        let country = relation
            .try_get::<Option<String>, _>("country")?
            .filter(|code| code.len() == 2 && code.chars().all(|c| c.is_ascii_uppercase()));
        let address_text = [
            address_supplement.clone(),
            street.clone(),
            [zip.clone(), city.clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
                .into(),
            relation.try_get::<Option<String>, _>("country")?,
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(", ");
        contacts.push(json!({
            "id": contact_id,
            "related_patient_id": related_patient_id,
            "name": name,
            "email": relation.try_get::<Option<String>, _>("email")?,
            "phone": relation.try_get::<Option<String>, _>("phone")?,
            "relation": relation.try_get::<String, _>("relation_type")?,
            "birth_date": relation
                .try_get::<Option<NaiveDate>, _>("birth_date")?
                .map(|date| date.format("%Y-%m-%d").to_string()),
            "address": (!address_text.is_empty()).then_some(address_text),
        }));
        if related_patient_id.is_none() {
            let (first_name, last_name) =
                crate::routes::lead_representatives::name_parts(&name, None, None);
            let citizenships = repeat_representative_citizenships(
                relation.try_get::<Vec<String>, _>("citizenships")?,
            );
            let reused: Option<bool> = sqlx::query_scalar(
                r#"INSERT INTO lead_representatives (
                       lead_id, contact_id, role, contact_origin, first_name, last_name,
                       address_supplement, street, zip, city, country, updated_by, citizenships,
                       birth_place, birth_country, id_document_type, id_document_number,
                       id_issuing_authority, id_issuing_country, id_issued_on, id_valid_until,
                       id_data_entered_by, id_data_entered_at, id_data_client_at)
                   SELECT $1, $2, 'legal_representative', 'staff', $3, $4, $13, $5, $6, $7, $8, $9, $10,
                          earlier.birth_place, earlier.birth_country,
                          CASE WHEN earlier.valid THEN earlier.id_document_type END,
                          CASE WHEN earlier.valid THEN earlier.id_document_number END,
                          CASE WHEN earlier.valid THEN earlier.id_issuing_authority END,
                          CASE WHEN earlier.valid THEN earlier.id_issuing_country END,
                          CASE WHEN earlier.valid THEN earlier.id_issued_on END,
                          CASE WHEN earlier.valid THEN earlier.id_valid_until END,
                          CASE WHEN earlier.valid THEN earlier.id_data_entered_by END,
                          CASE WHEN earlier.valid THEN earlier.id_data_entered_at END,
                          CASE WHEN earlier.valid THEN earlier.id_data_client_at END
                   FROM (SELECT 1) AS one
                   LEFT JOIN LATERAL (
                       SELECT er.birth_place, er.birth_country, er.id_document_type,
                              er.id_document_number, er.id_issuing_authority,
                              er.id_issuing_country, er.id_issued_on, er.id_valid_until,
                              er.id_data_entered_by, er.id_data_entered_at, er.id_data_client_at,
                              (er.id_document_number IS NOT NULL OR er.id_valid_until IS NOT NULL)
                              AND (er.id_valid_until IS NULL OR er.id_valid_until >= $12) AS valid
                       FROM patient_relations rel
                       JOIN lead_representatives er
                            ON er.contact_id IN (rel.id, rel.source_contact_id)
                       JOIN leads e ON e.id = er.lead_id
                       WHERE rel.id = $2 AND rel.patient_id = $11 AND e.id <> $1
                         AND (e.converted_patient_id = $11 OR e.repeat_patient_id = $11)
                         AND e.qualification_status <> 'deleted'
                         AND (er.id_document_number IS NOT NULL OR er.id_valid_until IS NOT NULL
                              OR er.birth_place IS NOT NULL)
                       ORDER BY er.id_data_entered_at DESC NULLS LAST, er.updated_at DESC,
                                e.created_at DESC
                       LIMIT 1
                   ) AS earlier ON true
                   ON CONFLICT (lead_id, contact_id) DO NOTHING
                   RETURNING id_document_number IS NOT NULL OR id_valid_until IS NOT NULL"#,
            )
            .bind(lead_id)
            .bind(contact_id)
            .bind((!first_name.is_empty()).then_some(first_name))
            .bind((!last_name.is_empty()).then_some(last_name))
            .bind(street)
            .bind(zip)
            .bind(city)
            .bind(country)
            .bind(actor)
            .bind(&citizenships)
            .bind(patient_id)
            .bind(crate::app_time::today())
            .bind(address_supplement)
            .fetch_optional(&mut **tx)
            .await?;
            if reused == Some(true) {
                identity_documents_reused += 1;
            }
        }
    }
    if !contacts.is_empty() {
        let first = &contacts[0];
        let text = |key: &str| first.get(key).and_then(Value::as_str).map(str::to_string);
        sqlx::query(
            r#"UPDATE leads
               SET trusted_contacts = $2::jsonb,
                   trusted_contact_name = $3,
                   trusted_contact_phone = $4,
                   trusted_contact_relation = $5,
                   trusted_contact_birth_date = $6,
                   trusted_contact_address = $7,
                   trusted_contact_email = $8
               WHERE id = $1"#,
        )
        .bind(lead_id)
        .bind(Value::Array(contacts.clone()))
        .bind(text("name"))
        .bind(text("phone"))
        .bind(text("relation"))
        .bind(
            text("birth_date").and_then(|value| NaiveDate::parse_from_str(&value, "%Y-%m-%d").ok()),
        )
        .bind(text("address"))
        .bind(text("email"))
        .execute(&mut **tx)
        .await?;
    }
    if let Some(custody) = &custody {
        sqlx::query(
            r#"INSERT INTO lead_gwg_declarations (lead_id, custody, updated_by, custody_set_by_staff)
               VALUES ($1, $2, $3, true)
               ON CONFLICT (lead_id) DO NOTHING"#,
        )
        .bind(lead_id)
        .bind(custody)
        .bind(actor)
        .execute(&mut **tx)
        .await?;
    }
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "prefill_repeat_intake_representatives",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({
                "patient_id": patient_id,
                "contacts": contacts.len(),
                "identity_documents_reused": identity_documents_reused,
                "custody": custody,
            }),
        ),
    )
    .await
}

pub(super) async fn prefill_repeat_identity_document(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let source: Option<String> = sqlx::query_scalar(
        r#"WITH card AS (
               SELECT CASE WHEN char_length(btrim(passport_number)) BETWEEN 1 AND 60
                           THEN btrim(passport_number) END AS number,
                      passport_expiry AS valid_until
               FROM patients WHERE id = $2
           ), earlier AS (
               SELECT g.id_document_type, g.id_document_number, g.id_issuing_authority,
                      g.id_issuing_country, g.id_issued_on, g.id_valid_until
               FROM lead_gwg_declarations g
               JOIN leads p ON p.id = g.lead_id
               WHERE p.id <> $1
                 AND (p.converted_patient_id = $2 OR p.repeat_patient_id = $2)
                 AND (g.id_document_number IS NOT NULL OR g.id_valid_until IS NOT NULL)
               ORDER BY g.id_data_entered_at DESC NULLS LAST, g.updated_at DESC, p.created_at DESC
               LIMIT 1
           ), source AS (
               SELECT card.number, card.valid_until, earlier.*,
                      (earlier.id_document_number IS NOT NULL OR earlier.id_valid_until IS NOT NULL)
                      AND (card.number IS NULL OR earlier.id_document_number IS NULL
                           OR upper(regexp_replace(card.number, '\s', '', 'g'))
                              = upper(regexp_replace(earlier.id_document_number, '\s', '', 'g')))
                          AS same_document
               FROM card LEFT JOIN earlier ON true
           ), prefill AS (
               SELECT CASE WHEN same_document THEN COALESCE(id_document_type, CASE WHEN number IS NOT NULL THEN 'passport' END)
                           WHEN number IS NOT NULL THEN 'passport' END AS document_type,
                      COALESCE(number, CASE WHEN same_document THEN id_document_number END) AS document_number,
                      CASE WHEN same_document THEN id_issuing_authority END AS authority,
                      CASE WHEN same_document THEN id_issuing_country END AS issuing_country,
                      CASE WHEN same_document THEN id_issued_on END AS issued_on,
                      COALESCE(valid_until, CASE WHEN same_document THEN id_valid_until END) AS valid_until,
                      CASE WHEN same_document THEN 'earlier_request' ELSE 'patient_card' END AS source
               FROM source
           )
           INSERT INTO lead_gwg_declarations (
               lead_id, id_document_type, id_document_number, id_issuing_authority,
               id_issuing_country, id_issued_on, id_valid_until,
               id_data_entered_by, id_data_entered_at, updated_by)
           SELECT $1, document_type, document_number, authority, issuing_country, issued_on,
                  valid_until, $3, clock_timestamp(), $3
           FROM prefill
           WHERE (document_number IS NOT NULL OR valid_until IS NOT NULL)
             -- An expired document is asked again (owner decision 2026-11-13).
             AND (valid_until IS NULL OR valid_until >= $4)
           ON CONFLICT (lead_id) DO UPDATE SET
               id_document_type = COALESCE(lead_gwg_declarations.id_document_type, EXCLUDED.id_document_type),
               id_document_number = COALESCE(lead_gwg_declarations.id_document_number, EXCLUDED.id_document_number),
               id_issuing_authority = COALESCE(lead_gwg_declarations.id_issuing_authority, EXCLUDED.id_issuing_authority),
               id_issuing_country = COALESCE(lead_gwg_declarations.id_issuing_country, EXCLUDED.id_issuing_country),
               id_issued_on = COALESCE(lead_gwg_declarations.id_issued_on, EXCLUDED.id_issued_on),
               id_valid_until = COALESCE(lead_gwg_declarations.id_valid_until, EXCLUDED.id_valid_until),
               -- Who took the data over and when follow the last change
               -- (owner decision 2026-11-13), not the first entry.
               id_data_entered_by = CASE WHEN (lead_gwg_declarations.id_document_number IS NULL AND EXCLUDED.id_document_number IS NOT NULL)
                                           OR (lead_gwg_declarations.id_valid_until IS NULL AND EXCLUDED.id_valid_until IS NOT NULL)
                                         THEN EXCLUDED.id_data_entered_by
                                         ELSE lead_gwg_declarations.id_data_entered_by END,
               id_data_entered_at = CASE WHEN (lead_gwg_declarations.id_document_number IS NULL AND EXCLUDED.id_document_number IS NOT NULL)
                                           OR (lead_gwg_declarations.id_valid_until IS NULL AND EXCLUDED.id_valid_until IS NOT NULL)
                                         THEN EXCLUDED.id_data_entered_at
                                         ELSE lead_gwg_declarations.id_data_entered_at END
           RETURNING (SELECT source FROM prefill)"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .bind(actor)
    .bind(crate::app_time::today())
    .fetch_optional(&mut **tx)
    .await?;
    let Some(source) = source else {
        return Ok(());
    };
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "prefill_repeat_intake_identity_document",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({ "patient_id": patient_id, "source": source }),
        ),
    )
    .await
}

pub(super) async fn prefill_repeat_billing(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let Some(source_lead): Option<Uuid> = sqlx::query_scalar(
        r#"SELECT d.lead_id
           FROM lead_payer_declarations d
           JOIN leads e ON e.id = d.lead_id
           WHERE d.patient_id = $2 AND d.lead_id <> $1
             AND e.converted_patient_id = $2
             AND e.qualification_status <> 'deleted'
           ORDER BY e.created_at DESC, d.updated_at DESC, d.lead_id
           LIMIT 1"#,
    )
    .bind(lead_id)
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(());
    };
    let recipient_copied = sqlx::query(
        r#"INSERT INTO lead_invoice_recipients (
               lead_id, recipient, recipient_is_payer, recipient_type, first_name, last_name,
               organisation_name, legal_form, contact_name, address_supplement, street, zip, city, country, email,
               phone, relationship_kind, relationship, payment_reason, updated_by,
               representative_contact_id, legacy_name, from_section_seven)
           SELECT $1, r.recipient, r.recipient_is_payer, r.recipient_type, r.first_name, r.last_name,
                  r.organisation_name, r.legal_form, r.contact_name, r.address_supplement, r.street, r.zip, r.city,
                  r.country, r.email, r.phone, r.relationship_kind, r.relationship,
                  r.payment_reason, $4,
                  (SELECT rel.id FROM patient_relations rel
                   WHERE rel.patient_id = $3
                     AND r.representative_contact_id IN (rel.id, rel.source_contact_id)
                   ORDER BY rel.created_at, rel.id LIMIT 1),
                  r.legacy_name, r.from_section_seven
           FROM lead_invoice_recipients r
           WHERE r.lead_id = $2
             -- A parent named as recipient must be found again.
             AND (r.representative_contact_id IS NULL OR EXISTS (
                     SELECT 1 FROM patient_relations rel
                     WHERE rel.patient_id = $3
                       AND r.representative_contact_id IN (rel.id, rel.source_contact_id)))
           ON CONFLICT (lead_id) DO NOTHING"#,
    )
    .bind(lead_id)
    .bind(source_lead)
    .bind(patient_id)
    .bind(actor)
    .execute(&mut **tx)
    .await?
    .rows_affected()
        > 0;
    let declaration_copied = sqlx::query(
        r#"INSERT INTO lead_payer_declarations (
               lead_id, payer_kind, payer_representative_id, payer_type,
               acts_on_own_account, own_account_answered, beneficial_owner_name,
               beneficial_owner_note, source_of_funds, source_of_funds_description,
               self_funds_description, self_funds_source, self_funds_entered_by,
               payment_method, payment_method_details, account_country, account_holder,
               bank_name, via_third_party, via_third_party_details, via_third_party_kind,
               payment_route_entered_by, created_by, updated_by)
           SELECT $1, d.payer_kind,
                  CASE WHEN d.payer_kind = 'representative' THEN
                      (SELECT rel.id FROM patient_relations rel
                       WHERE rel.patient_id = $3
                         AND d.payer_representative_id IN (rel.id, rel.source_contact_id)
                       ORDER BY rel.created_at, rel.id LIMIT 1)
                  END,
                  d.payer_type,
                  d.acts_on_own_account, d.own_account_answered, d.beneficial_owner_name,
                  d.beneficial_owner_note, d.source_of_funds, d.source_of_funds_description,
                  d.self_funds_description, d.self_funds_source, d.self_funds_entered_by,
                  d.payment_method, d.payment_method_details, d.account_country,
                  d.account_holder, d.bank_name, d.via_third_party, d.via_third_party_details,
                  d.via_third_party_kind, d.payment_route_entered_by, $4, $4
           FROM lead_payer_declarations d
           WHERE d.lead_id = $2
             AND (d.payer_kind = 'self'
                  OR (d.payer_kind = 'representative' AND EXISTS (
                      SELECT 1 FROM patient_relations rel
                      WHERE rel.patient_id = $3
                        AND d.payer_representative_id IN (rel.id, rel.source_contact_id))))
           ON CONFLICT (lead_id) DO NOTHING"#,
    )
    .bind(lead_id)
    .bind(source_lead)
    .bind(patient_id)
    .bind(actor)
    .execute(&mut **tx)
    .await?
    .rows_affected()
        > 0;
    if !recipient_copied && !declaration_copied {
        return Ok(());
    }
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "prefill_repeat_intake_billing",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({
                "patient_id": patient_id,
                "source_lead_id": source_lead,
                "invoice_recipient": recipient_copied,
                "payer_declaration": declaration_copied,
            }),
        ),
    )
    .await
}

pub(super) fn repeat_representative_citizenships(stored: Vec<String>) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    for code in stored {
        let code = code.trim().to_ascii_uppercase();
        if crate::services::citizenships::is_country_code(&code) && !codes.contains(&code) {
            codes.push(code);
        }
    }
    codes
}

pub(crate) async fn take_over_patient_login_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient: Uuid,
    login: Uuid,
    actor: Uuid,
) -> Result<bool, sqlx::Error> {
    use crate::routes::lead_portal_intake::PORTAL_LEAD_SQL;
    let held_elsewhere: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS(
               SELECT 1 FROM leads l
               WHERE l.portal_user_id = $1 AND l.id <> $2
                 AND ({PORTAL_LEAD_SQL}
                      OR NOT COALESCE($3::uuid = ANY(ARRAY[l.converted_patient_id,
                                                           l.repeat_patient_id,
                                                           l.prospect_patient_id]), false)))"#
    )))
    .bind(login)
    .bind(lead_id)
    .bind(patient)
    .fetch_one(&mut **tx)
    .await?;
    if held_elsewhere {
        return Ok(false);
    }
    let released: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE leads SET portal_user_id = NULL WHERE portal_user_id = $1 AND id <> $2 RETURNING id",
    )
    .bind(login)
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query("UPDATE leads SET portal_user_id = $2 WHERE id = $1")
        .bind(lead_id)
        .bind(login)
        .execute(&mut **tx)
        .await?;
    if !released.is_empty() {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "move_portal_login_to_repeat_intake",
                Some(actor),
                "lead",
                Some(lead_id),
                json!({
                    "portal_user_id": login,
                    "patient_id": patient,
                    "released_lead_ids": released,
                }),
            ),
        )
        .await?;
    }
    Ok(true)
}

pub(super) async fn create_repeat_intake(
    state: &AppState,
    auth: &AuthUser,
    patient: Uuid,
    key: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    auth.require_capability(Capability::LeadsConvert)?;
    require_repeat_patient_access(state, auth, patient).await?;
    let key =
        key.ok_or_else(|| err(StatusCode::UNPROCESSABLE_ENTITY, "Creation key is required"))?;
    let failed = |_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create repeat intake",
        )
    };
    let mut tx = state.db.begin().await.map_err(failed)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("repeat-patient:{patient}"))
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    if let Some((id, owner)) = sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        "SELECT id,repeat_patient_id FROM leads WHERE created_by=$1 AND creation_key=$2",
    )
    .bind(auth.user_id)
    .bind(key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?
    {
        if owner != Some(patient) {
            return Err(err(
                StatusCode::CONFLICT,
                "Creation key belongs to another intake",
            ));
        }
        return Ok(id);
    }
    if let Some(id) = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT l.id
           FROM leads l
           JOIN orders o ON o.source_lead_id = l.id
           WHERE l.repeat_patient_id = $1
             AND l.converted_patient_id IS NULL
             AND l.failed_outcome_status = 'none'
             AND o.intake_state = 'draft'
             AND o.status = 'active'
           ORDER BY l.updated_at DESC, l.id
           LIMIT 1"#,
    )
    .bind(patient)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?
    {
        tx.commit().await.map_err(failed)?;
        return Ok(id);
    }
    let stored_country: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(NULLIF(btrim(address_country), ''), NULLIF(btrim(residence_country), '')) FROM patients WHERE id = $1",
    )
    .bind(patient)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?
    .flatten();
    let country = lead_country_code(stored_country.as_deref());
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO leads(first_name,last_name,email,phone,source,country,primary_language,date_of_birth,legal_sex,address_supplement,street_address,city,zip_code,created_by,intake_source,intake_model,creation_key,repeat_patient_id,prospect_patient_id,citizenships)
         SELECT p.first_name,p.last_name,p.email,p.phone_primary,'manual',$4::text,p.languages[1],p.birth_date,p.gender,p.address_supplement,p.address_street,p.address_city,p.address_zip,$2,'staff_wizard','patient_first',$3,p.id,p.id,p.citizenships
         FROM patients p WHERE p.id=$1 AND p.lifecycle_status IN ('active','inactive') RETURNING id")
        .bind(patient).bind(auth.user_id).bind(key).bind(country).fetch_optional(&mut *tx).await.map_err(failed)?;
    let id = id.ok_or_else(|| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient is not available for repeat intake",
        )
    })?;
    let login: Option<Uuid> = sqlx::query_scalar(
        r#"SELECT pa.user_id
           FROM patients p
           JOIN patient_assignments pa ON pa.patient_id = p.id
           JOIN users u ON u.id = pa.user_id
           WHERE p.id = $1
             AND (p.birth_date IS NULL OR p.birth_date <= (CURRENT_DATE - INTERVAL '18 years'))
             AND pa.revoked_at IS NULL
             AND pa.source <> 'lead_guardian'
             AND u.role = 'patient'
             AND u.is_active
           ORDER BY pa.assigned_at DESC, pa.user_id DESC
           LIMIT 1"#,
    )
    .bind(patient)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    if let Some(login) = login {
        take_over_patient_login_in_tx(&mut tx, id, patient, login, auth.user_id)
            .await
            .map_err(|error| {
                tracing::error!(%error, lead_id = %id, patient_id = %patient, "carry the patient login over to a repeat intake");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create repeat intake",
                )
            })?;
    }
    prefill_minor_repeat_representation(&mut tx, id, patient, auth.user_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, lead_id = %id, patient_id = %patient, "prefill the parents of a minor's repeat intake");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create repeat intake",
            )
        })?;
    prefill_repeat_identity_document(&mut tx, id, patient, auth.user_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, lead_id = %id, patient_id = %patient, "prefill the identity document of a repeat intake");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create repeat intake",
            )
        })?;
    prefill_repeat_billing(&mut tx, id, patient, auth.user_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, lead_id = %id, patient_id = %patient, "prefill the billing of a repeat intake");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create repeat intake",
            )
        })?;
    let retention = crate::routes::patients::load_patient_clinical_retention_years(state, 30).await;
    let (case_id, _) = ensure_prospect_case(&mut tx, id, patient, auth.user_id, "", "", retention)
        .await
        .map_err(failed)?;
    let seq: i64 = sqlx::query_scalar("SELECT nextval('order_number_seq')")
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
    let contract_id: Option<Uuid> = sqlx::query_scalar(
        r#"INSERT INTO orders(order_number,patient_id,source_lead_id,case_id,created_by,intake_state,contract_id)
           VALUES($1,$2,$3,$4,$5,'draft',(
               SELECT fc.id FROM framework_contracts fc
               WHERE fc.patient_id = $2
                 AND fc.status = 'signed'
                 AND fc.signed_at IS NOT NULL
                 AND fc.terminated_at IS NULL
               ORDER BY fc.signed_at DESC, fc.created_at DESC, fc.id DESC
               LIMIT 1))
           RETURNING contract_id"#,
    )
    .bind(crate::routes::orders::gen_order_number(seq))
    .bind(patient)
    .bind(id)
    .bind(case_id)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(failed)?;
    sqlx::query("INSERT INTO workflow_lifecycle_events(entity_type,entity_id,to_stage,transition_kind,changed_by,metadata) VALUES('lead',$1,'new','created',$2,$3)")
        .bind(id).bind(auth.user_id).bind(json!({"intake_source":"staff_wizard","repeat_patient_id":patient})).execute(&mut *tx).await.map_err(failed)?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "create_repeat_intake",
            Some(auth.user_id),
            "lead",
            Some(id),
            json!({"patient_id":patient,"case_id":case_id,"inherited_contract_id":contract_id}),
        ),
    )
    .await
    .map_err(failed)?;
    tx.commit().await.map_err(failed)?;
    crate::realtime::publish_lead_event(
        state,
        Some(auth.user_id),
        "lead.created",
        id,
        json!({"intake_source":"staff_wizard","repeat_patient_id":patient}),
    )
    .await;
    Ok(id)
}
