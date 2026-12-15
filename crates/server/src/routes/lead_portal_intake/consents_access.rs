use super::*;

pub(crate) const HEALTH_CONSENT_VERSION: &str = "2026-11-02";

pub(super) const INQUIRY_CONSENT_VERSION: &str = "2026-10-03";

pub(super) const CONSENT_LANGUAGES: [&str; 3] = ["de", "ru", "en"];

pub(super) const MAX_PORTAL_UPLOADS: i64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConsentPurpose {
    HealthData,
    InquiryProcessing,
}

impl ConsentPurpose {
    pub(super) const ALL: [ConsentPurpose; 2] = [
        ConsentPurpose::HealthData,
        ConsentPurpose::InquiryProcessing,
    ];

    pub(crate) fn consent_type(self) -> &'static str {
        match self {
            ConsentPurpose::HealthData => "health_data_processing",
            ConsentPurpose::InquiryProcessing => "lead_inquiry_processing",
        }
    }

    pub(super) fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|purpose| purpose.consent_type() == value.trim())
    }

    pub(super) fn version(self) -> &'static str {
        match self {
            Self::HealthData => HEALTH_CONSENT_VERSION,
            Self::InquiryProcessing => INQUIRY_CONSENT_VERSION,
        }
    }

    pub(super) fn purpose(self) -> &'static str {
        match self {
            ConsentPurpose::HealthData => {
                "Processing of uploaded health documents to assess the request (Art. 9 (2)(a) DSGVO)"
            }
            ConsentPurpose::InquiryProcessing => {
                "Processing of the entered personal data to handle the request"
            }
        }
    }

    pub(super) fn text(self, kind: AccessKind, language: &str) -> Option<&'static str> {
        match self {
            ConsentPurpose::HealthData => health_consent_text(kind, language),
            ConsentPurpose::InquiryProcessing => inquiry_consent_text(kind, language),
        }
    }

    pub(super) fn wording(
        self,
        kind: AccessKind,
        language: &str,
        guardianship: bool,
    ) -> Option<String> {
        let text = self.text(kind, language)?;
        Some(if guardianship && kind == AccessKind::Guardian {
            guardianship_consent_text(text, language)
        } else {
            text.to_string()
        })
    }
}

pub(super) fn guardianship_consent_text(text: &str, language: &str) -> String {
    let words: &[(&str, &str)] = match language {
        "de" => &[
            (
                "Als Elternteil oder gesetzlicher Vertreter",
                "Als gesetzliche Vertretung",
            ),
            ("meines Kindes", "des von mir vertretenen Kindes"),
        ],
        "ru" => &[
            (
                "Как родитель или законный представитель",
                "Как законный представитель",
            ),
            ("моего ребёнка", "ребёнка, которого я представляю"),
        ],
        "uk" => &[
            (
                "Як батько, мати або законний представник",
                "Як законний представник",
            ),
            ("моєї дитини", "дитини, яку я представляю"),
        ],
        "en" => &[
            ("As a parent or legal guardian", "As a legal representative"),
            (
                "my child's health data",
                "the health data of the child I represent",
            ),
            ("my child's details", "the details of the child I represent"),
        ],
        _ => &[],
    };
    words
        .iter()
        .fold(text.to_string(), |text, (from, to)| text.replace(from, to))
}

pub(super) async fn under_guardianship(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(lead_representatives::load(conn, lead_id)
        .await?
        .is_some_and(|loaded| {
            loaded.representation.answers.custody() == lead_representatives::CUSTODY_GUARDIAN
        }))
}

pub(crate) fn consent_text_kind(kind: AccessKind, date_of_birth: Option<NaiveDate>) -> AccessKind {
    if kind != AccessKind::Staff {
        return kind;
    }
    if crate::routes::leads::is_minor_on(date_of_birth, crate::app_time::today()) {
        AccessKind::Guardian
    } else {
        AccessKind::Own
    }
}

pub(crate) fn inquiry_consent_text(kind: AccessKind, language: &str) -> Option<&'static str> {
    Some(match (kind, language) {
        (AccessKind::Own, "de") => {
            "Ich bin einverstanden, dass meine Angaben zur Bearbeitung meiner Anfrage verarbeitet werden."
        }
        (AccessKind::Own, "ru") => {
            "Я согласен(на), что мои данные обрабатываются для рассмотрения моего обращения."
        }
        (AccessKind::Guardian, "de") => {
            "Ich bin einverstanden, dass meine Angaben und die Angaben meines Kindes zur Bearbeitung \
             der Anfrage verarbeitet werden."
        }
        (AccessKind::Guardian, "ru") => {
            "Я согласен(на), что мои данные и данные моего ребёнка обрабатываются для рассмотрения \
             обращения."
        }
        (AccessKind::Own, "uk") => {
            "Я погоджуюся, що мої дані обробляються для розгляду мого звернення."
        }
        (AccessKind::Own, "en") => "I agree that my details are processed to handle my request.",
        (AccessKind::Guardian, "uk") => {
            "Я погоджуюся, що мої дані та дані моєї дитини обробляються для розгляду звернення."
        }
        (AccessKind::Guardian, "en") => {
            "I agree that my details and my child's details are processed to handle the request."
        }
        _ => return None,
    })
}

pub(crate) fn health_consent_text(kind: AccessKind, language: &str) -> Option<&'static str> {
    Some(match (kind, language) {
        (AccessKind::Own, "de") => {
            "Ich willige ein, dass die GMED – Agentur für Patientenbetreuung die Gesundheitsdaten, die ich in diesem Portal hochlade \
             (zum Beispiel Arztbriefe, Befunde, Bilder und Laborwerte), sowie die Beschreibung meines Anliegens verarbeitet, um meine Anfrage \
             zu prüfen und mögliche Leistungen in Deutschland vorzubereiten (Art. 9 Abs. 2 lit. a \
             DSGVO). An Kliniken, Ärztinnen und Ärzte gibt die GMED – Agentur für Patientenbetreuung diese Unterlagen erst nach einer \
             gesonderten Einwilligung weiter. Die Einwilligung ist freiwillig. Ich kann sie jederzeit \
             im Portal oder gegenüber der GMED – Agentur für Patientenbetreuung mit Wirkung für die Zukunft widerrufen; die \
             Rechtmäßigkeit der bis dahin erfolgten Verarbeitung bleibt unberührt. Kommt keine \
             Zusammenarbeit zustande, werden die Anfrage und die Unterlagen nach Ablauf der \
             angegebenen Frist gelöscht."
        }
        (AccessKind::Own, "ru") => {
            "Я даю согласие на то, чтобы GMED – Agentur für Patientenbetreuung обрабатывала данные о моём здоровье, которые я загружаю \
             в этот портал (например, выписки, заключения, снимки и анализы), а также описание моего обращения, чтобы рассмотреть мою \
             заявку и подготовить возможные услуги в Германии (ст. 9 п. 2 лит. a DSGVO). Клиникам и \
             врачам GMED – Agentur für Patientenbetreuung передаёт эти документы только после отдельного согласия. Согласие \
             добровольное. Я могу в любой момент отозвать его в портале или обратившись в GMED – Agentur für Patientenbetreuung; отзыв \
             действует на будущее и не влияет на законность обработки до отзыва. Если сотрудничество \
             не состоится, заявка и документы удаляются по истечении указанного срока."
        }
        (AccessKind::Guardian, "de") => {
            "Als Elternteil oder gesetzlicher Vertreter willige ich ein, dass die GMED – Agentur für Patientenbetreuung die \
             Gesundheitsdaten meines Kindes, die ich in diesem Portal hochlade (zum Beispiel \
             Arztbriefe, Befunde, Bilder und Laborwerte), sowie die Beschreibung des Anliegens verarbeitet, um die Anfrage zu prüfen und \
             mögliche Leistungen in Deutschland vorzubereiten (Art. 9 Abs. 2 lit. a DSGVO). An \
             Kliniken, Ärztinnen und Ärzte gibt die GMED – Agentur für Patientenbetreuung diese Unterlagen erst nach einer gesonderten \
             Einwilligung weiter. Die Einwilligung ist freiwillig. Ich kann sie jederzeit im Portal \
             oder gegenüber der GMED – Agentur für Patientenbetreuung mit Wirkung für die Zukunft widerrufen; die Rechtmäßigkeit der \
             bis dahin erfolgten Verarbeitung bleibt unberührt. Kommt keine Zusammenarbeit zustande, \
             werden die Anfrage und die Unterlagen nach Ablauf der angegebenen Frist gelöscht."
        }
        (AccessKind::Guardian, "ru") => {
            "Как родитель или законный представитель я даю согласие на то, чтобы GMED – Agentur für Patientenbetreuung обрабатывала \
             данные о здоровье моего ребёнка, которые я загружаю в этот портал (например, выписки, \
             заключения, снимки и анализы), а также описание обращения, чтобы рассмотреть заявку и подготовить возможные услуги \
             в Германии (ст. 9 п. 2 лит. a DSGVO). Клиникам и врачам GMED – Agentur für Patientenbetreuung передаёт эти документы \
             только после отдельного согласия. Согласие добровольное. Я могу в любой момент отозвать \
             его в портале или обратившись в GMED – Agentur für Patientenbetreuung; отзыв действует на будущее и не влияет на \
             законность обработки до отзыва. Если сотрудничество не состоится, заявка и документы \
             удаляются по истечении указанного срока."
        }
        (AccessKind::Own, "uk") => {
            "Я даю згоду на те, щоб GMED – Agentur für Patientenbetreuung обробляла дані про моє здоров'я, які я завантажую в цей \
             портал (наприклад, виписки, висновки, знімки та аналізи), а також опис мого звернення, щоб розглянути мою заявку й \
             підготувати можливі послуги в Німеччині (ст. 9 п. 2 літ. a DSGVO). Клінікам і лікарям \
             GMED – Agentur für Patientenbetreuung передає ці документи лише після окремої згоди. Згода добровільна. Я можу будь-коли \
             відкликати її в порталі або звернувшись до GMED – Agentur für Patientenbetreuung; відкликання діє на майбутнє і не \
             впливає на законність обробки до нього. Якщо співпраця не відбудеться, заявку та \
             документи буде видалено після закінчення зазначеного строку."
        }
        (AccessKind::Own, "en") => {
            "I consent to GMED – Agentur für Patientenbetreuung processing the health data I upload to this portal (for example \
             doctors' letters, findings, images and lab results), and the description of my concern, in order to review my request and \
             prepare possible services in Germany (Art. 9(2)(a) GDPR). GMED – Agentur für Patientenbetreuung passes these documents \
             on to clinics and doctors only after a separate consent. The consent is voluntary. I can \
             withdraw it at any time in the portal or by contacting GMED – Agentur für Patientenbetreuung, with effect for the \
             future; the lawfulness of the processing up to then is not affected. If no cooperation \
             comes about, the request and the documents are deleted when the stated deadline has \
             passed."
        }
        (AccessKind::Guardian, "uk") => {
            "Як батько, мати або законний представник я даю згоду на те, щоб GMED – Agentur für Patientenbetreuung обробляла дані про \
             здоров'я моєї дитини, які я завантажую в цей портал (наприклад, виписки, висновки, \
             знімки та аналізи), а також опис звернення, щоб розглянути заявку й підготувати можливі послуги в Німеччині \
             (ст. 9 п. 2 літ. a DSGVO). Клінікам і лікарям GMED – Agentur für Patientenbetreuung передає ці документи лише після \
             окремої згоди. Згода добровільна. Я можу будь-коли відкликати її в порталі або \
             звернувшись до GMED – Agentur für Patientenbetreuung; відкликання діє на майбутнє і не впливає на законність обробки до \
             нього. Якщо співпраця не відбудеться, заявку та документи буде видалено після закінчення \
             зазначеного строку."
        }
        (AccessKind::Guardian, "en") => {
            "As a parent or legal guardian I consent to GMED – Agentur für Patientenbetreuung processing my child's health data that \
             I upload to this portal (for example doctors' letters, findings, images and lab \
             results), and the description of the concern, in order to review the request and prepare possible services in Germany \
             (Art. 9(2)(a) GDPR). GMED – Agentur für Patientenbetreuung passes these documents on to clinics and doctors only after a \
             separate consent. The consent is voluntary. I can withdraw it at any time in the portal \
             or by contacting GMED – Agentur für Patientenbetreuung, with effect for the future; the lawfulness of the processing up \
             to then is not affected. If no cooperation comes about, the request and the documents \
             are deleted when the stated deadline has passed."
        }
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AccessKind {
    Own,
    Guardian,
    Staff,
}

impl AccessKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            AccessKind::Own => "self",
            AccessKind::Guardian => "guardian",
            AccessKind::Staff => "staff",
        }
    }

    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "self" => Some(AccessKind::Own),
            "guardian" => Some(AccessKind::Guardian),
            "staff" => Some(AccessKind::Staff),
            _ => None,
        }
    }
}

pub(crate) const PORTAL_LEAD_SQL: &str = r#"
    l.qualification_status NOT IN ('deleted', 'archived')
    AND l.converted_patient_id IS NULL
    AND COALESCE(l.failed_outcome_status, 'none') NOT IN ('delete_anonymized', 'archived')"#;

pub(crate) const OWN_LOGIN_CLOSED_SQL: &str = r#"(
    l.date_of_birth IS NOT NULL
    AND l.date_of_birth > (CURRENT_DATE - INTERVAL '18 years'))"#;

pub(crate) const GUARDIAN_ONLY: &str = "lead_request_guardian_only";

pub(crate) fn guardian_only() -> axum::response::Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({
            "error": GUARDIAN_ONLY,
            "code": GUARDIAN_ONLY,
            "message": "Only the parents or the legal guardian have access to this request",
        })),
    )
        .into_response()
}

pub(crate) async fn own_login_closed<'e, E>(
    executor: E,
    user_id: Uuid,
    lead_id: Option<Uuid>,
) -> Result<bool, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS (
               SELECT 1 FROM leads l
               WHERE l.portal_user_id = $1
                 AND ($2::uuid IS NULL OR l.id = $2)
                 AND {PORTAL_LEAD_SQL}
                 AND {OWN_LOGIN_CLOSED_SQL}
           )"#
    )))
    .bind(user_id)
    .bind(lead_id)
    .fetch_one(executor)
    .await
}

pub(super) fn lead_request_path_id(path: &str) -> Option<Option<Uuid>> {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    let rest = path.strip_prefix("/me/lead-requests/")?;
    let segment = rest.split('/').next().unwrap_or_default();
    Some(percent_decode_segment(segment).and_then(|id| Uuid::parse_str(&id).ok()))
}

pub(super) fn percent_decode_segment(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digit = |at: usize| {
                bytes
                    .get(at)
                    .and_then(|byte| char::from(*byte).to_digit(16))
            };
            let value = digit(index + 1)? * 16 + digit(index + 2)?;
            decoded.push(u8::try_from(value).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

pub(crate) async fn accessible_leads<'e, E>(
    executor: E,
    user_id: Uuid,
) -> Result<Vec<(Uuid, AccessKind)>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id, 'self' AS kind, l.created_at
           FROM leads l
           WHERE l.portal_user_id = $1 AND {PORTAL_LEAD_SQL} AND NOT {OWN_LOGIN_CLOSED_SQL}
           UNION ALL
           SELECT l.id, 'guardian' AS kind, l.created_at
           FROM lead_portal_access a
           JOIN leads l ON l.id = a.lead_id
           WHERE a.user_id = $1
             AND a.kind = 'guardian'
             AND a.revoked_at IS NULL
             AND {PORTAL_LEAD_SQL}
             AND {OWN_LOGIN_CLOSED_SQL}
           ORDER BY 3, 1"#
    )))
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let id = row.try_get::<Uuid, _>("id").ok()?;
            let kind = AccessKind::parse(&row.try_get::<String, _>("kind").ok()?)?;
            Some((id, kind))
        })
        .collect())
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct LeadVideoCallTarget {
    pub user_id: Uuid,
    pub name: String,
    pub kind: &'static str,
}

pub async fn active_lead_portal_targets<'e, E>(
    executor: E,
    lead_id: Uuid,
) -> Result<Vec<LeadVideoCallTarget>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT u.id AS user_id, COALESCE(u.name, '') AS name, 'self' AS kind, l.created_at
           FROM leads l
           JOIN users u ON u.id = l.portal_user_id
           WHERE l.id = $1
             AND u.role = 'patient'
             AND u.is_active = true
             AND {PORTAL_LEAD_SQL}
             AND NOT {OWN_LOGIN_CLOSED_SQL}
           UNION ALL
           SELECT u.id AS user_id, COALESCE(u.name, '') AS name, 'guardian' AS kind, a.created_at
           FROM lead_portal_access a
           JOIN leads l ON l.id = a.lead_id
           JOIN users u ON u.id = a.user_id
           WHERE a.lead_id = $1
             AND a.kind = 'guardian'
             AND a.revoked_at IS NULL
             AND u.role = 'patient'
             AND u.is_active = true
             AND {PORTAL_LEAD_SQL}
             AND {OWN_LOGIN_CLOSED_SQL}
           ORDER BY 4, 1"#
    )))
    .bind(lead_id)
    .fetch_all(executor)
    .await?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let user_id = row.try_get::<Uuid, _>("user_id").ok()?;
            let name = row.try_get::<String, _>("name").ok()?;
            let kind = match row.try_get::<String, _>("kind").ok()?.as_str() {
                "self" => "self",
                "guardian" => "guardian",
                _ => return None,
            };
            Some(LeadVideoCallTarget {
                user_id,
                name,
                kind,
            })
        })
        .collect())
}

pub(crate) const ARCHIVED_LEAD_SQL: &str = r#"(
    l.converted_patient_id IS NULL
    AND l.qualification_status <> 'deleted'
    AND COALESCE(l.failed_outcome_status, 'none') <> 'delete_anonymized'
    AND (l.qualification_status = 'archived'
         OR COALESCE(l.failed_outcome_status, 'none') = 'archived'))"#;

pub(crate) async fn is_lead_only_login(
    db: &gmed_db::DbPool,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let today = crate::app_time::today();
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT NOT EXISTS(
                   SELECT 1 FROM patient_assignments a
                   JOIN patients p ON p.id = a.patient_id
                   WHERE a.user_id = $1 AND a.revoked_at IS NULL
                     AND p.lifecycle_status = 'active' AND p.is_active = true
                     AND NOT (a.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                              AND p.birth_date <= ($2::date - INTERVAL '18 years')::date)
               )
               AND (
                   EXISTS(SELECT 1 FROM leads l WHERE l.portal_user_id = $1
                          AND (({PORTAL_LEAD_SQL}) OR {ARCHIVED_LEAD_SQL}))
                   OR EXISTS(
                       SELECT 1 FROM lead_portal_access a
                       JOIN leads l ON l.id = a.lead_id
                       WHERE a.user_id = $1 AND a.kind = 'guardian'
                         AND (({PORTAL_LEAD_SQL}) OR {ARCHIVED_LEAD_SQL})
                   )
               )"#
    )))
    .bind(user_id)
    .bind(today)
    .fetch_one(db)
    .await
}

pub(crate) async fn me_portal(state: &AppState, auth: &AuthUser) -> (Value, Value) {
    if auth.role != Role::Patient {
        return (Value::Null, Value::Null);
    }
    crate::routes::lead_portal_guardians::auto_link_for_login(state, auth.user_id).await;
    let lead_only = match is_lead_only_login(&state.db, auth.user_id).await {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(%error, user = %auth.user_id, "load portal mode for /me");
            false
        }
    };
    let requests = accessible_leads(&state.db, auth.user_id)
        .await
        .map(|requests| requests.len())
        .unwrap_or(0);
    (
        json!(if lead_only { "lead" } else { "patient" }),
        if requests > 0 {
            json!({ "requests": requests })
        } else {
            Value::Null
        },
    )
}

pub(crate) fn lead_portal_allows_path(path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    let within = |root: &str| {
        path == root
            || path
                .strip_prefix(root)
                .is_some_and(|tail| tail.starts_with('/'))
    };
    matches!(
        path,
        "/me"
            | "/me/password"
            | "/me/profile"
            | "/me/appearance"
            | "/me/lead-requests"
            | "/me/email-check"
    ) || path.starts_with("/me/lead-requests/")
        || path.starts_with("/me/totp")
        || path.starts_with("/auth/")
        || path.starts_with("/legal")
        || path.starts_with("/public/")
        || within("/video-calls")
        || within("/notifications")
}

pub async fn lead_portal_guard(
    State(state): State<AppState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let patient = request
        .extensions()
        .get::<AuthUser>()
        .filter(|auth| auth.role == Role::Patient)
        .map(|auth| auth.user_id);
    let Some(user_id) = patient else {
        return next.run(request).await;
    };
    match lead_request_path_id(request.uri().path()) {
        None => {}
        Some(None) => return not_found(),
        Some(Some(lead_id)) => match own_login_closed(&state.db, user_id, Some(lead_id)).await {
            Ok(true) => return guardian_only(),
            Ok(false) => {}
            Err(error) => return internal(error, "check the minor's own login"),
        },
    }
    if lead_portal_allows_path(request.uri().path()) {
        return next.run(request).await;
    }
    match is_lead_only_login(&state.db, user_id).await {
        Ok(false) => next.run(request).await,
        Ok(true) => coded(
            StatusCode::FORBIDDEN,
            "lead_portal_only",
            "Until the request is accepted, the portal offers only the request page",
            json!({}),
        ),
        Err(error) => internal(error, "check lead portal mode"),
    }
}

#[allow(clippy::result_large_err)]
pub(crate) fn require_patient(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if auth.role == Role::Patient {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "Only the patient portal uses this endpoint",
        ))
    }
}

pub(crate) fn require_cabinet_editor(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if auth.role == Role::Patient {
        return Ok(());
    }
    auth.require_capability(Capability::LeadsEdit)?;
    auth.require_capability(Capability::PatientsMedicalView)
}

pub(crate) async fn is_staff_user<'e, E>(executor: E, user_id: Uuid) -> Result<bool, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    Ok(
        sqlx::query_scalar::<_, bool>("SELECT role <> 'patient' FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(executor)
            .await?
            .unwrap_or(false),
    )
}

pub(crate) async fn lock_my_lead(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    user_id: Uuid,
) -> Result<Option<(AccessKind, PgRow)>, sqlx::Error> {
    sqlx::query("SELECT 1 FROM leads WHERE id = $1 FOR UPDATE")
        .bind(lead_id)
        .fetch_optional(&mut **tx)
        .await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT CASE
                    -- Staff fill in the form for the client; the handlers let
                    -- only staff who edit leads come this far.
                    WHEN EXISTS (SELECT 1 FROM users u WHERE u.id = $2 AND u.role <> 'patient')
                        THEN 'staff'
                    WHEN l.portal_user_id = $2 AND NOT {OWN_LOGIN_CLOSED_SQL} THEN 'self'
                    WHEN {OWN_LOGIN_CLOSED_SQL} AND EXISTS (
                        SELECT 1 FROM lead_portal_access a
                        WHERE a.lead_id = l.id AND a.user_id = $2
                          AND a.kind = 'guardian' AND a.revoked_at IS NULL
                    ) THEN 'guardian'
                  END AS access_kind,
                  {PERSONAL_DATA_COLUMNS},
                  l.created_by, l.portal_submitted_at, l.portal_field_updates,
                  {CHANGED_SINCE_SUBMIT_SQL} AS changed_since_submit
           FROM leads l
           WHERE l.id = $1 AND {PORTAL_LEAD_SQL}
           FOR UPDATE OF l"#
    )))
    .bind(lead_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.and_then(|row| {
        let kind = row
            .try_get::<Option<String>, _>("access_kind")
            .ok()
            .flatten()
            .and_then(|value| AccessKind::parse(&value))?;
        Some((kind, row))
    }))
}

pub(crate) async fn my_lead_access(
    state: &AppState,
    lead_id: Uuid,
    user_id: Uuid,
) -> Result<Option<AccessKind>, sqlx::Error> {
    if is_staff_user(&state.db, user_id).await? {
        let open: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT l.id FROM leads l WHERE l.id = $1 AND {PORTAL_LEAD_SQL}"
        )))
        .bind(lead_id)
        .fetch_optional(&state.db)
        .await?;
        return Ok(open.map(|_| AccessKind::Staff));
    }
    Ok(accessible_leads(&state.db, user_id)
        .await?
        .into_iter()
        .find(|(id, _)| *id == lead_id)
        .map(|(_, kind)| kind))
}

pub(crate) const REQUEST_ALREADY_SENT: &str = "request_already_sent";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AfterSend {
    Closed,
    FollowUp,
    IdentityCopy,
    Added,
}

pub(crate) fn request_already_sent() -> axum::response::Response {
    coded(
        StatusCode::CONFLICT,
        REQUEST_ALREADY_SENT,
        "The request is with GMED; ask your contact at GMED to change it",
        json!({}),
    )
}

pub(crate) async fn request_sent(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT portal_submitted_at IS NOT NULL FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or(false))
}

pub(crate) async fn follow_up_open(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    caller: Uuid,
) -> Result<bool, sqlx::Error> {
    let follow_up = crate::risk::cabinet::follow_up_json(conn, lead_id, caller).await?;
    Ok(follow_up["required"] == json!(true))
}

pub(crate) async fn changes_await_send(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    caller: Uuid,
    changed: bool,
) -> Result<bool, sqlx::Error> {
    Ok(changed && follow_up_open(conn, lead_id, caller).await?)
}

pub(crate) async fn refused_after_send(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    caller: Uuid,
    open: AfterSend,
) -> Result<bool, sqlx::Error> {
    if open == AfterSend::Added
        || is_staff_user(&mut *conn, caller).await?
        || !request_sent(conn, lead_id).await?
    {
        return Ok(false);
    }
    Ok(match open {
        AfterSend::Closed => true,
        AfterSend::Added => false,
        AfterSend::FollowUp => !follow_up_open(conn, lead_id, caller).await?,
        AfterSend::IdentityCopy => {
            !follow_up_open(conn, lead_id, caller).await?
                && refused_identity_uploads(&mut *conn, lead_id, crate::app_time::today())
                    .await?
                    .is_empty()
        }
    })
}

pub(crate) async fn after_send_refusal(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    caller: Uuid,
    open: AfterSend,
) -> Option<axum::response::Response> {
    match refused_after_send(conn, lead_id, caller, open).await {
        Ok(false) => None,
        Ok(true) => Some(request_already_sent()),
        Err(error) => Some(internal(error, "check the sent request")),
    }
}

pub(super) async fn retention_deadline(state: &AppState, lead_id: Uuid) -> Option<DateTime<Utc>> {
    crate::routes::leads::unqualified_lead_deletion_at(&state.db, lead_id).await
}

pub(crate) async fn health_consent_refusal(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    auth: &AuthUser,
    kind: AccessKind,
) -> Option<axum::response::Response> {
    if kind == AccessKind::Staff {
        return None;
    }
    match active_consent(
        &mut *conn,
        lead_id,
        auth.user_id,
        ConsentPurpose::HealthData,
    )
    .await
    {
        Ok(Some(_)) => None,
        Ok(None) => Some(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "health_consent_required",
            "Give consent to health data processing before going further",
            json!({ "field": "health_consent", "version": HEALTH_CONSENT_VERSION }),
        )),
        Err(error) => Some(internal(error, "load health consent")),
    }
}

pub(crate) async fn active_consent<'e, E>(
    executor: E,
    lead_id: Uuid,
    user_id: Uuid,
    purpose: ConsentPurpose,
) -> Result<Option<(Uuid, DateTime<Utc>)>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query_as::<_, (Uuid, DateTime<Utc>)>(
        r#"SELECT id, COALESCE(granted_at, created_at)
           FROM consent_records
           WHERE lead_id = $1
             -- A consent staff recorded for the client counts for every login
             -- of the request (owner decision 2026-10-29); staff filling the
             -- form see the consent any login of the request gave (QA
             -- 2026-11-10: the mother's consent showed as missing to staff).
             AND (user_id = $2 OR context ? 'recorded_by_staff'
                  OR EXISTS (SELECT 1 FROM users s WHERE s.id = $2 AND s.role <> 'patient'))
             AND consent_type = $3
             AND granted = true
             AND revoked_at IS NULL
             AND context->>'text_version' = $4
           ORDER BY granted_at DESC
           LIMIT 1"#,
    )
    .bind(lead_id)
    .bind(user_id)
    .bind(purpose.consent_type())
    .bind(purpose.version())
    .fetch_optional(executor)
    .await
}

pub(crate) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

pub(crate) fn coded(
    status: StatusCode,
    code: &str,
    message: &str,
    extra: Value,
) -> axum::response::Response {
    let mut body = json!({
        "error": status.canonical_reason().unwrap_or("error"),
        "code": code,
        "message": message,
    });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            body.insert(key.clone(), value.clone());
        }
    }
    (status, Json(body)).into_response()
}

pub(crate) fn internal(error: impl std::fmt::Display, what: &str) -> axum::response::Response {
    tracing::error!(%error, what, "lead portal intake");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
}

pub(crate) fn not_found() -> axum::response::Response {
    err(StatusCode::NOT_FOUND, "Request not found")
}
