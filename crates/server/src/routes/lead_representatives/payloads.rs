use super::*;

pub(super) fn date_text(value: Option<NaiveDate>) -> Option<String> {
    value.map(|date| date.format("%Y-%m-%d").to_string())
}

pub(super) fn person_json(person: &Representative) -> Map<String, Value> {
    let extras = &person.extras;
    let value = json!({
        "id": person.id,
        "slot": person.slot,
        "role": person.role,
        "relation": person.relation,
        "first_name": person.first_name,
        "last_name": person.last_name,
        "date_of_birth": date_text(person.date_of_birth),
        "birth_place": extras.birth_place,
        "birth_country": extras.birth_country,
        "citizenships": extras.citizenships,
        "address_supplement": extras.address_supplement,
        "street": extras.street,
        "zip": extras.zip,
        "city": extras.city,
        "country": extras.country,
        "email": person.email,
        "phone": person.phone,
        "id_document_type": extras.id_document_type,
        "id_document_number": extras.id_document_number,
        "id_issuing_authority": extras.id_issuing_authority,
        "id_issuing_country": extras.id_issuing_country,
        "id_issued_on": date_text(extras.id_issued_on),
        "id_valid_until": date_text(extras.id_valid_until),
        "country_questions": representative_question_fields(extras),
    });
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

pub(super) fn answers_json(representation: &Representation) -> Map<String, Value> {
    let answers = &representation.answers;
    let value = if representation.minor {
        json!({
            "has_representative": null,
            "under_guardianship": null,
            "custody": answers.custody(),
            "custody_stated": answers.custody.is_some(),
        })
    } else {
        json!({
            "has_representative": answers.has_representative,
            "under_guardianship": answers.under_guardianship,
            "custody": null,
            "custody_stated": false,
        })
    };
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

pub(crate) fn portal_payload(loaded: &Loaded, user_id: Uuid) -> Value {
    let files = |person: &Representative, kind: &str| -> Vec<Value> {
        loaded
            .uploads
            .iter()
            .filter(|upload| upload.representative_id == person.id && upload.kind == kind)
            .map(|upload| {
                let mine = upload.uploaded_by == Some(user_id);
                let mut value = json!({
                    "id": upload.document_id,
                    "file_name": upload.file_name,
                    "size_bytes": upload.size_bytes,
                    "mime_type": upload.mime_type,
                    "uploaded_at": upload.uploaded_at,
                    "uploaded_by_me": mine,
                    "uploaded_by_staff": upload.by_staff,
                    "reviewed": upload.reviewed,
                    "can_delete": mine && !upload.locked,
                });
                if upload.from_patient_record {
                    value["from_patient_record"] = json!(true);
                }
                if upload.from_earlier_request {
                    value["from_earlier_request"] = json!(true);
                }
                if upload.from_other_request {
                    value["from_other_request"] = json!(true);
                }
                value
            })
            .collect()
    };
    let representatives = loaded
        .representation
        .representatives
        .iter()
        .map(|person| {
            let mut value = person_json(person);
            value.insert(
                "mine".into(),
                json!(person.login_user_ids.contains(&user_id)),
            );
            let staff_email = loaded.representation.minor && person.email_set_by_staff();
            value.insert(
                "email_locked".into(),
                json!(person.has_login() || staff_email),
            );
            value.insert(
                "email_locked_reason".into(),
                json!(if person.has_login() {
                    Some("login")
                } else if staff_email {
                    Some("staff")
                } else {
                    None
                }),
            );
            value.insert("can_remove".into(), json!(loaded.can_remove(person)));
            value.insert(
                "id_data_by_staff".into(),
                json!(person.extras.id_data_entered_at.is_some()),
            );
            value.insert(
                "identity_locked".into(),
                json!(loaded.identity_locked(person, user_id)),
            );
            value.insert(
                "identity_documents".into(),
                json!(files(person, UPLOAD_IDENTITY)),
            );
            value.insert(
                "authority_documents".into(),
                json!(files(person, UPLOAD_AUTHORITY)),
            );
            Value::Object(value)
        })
        .collect::<Vec<_>>();
    let mut payload = answers_json(&loaded.representation);
    payload.insert("document_stage".into(), json!(loaded.document_stage));
    payload.insert(
        "phase".into(),
        json!(if loaded.representation.minor && !loaded.document_stage {
            "intake"
        } else {
            "documents"
        }),
    );
    payload.insert(
        "custody_set_by_staff".into(),
        json!(loaded.representation.minor && loaded.custody_set_by_staff),
    );
    payload.insert("representatives".into(), Value::Array(representatives));
    Value::Object(payload)
}

pub(crate) fn staff_payload(loaded: &Loaded) -> Value {
    let files = |person: &Representative, kind: &str| -> Vec<Value> {
        loaded
            .uploads
            .iter()
            .filter(|upload| upload.representative_id == person.id && upload.kind == kind)
            .map(|upload| {
                let mut value = json!({
                    "id": upload.document_id,
                    "file_name": upload.file_name,
                    "mime_type": upload.mime_type,
                    "uploaded_at": upload.uploaded_at,
                    "uploaded_by_staff": upload.by_staff,
                    "reviewed": upload.reviewed,
                });
                if upload.from_patient_record {
                    value["from_patient_record"] = json!(true);
                }
                if upload.from_earlier_request {
                    value["from_earlier_request"] = json!(true);
                }
                if upload.from_other_request {
                    value["from_other_request"] = json!(true);
                }
                value
            })
            .collect()
    };
    let representatives = loaded
        .representation
        .representatives
        .iter()
        .map(|person| {
            let mut value = person_json(person);
            value.insert("has_login".into(), json!(person.has_login()));
            value.insert(
                "id_data_entered_at".into(),
                json!(person.extras.id_data_entered_at),
            );
            value.insert(
                "id_data_entered_by_name".into(),
                json!(person.extras.id_data_entered_by_name),
            );
            value.insert(
                "id_data_typed_by_client".into(),
                json!(
                    person.extras.id_data_client_at.is_some()
                        && person.extras.id_data_entered_at.is_none()
                ),
            );
            value.insert("has_data".into(), json!(person.has_data));
            value.insert(
                "contact_origin".into(),
                json!(
                    person
                        .has_data
                        .then_some(person.extras.contact_origin.as_str())
                ),
            );
            value.insert(
                "identity_documents".into(),
                json!(files(person, UPLOAD_IDENTITY)),
            );
            value.insert(
                "authority_documents".into(),
                json!(files(person, UPLOAD_AUTHORITY)),
            );
            Value::Object(value)
        })
        .collect::<Vec<_>>();
    let mut payload = answers_json(&loaded.representation);
    payload.insert("document_stage".into(), json!(loaded.document_stage));
    payload.insert(
        "phase".into(),
        json!(if loaded.representation.minor && !loaded.document_stage {
            "intake"
        } else {
            "documents"
        }),
    );
    payload.insert("representatives".into(), Value::Array(representatives));
    Value::Object(payload)
}

pub(crate) fn mask_patient_linked(loaded: &Loaded, payload: &mut Value) {
    let linked: Vec<Uuid> = loaded
        .contacts
        .iter()
        .filter(|contact| {
            contact
                .get("related_patient_id")
                .is_some_and(|id| !id.is_null())
        })
        .filter_map(entry_id)
        .collect();
    let Some(people) = payload
        .get_mut("representatives")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for person in people {
        let is_linked = person
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
            .is_some_and(|id| linked.contains(&id));
        if !is_linked {
            continue;
        }
        let Some(fields) = person.as_object_mut() else {
            continue;
        };
        for key in [
            "date_of_birth",
            "birth_place",
            "birth_country",
            "citizenships",
            "address_supplement",
            "street",
            "zip",
            "city",
            "country",
            "email",
            "phone",
            "id_document_type",
            "id_document_number",
            "id_issuing_authority",
            "id_issuing_country",
            "id_issued_on",
            "id_valid_until",
        ] {
            fields.remove(key);
        }
        fields.insert("identity_documents".into(), json!([]));
    }
}

pub(crate) fn updated_at(loaded: &Loaded, field_updates: &Value) -> Option<DateTime<Utc>> {
    let marked = field_updates
        .get(REPRESENTATION_MARKER)
        .and_then(|marker| marker.get("at"))
        .and_then(Value::as_str)
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .map(|at| at.with_timezone(&Utc));
    loaded
        .uploads
        .iter()
        .filter(|upload| {
            !upload.by_staff
                && !upload.from_earlier_request
                && !upload.from_other_request
                && !upload.from_patient_record
        })
        .filter_map(|upload| upload.uploaded_at)
        .chain(marked)
        .max()
}

pub(crate) fn marker_value(loaded: &Loaded) -> String {
    let mut value = answers_json(&loaded.representation);
    value.insert(
        "representatives".into(),
        Value::Array(
            loaded
                .representation
                .representatives
                .iter()
                .map(|person| Value::Object(person_json(person)))
                .collect(),
        ),
    );
    Value::Object(value).to_string()
}
