use super::*;

struct PainRecordColumns {
    lokalisierung: Vec<String>,
    seit_wann: Vec<Option<String>>,
    ursache: Vec<Option<String>>,
    qualitaet: Vec<Option<String>>,
    kontinuitaet: Vec<Option<String>>,
    entwicklung: Vec<Option<String>>,
    nrs_aktuell: Vec<Option<i32>>,
    nrs_anfang: Vec<Option<i32>>,
    dauer_anfang: Vec<Option<String>>,
    dauer_aktuell: Vec<Option<String>>,
    ausstrahlung: Vec<Option<String>>,
    auftreten: Vec<Option<String>>,
}

impl PainRecordColumns {
    fn from_items(items: &[PainItem]) -> Self {
        let len = items.len();
        let mut columns = Self {
            lokalisierung: Vec::with_capacity(len),
            seit_wann: Vec::with_capacity(len),
            ursache: Vec::with_capacity(len),
            qualitaet: Vec::with_capacity(len),
            kontinuitaet: Vec::with_capacity(len),
            entwicklung: Vec::with_capacity(len),
            nrs_aktuell: Vec::with_capacity(len),
            nrs_anfang: Vec::with_capacity(len),
            dauer_anfang: Vec::with_capacity(len),
            dauer_aktuell: Vec::with_capacity(len),
            ausstrahlung: Vec::with_capacity(len),
            auftreten: Vec::with_capacity(len),
        };
        for item in items {
            columns.lokalisierung.push(item.lokalisierung.clone());
            columns.seit_wann.push(item.seit_wann.clone());
            columns.ursache.push(item.ursache.clone());
            columns.qualitaet.push(item.qualitaet.clone());
            columns.kontinuitaet.push(item.kontinuitaet.clone());
            columns.entwicklung.push(item.entwicklung.clone());
            columns.nrs_aktuell.push(item.nrs_aktuell);
            columns.nrs_anfang.push(item.nrs_anfang);
            columns.dauer_anfang.push(item.dauer_anfang.clone());
            columns.dauer_aktuell.push(item.dauer_aktuell.clone());
            columns.ausstrahlung.push(item.ausstrahlung.clone());
            columns.auftreten.push(item.auftreten.clone());
        }
        columns
    }
}

async fn load_patient_owned_case_section<'e, E>(
    executor: E,
    patient_id: Uuid,
    section: &str,
) -> Result<serde_json::Value, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let sql = match section {
        "pain_records" => {
            r#"SELECT COALESCE(
                   jsonb_agg((to_jsonb(entry) - 'patient_id') ORDER BY entry.sort_order, entry.created_at, entry.id),
                   '[]'::jsonb
               )
               FROM pain_records entry
               WHERE entry.patient_id = $1"#
        }
        "symptome" => {
            r#"SELECT COALESCE(
                   jsonb_agg((to_jsonb(entry) - 'patient_id') ORDER BY entry.sort_order, entry.created_at, entry.id),
                   '[]'::jsonb
               )
               FROM symptome entry
               WHERE entry.patient_id = $1"#
        }
        _ => return Ok(serde_json::json!([])),
    };
    sqlx::query_scalar(sql)
        .bind(patient_id)
        .fetch_one(executor)
        .await
}

async fn append_patient_owned_version(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    user_id: Uuid,
    section: &str,
    retention_years: i64,
    old_value: serde_json::Value,
    new_value: serde_json::Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO patient_clinical_versions
             (patient_id, changed_by, section, old_value, new_value)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(section)
    .bind(old_value)
    .bind(new_value)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE patients
         SET last_clinical_update_at = now(),
             clinical_retention_until = GREATEST(
                 COALESCE(clinical_retention_until, now()),
                 now() + ($2 * interval '1 year')
             )
         WHERE id = $1",
    )
    .bind(patient_id)
    .bind(retention_years.max(1))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn get_patient_pain_records<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) =
        require_patient_clinical_read_access(&deps, &state, &auth, patient_id).await
    {
        return response;
    }
    match load_patient_owned_case_section(&state.db, patient_id, "pain_records").await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "load patient pain records");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn save_patient_pain_records<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<ItemsWrapper<PainItem>>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) =
        require_patient_clinical_write_access(&deps, &state, &auth, patient_id).await
    {
        return response;
    }
    for item in &body.items {
        if item
            .nrs_aktuell
            .is_some_and(|value| !(0..=10).contains(&value))
            || item
                .nrs_anfang
                .is_some_and(|value| !(0..=10).contains(&value))
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "NRS values must be whole numbers from 0 to 10",
            );
        }
    }
    let retention_years = load_case_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "begin patient pain tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let old_value =
        match load_patient_owned_case_section(&mut *tx, patient_id, "pain_records").await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_id, "snapshot patient pain");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
    let default_case_id = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM cases WHERE patient_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    .ok()
    .flatten();
    if let Err(error) = sqlx::query("DELETE FROM pain_records WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %error, patient_id = %patient_id, "replace patient pain");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if !body.items.is_empty() {
        let case_ids: Vec<Option<Uuid>> = body
            .items
            .iter()
            .map(|item| item.case_id.or(default_case_id))
            .collect();
        let columns = PainRecordColumns::from_items(&body.items);
        if let Err(error) = sqlx::query(
            r#"INSERT INTO pain_records
                   (patient_id, case_id, lokalisierung, seit_wann, ursache, qualitaet,
                    kontinuitaet, entwicklung, nrs_aktuell, nrs_anfang, dauer_anfang,
                    dauer_aktuell, ausstrahlung, auftreten, sort_order)
               SELECT $1, u.case_id, u.lokalisierung, u.seit_wann, u.ursache, u.qualitaet,
                      u.kontinuitaet, u.entwicklung, u.nrs_aktuell, u.nrs_anfang,
                      u.dauer_anfang, u.dauer_aktuell, u.ausstrahlung, u.auftreten,
                      (u.ord - 1)::int4
               FROM UNNEST(
                   $2::uuid[], $3::text[], $4::text[], $5::text[], $6::text[],
                   $7::text[], $8::text[], $9::int4[], $10::int4[], $11::text[],
                   $12::text[], $13::text[], $14::text[]
               ) WITH ORDINALITY AS u(
                   case_id, lokalisierung, seit_wann, ursache, qualitaet,
                   kontinuitaet, entwicklung, nrs_aktuell, nrs_anfang,
                   dauer_anfang, dauer_aktuell, ausstrahlung, auftreten, ord
               )"#,
        )
        .bind(patient_id)
        .bind(&case_ids)
        .bind(&columns.lokalisierung)
        .bind(&columns.seit_wann)
        .bind(&columns.ursache)
        .bind(&columns.qualitaet)
        .bind(&columns.kontinuitaet)
        .bind(&columns.entwicklung)
        .bind(&columns.nrs_aktuell)
        .bind(&columns.nrs_anfang)
        .bind(&columns.dauer_anfang)
        .bind(&columns.dauer_aktuell)
        .bind(&columns.ausstrahlung)
        .bind(&columns.auftreten)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, patient_id = %patient_id, "insert patient pain");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let new_value = match load_patient_owned_case_section(&mut *tx, patient_id, "pain_records")
        .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "resnapshot patient pain");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = append_patient_owned_version(
        &mut tx,
        patient_id,
        auth.user_id,
        "pain_records",
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %error, patient_id = %patient_id, "version patient pain");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_id, "commit patient pain");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "save_patient_pain_records",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        serde_json::json!({ "count": body.items.len() }),
    ));
    realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_id,
        serde_json::json!({ "section": "pain_records" }),
    )
    .await;
    Json(serde_json::json!({ "ok": true, "count": body.items.len() })).into_response()
}

pub(super) async fn get_patient_symptoms<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) =
        require_patient_clinical_read_access(&deps, &state, &auth, patient_id).await
    {
        return response;
    }
    match load_patient_owned_case_section(&state.db, patient_id, "symptome").await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "load patient symptoms");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn save_patient_symptoms<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<ItemsWrapper<SymptomItem>>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) =
        require_patient_clinical_write_access(&deps, &state, &auth, patient_id).await
    {
        return response;
    }
    let retention_years = load_case_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "begin patient symptoms tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let old_value = match load_patient_owned_case_section(&mut *tx, patient_id, "symptome").await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "snapshot patient symptoms");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let default_case_id = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM cases WHERE patient_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    .ok()
    .flatten();
    if let Err(error) = sqlx::query("DELETE FROM symptome WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %error, patient_id = %patient_id, "replace patient symptoms");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if !body.items.is_empty() {
        let mut case_ids: Vec<Option<Uuid>> = Vec::with_capacity(body.items.len());
        let mut beschreibungen: Vec<String> = Vec::with_capacity(body.items.len());
        let mut fachrichtungen: Vec<Option<String>> = Vec::with_capacity(body.items.len());
        for item in &body.items {
            case_ids.push(item.case_id.or(default_case_id));
            beschreibungen.push(item.beschreibung.clone());
            fachrichtungen.push(item.fachrichtung.clone());
        }
        if let Err(error) = sqlx::query(
            r#"INSERT INTO symptome (patient_id, case_id, beschreibung, fachrichtung, sort_order)
               SELECT $1, u.case_id, u.beschreibung, u.fachrichtung, (u.ord - 1)::int4
               FROM UNNEST($2::uuid[], $3::text[], $4::text[]) WITH ORDINALITY
                    AS u(case_id, beschreibung, fachrichtung, ord)"#,
        )
        .bind(patient_id)
        .bind(&case_ids)
        .bind(&beschreibungen)
        .bind(&fachrichtungen)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, patient_id = %patient_id, "insert patient symptoms");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    let new_value = match load_patient_owned_case_section(&mut *tx, patient_id, "symptome").await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "resnapshot patient symptoms");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(error) = append_patient_owned_version(
        &mut tx,
        patient_id,
        auth.user_id,
        "symptoms",
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %error, patient_id = %patient_id, "version patient symptoms");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_id, "commit patient symptoms");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "save_patient_symptoms",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        serde_json::json!({ "count": body.items.len() }),
    ));
    realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_id,
        serde_json::json!({ "section": "symptoms" }),
    )
    .await;
    Json(serde_json::json!({ "ok": true, "count": body.items.len() })).into_response()
}

pub(super) async fn save_pain_records<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<ItemsWrapper<PainItem>>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    for item in &body.items {
        if item
            .nrs_aktuell
            .is_some_and(|value| !(0..=10).contains(&value))
            || item
                .nrs_anfang
                .is_some_and(|value| !(0..=10).contains(&value))
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "NRS values must be whole numbers from 0 to 10",
            );
        }
    }
    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "pain_records").await {
        Ok(value) => value.unwrap_or(serde_json::json!([])),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load pain snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin pain tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query("DELETE FROM pain_records WHERE case_id = $1")
        .bind(case_uuid)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, case_id = %case_uuid, "delete pain records");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if !body.items.is_empty() {
        let columns = PainRecordColumns::from_items(&body.items);
        if let Err(e) = sqlx::query(
            r#"INSERT INTO pain_records
                   (case_id, lokalisierung, seit_wann, ursache, qualitaet, kontinuitaet,
                    entwicklung, nrs_aktuell, nrs_anfang, dauer_anfang, dauer_aktuell,
                    ausstrahlung, auftreten, sort_order)
               SELECT $1, u.lokalisierung, u.seit_wann, u.ursache, u.qualitaet,
                      u.kontinuitaet, u.entwicklung, u.nrs_aktuell, u.nrs_anfang,
                      u.dauer_anfang, u.dauer_aktuell, u.ausstrahlung, u.auftreten,
                      (u.ord - 1)::int4
               FROM UNNEST(
                   $2::text[], $3::text[], $4::text[], $5::text[], $6::text[],
                   $7::text[], $8::int4[], $9::int4[], $10::text[], $11::text[],
                   $12::text[], $13::text[]
               ) WITH ORDINALITY AS u(
                   lokalisierung, seit_wann, ursache, qualitaet, kontinuitaet,
                   entwicklung, nrs_aktuell, nrs_anfang, dauer_anfang, dauer_aktuell,
                   ausstrahlung, auftreten, ord
               )"#,
        )
        .bind(case_uuid)
        .bind(&columns.lokalisierung)
        .bind(&columns.seit_wann)
        .bind(&columns.ursache)
        .bind(&columns.qualitaet)
        .bind(&columns.kontinuitaet)
        .bind(&columns.entwicklung)
        .bind(&columns.nrs_aktuell)
        .bind(&columns.nrs_anfang)
        .bind(&columns.dauer_anfang)
        .bind(&columns.dauer_aktuell)
        .bind(&columns.ausstrahlung)
        .bind(&columns.auftreten)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, case_id = %case_uuid, "insert pain records");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, case_id = %case_uuid, "commit pain records");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "pain_records").await {
        Ok(value) => value.unwrap_or(serde_json::json!([])),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "reload pain snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "pain_records",
        old_value,
        new_value,
    )
    .await;
    Json(serde_json::json!({"ok": true, "count": body.items.len()})).into_response()
}

pub(super) async fn save_symptome<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<ItemsWrapper<SymptomItem>>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "symptome").await {
        Ok(value) => value.unwrap_or(serde_json::json!([])),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load symptome snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin symptome tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query("DELETE FROM symptome WHERE case_id = $1")
        .bind(case_uuid)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, case_id = %case_uuid, "delete symptome");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if !body.items.is_empty() {
        let mut beschreibungen: Vec<String> = Vec::with_capacity(body.items.len());
        let mut fachrichtungen: Vec<Option<String>> = Vec::with_capacity(body.items.len());
        for item in &body.items {
            beschreibungen.push(item.beschreibung.clone());
            fachrichtungen.push(item.fachrichtung.clone());
        }
        if let Err(e) = sqlx::query(
            r#"INSERT INTO symptome (case_id, beschreibung, fachrichtung, sort_order)
               SELECT $1, u.beschreibung, u.fachrichtung, (u.ord - 1)::int4
               FROM UNNEST($2::text[], $3::text[]) WITH ORDINALITY
                    AS u(beschreibung, fachrichtung, ord)"#,
        )
        .bind(case_uuid)
        .bind(&beschreibungen)
        .bind(&fachrichtungen)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, case_id = %case_uuid, "insert symptome");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, case_id = %case_uuid, "commit symptome");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "symptome").await {
        Ok(value) => value.unwrap_or(serde_json::json!([])),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "reload symptome snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "symptome",
        old_value,
        new_value,
    )
    .await;
    Json(serde_json::json!({"ok": true, "count": body.items.len()})).into_response()
}
