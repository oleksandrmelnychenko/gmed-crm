use super::*;

pub(crate) use gmed_doc_pdfs::documents::payer_pdfs::payer_invoice_line_label;
#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::payer_pdfs::{
    PAPER_FORM_BLANK, PAPER_FORM_YES_NO, PAYER_COST_ESTIMATE_PRIVACY_SENTENCE,
    PAYER_COST_ESTIMATE_SOURCE_BINDING_KEY, build_patient_payer_statement_pdf,
    build_payer_cost_estimate_pdf, build_payer_cost_estimate_pdf_with_terms, payer_date_time,
    payer_estimate_catalog_label, payer_estimate_category, payer_estimate_line_amount,
    payer_estimate_rows, payer_relationship_label, payer_signature_block, payer_signer_line,
    payer_type_label, payer_yes_no, privacy_version_label,
};
#[allow(unused_imports)]
pub(super) use gmed_doc_pdfs::documents::types::{PatientPayerStatement, PayerSectionCounter};

pub(super) async fn load_payer_estimate_catalog(
    state: &AppState,
) -> Result<Vec<(String, String)>, axum::response::Response> {
    payer_estimate_catalog_rows(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "load agency service catalogue for the payer's estimate");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the service catalogue",
            )
        })
}

pub(crate) async fn payer_estimate_catalog_rows<'e>(
    executor: impl sqlx::PgExecutor<'e>,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as::<_, (String, String)>(
        "SELECT lower(btrim(service_name)), service_key FROM agency_service_catalog
         UNION ALL
         SELECT legacy.name, legacy.service_key FROM (VALUES
             ('treatment organization', 'treatment_organization'),
             ('interpreter support', 'interpreter_hours'),
             ('airport transfer coordination', 'airport_transfer'),
             ('companion support', 'concierge_companion')
         ) AS legacy(name, service_key)",
    )
    .fetch_all(executor)
    .await
}

pub(super) async fn lead_order_reference(
    state: &AppState,
    lead_id: Uuid,
    order_number: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    if let Some(number) = order_number
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(Some(number.to_string()));
    }
    sqlx::query_scalar::<_, String>(
        r#"SELECT order_number FROM orders
           WHERE source_lead_id = $1
           ORDER BY created_at DESC, id DESC
           LIMIT 1"#,
    )
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %lead_id, "load the lead's order for a payer document");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the order of the lead",
        )
    })
}

pub(super) async fn load_payer_self_disclosure(
    state: &AppState,
    lead_id: Uuid,
    paper: bool,
) -> Result<Option<crate::routes::lead_payer_link::PayerSelfDisclosure>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %lead_id, "load the payer's self-disclosure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the payer's answers",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    if crate::routes::lead_payer::representative_pays(&mut conn, Some(lead_id), None)
        .await
        .map_err(failed)?
    {
        return Err(crate::routes::lead_payer::payer_is_representative());
    }
    if paper {
        return crate::routes::lead_payer_link::paper_self_disclosure(&mut conn, lead_id)
            .await
            .map_err(failed);
    }
    crate::routes::lead_payer_link::self_disclosure(&mut conn, lead_id)
        .await
        .map_err(failed)
}

pub(super) async fn load_patient_payer_statement(
    state: &AppState,
    lead_id: Uuid,
) -> Result<PatientPayerStatement, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %lead_id, "load the statement about the payer");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the statement about the payer",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    if crate::routes::lead_payer::representative_pays(&mut conn, Some(lead_id), None)
        .await
        .map_err(failed)?
    {
        return Err(crate::routes::lead_payer::payer_is_representative());
    }
    let declaration = crate::routes::lead_payer::load_declaration(&mut conn, lead_id)
        .await
        .map_err(failed)?
        .filter(crate::routes::lead_payer::Declaration::is_third_party)
        .ok_or_else(|| {
            gwg_sheet_refusal(
                "payer_declaration_not_third_party",
                "The payer declaration names no third-party payer",
            )
        })?;
    let subject = crate::routes::lead_payer_link::package_subject(&mut conn, lead_id)
        .await
        .map_err(failed)?;
    let request_sent_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT portal_submitted_at FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(failed)?
            .flatten();
    let legal_form = crate::routes::lead_payer::payer_legal_form(&mut conn, lead_id)
        .await
        .map_err(failed)?;
    drop(conn);
    let (statements, _) =
        crate::routes::lead_portal_intake::load_identification(&state.db, lead_id)
            .await
            .map_err(failed)?;
    let organisation = declaration.is_organisation();
    let payer_name = declaration.payer_full_name(legal_form.as_deref());
    let signer = subject.as_ref().and_then(|subject| {
        let acting_for = subject.acting_for.clone().map(|name| {
            crate::routes::lead_payer::organisation_full_name(name, legal_form.as_deref())
        });
        payer_signer_line(
            subject.signer_first_name.as_deref(),
            subject.signer_last_name.as_deref(),
            acting_for.as_deref(),
            subject.signer_role.as_deref(),
        )
    });
    Ok(PatientPayerStatement {
        organisation,
        payer_type: declaration
            .payer_type
            .clone()
            .unwrap_or_else(|| crate::routes::lead_payer::PAYER_TYPE_PERSON.to_string()),
        relationship: payer_relationship_label(
            declaration.relationship_kind.as_deref(),
            declaration.relationship.as_deref(),
        ),
        contact_consent_at: declaration.contact_consent_at,
        payment_background: statements.payment_background,
        request_sent_at,
        signer: signer.or_else(|| payer_name.clone()),
        payer_name,
    })
}

pub(super) fn build_payer_self_disclosure_pdf(
    data: &crate::routes::lead_payer_link::PayerSelfDisclosure,
    patient_name: &str,
    agency: &AgencyContractSettings,
    order_number: Option<&str>,
    document_reference: &str,
) -> Result<GeneratedPdf, &'static str> {
    let (document, regular, bold) = new_admin_pdf()?;
    let mut layout = legal_document_pdf_layout(document_reference, agency, regular, bold);
    let date = |value: Option<NaiveDate>| value.map(|date| date.format("%d.%m.%Y").to_string());
    let country = |value: Option<&str>| value.map(german_document_country);
    let text = |value: Option<&String>| {
        value
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let organisation = data.organisation;
    let person_name = [data.first_name.as_deref(), data.last_name.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let representative = [
        data.representative_first_name.as_deref(),
        data.representative_last_name.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let payer_name = if organisation {
        text(data.organisation_name.as_ref()).unwrap_or_default()
    } else {
        person_name.clone()
    };
    let agency_name = Some(agency.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("GMED");
    let patient = Some(patient_name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("die Patientin / den Patienten");
    let (received_on, received_at) = payer_date_time(data.submitted_at);
    let email = text(data.confirmed_email.as_ref());
    let paper = data.paper;
    let field = |layout: &mut TreatmentPlanPdfLayout, label: &str, value: Option<&str>| {
        let value = value.map(str::trim).filter(|value| !value.is_empty());
        aml_labeled_value(
            layout,
            label,
            if paper {
                value.or(Some(PAPER_FORM_BLANK))
            } else {
                value
            },
        );
    };

    layout.text_block_centered(
        "Selbstauskunft",
        16.0,
        true,
        TreatmentPlanPdfColor::Body,
        0.0,
        1.0,
    );
    let (payer_party, payer_party_of) = if organisation {
        (
            "der zahlenden Organisation (Zahler)",
            "der zahlenden Organisation",
        )
    } else {
        ("der zahlenden Person (Zahler/in)", "der zahlenden Person")
    };
    layout.text_block_centered(
        &format!(
            "{payer_party} – freiwillige Anwendung der GwG-Sorgfaltsmaßnahmen durch GMED (kein Verpflichteter nach § 2 GwG)"
        ),
        10.0,
        false,
        TreatmentPlanPdfColor::Muted,
        0.0,
        3.0,
    );
    let channel = if data.mode == "cabinet" {
        "über das Patientenportal".to_string()
    } else if data.mode == crate::routes::lead_payer_link::SOURCE_STAFF {
        "auf Papier, von GMED erfasst".to_string()
    } else {
        match &email {
            Some(email) => {
                format!("über den gesicherten Fragebogen (bestätigte E-Mail: {email})")
            }
            None => "über den gesicherten Fragebogen".to_string(),
        }
    };
    admin_block(
        &mut layout,
        &if paper {
            format!(
                "Angaben {payer_party_of} zur Kostenübernahme für {patient} gegenüber {agency_name}, auf Papier ausgefüllt und eigenhändig unterschrieben. Bitte füllen Sie die leeren Felder aus und kreuzen Sie Zutreffendes an. Bitte legen Sie eine Kopie Ihres Ausweisdokuments bei."
            )
        } else {
            format!(
                "Angaben {payer_party_of} zur Kostenübernahme für {patient} gegenüber {agency_name}, übermittelt am {received_on} um {received_at} {channel}."
            )
        },
        0.0,
        3.0,
    );
    let payer_cell = if paper && payer_name.trim().is_empty() {
        PAPER_FORM_BLANK.to_string()
    } else {
        aml_binding_value(Some(payer_name.as_str())).to_string()
    };
    let (received_label, received_value, email_label, email_value) = if paper {
        (
            "Angaben",
            "auf Papier".to_string(),
            "E-Mail",
            PAPER_FORM_BLANK.to_string(),
        )
    } else {
        (
            "Eingang der Angaben",
            format!("{received_on} {received_at}"),
            "E-Mail (bestätigt)",
            aml_binding_value(email.as_deref()).to_string(),
        )
    };
    legal_meta_grid(
        &mut layout,
        &[
            (
                if organisation {
                    "Organisation"
                } else {
                    "Zahlende Person"
                },
                payer_cell,
            ),
            (
                "Patient/in",
                aml_binding_value(Some(patient_name)).to_string(),
            ),
            ("Auftrags-Nr.", aml_binding_value(order_number).to_string()),
            (received_label, received_value),
            (email_label, email_value),
        ],
    );

    let mut section = PayerSectionCounter(0);
    let address = gwg_address_line(
        data.address_supplement.as_deref(),
        data.street.as_deref(),
        data.zip.as_deref(),
        data.city.as_deref(),
        data.country.as_deref(),
    );
    let address = Some(address).filter(|line| !line.is_empty());
    if organisation {
        section.heading(&mut layout, "Angaben zur Organisation");
        field(&mut layout, "Firma", Some(payer_name.as_str()));
        field(&mut layout, "Art", Some(payer_type_label(&data.payer_type)));
        field(&mut layout, "Rechtsform", data.legal_form.as_deref());
        field(&mut layout, "USt-IdNr.", data.vat_id.as_deref());
        field(
            &mut layout,
            "Grund der Zahlung",
            data.payment_reason.as_deref(),
        );
        field(&mut layout, "Sitz", address.as_deref());
        field(
            &mut layout,
            "Registergericht",
            data.register_court.as_deref(),
        );
        field(
            &mut layout,
            "Registernummer",
            data.register_number.as_deref(),
        );
        field(&mut layout, "Branche", data.industry.as_deref());
        field(&mut layout, "Telefon", data.phone.as_deref());
        let representative_line = match (
            representative.is_empty(),
            text(data.representative_role.as_ref()),
        ) {
            (true, _) => None,
            (false, Some(role)) => Some(format!("{representative}, {role}")),
            (false, None) => Some(representative.clone()),
        };
        field(
            &mut layout,
            "Gesetzliche/r Vertreter/in (Funktion)",
            representative_line.as_deref(),
        );
        if !data.representative_citizenships.is_empty() {
            let citizenships = data
                .representative_citizenships
                .iter()
                .map(|code| german_document_country(code))
                .collect::<Vec<_>>()
                .join(", ");
            field(
                &mut layout,
                "Staatsangehörigkeit(en) der Vertreterin / des Vertreters",
                Some(citizenships.as_str()),
            );
        }
    } else {
        section.heading(&mut layout, "Angaben zur Person");
        field(
            &mut layout,
            "Anrede",
            data.salutation
                .as_deref()
                .map(|salutation| match salutation {
                    "mr" => "Herr",
                    "ms" => "Frau",
                    _ => "keine Angabe",
                })
                .or(paper.then_some("[  ] Herr     [  ] Frau")),
        );
        field(&mut layout, "Vor- und Nachname", Some(person_name.as_str()));
        field(&mut layout, "Frühere Namen", data.former_names.as_deref());
        field(
            &mut layout,
            "Geburtsdatum",
            date(data.date_of_birth).as_deref(),
        );
        let birth_place = match (
            text(data.birth_place.as_ref()),
            country(data.birth_country.as_deref()),
        ) {
            (Some(place), Some(country)) => Some(format!("{place} ({country})")),
            (Some(place), None) => Some(place),
            (None, country) => country,
        };
        field(&mut layout, "Geburtsort (Land)", birth_place.as_deref());
        let citizenships = data
            .citizenships
            .iter()
            .map(|code| german_document_country(code))
            .collect::<Vec<_>>()
            .join(", ");
        field(
            &mut layout,
            "Staatsangehörigkeit(en)",
            Some(citizenships.as_str()),
        );
        field(&mut layout, "Anschrift", address.as_deref());
        field(
            &mut layout,
            "Gewöhnlicher Aufenthalt (falls abweichend)",
            country(data.habitual_residence_country.as_deref()).as_deref(),
        );
        field(&mut layout, "Telefon", data.phone.as_deref());
        field(&mut layout, "Beruf", data.occupation.as_deref());
    }

    section.heading(
        &mut layout,
        if organisation {
            "Ausweisdokument der vertretungsberechtigten Person"
        } else {
            "Ausweisdokument"
        },
    );
    let register_extract = organisation && data.register_extract_on_file;
    field(
        &mut layout,
        "Art",
        if register_extract {
            Some("Handelsregisterauszug (statt Ausweis)")
        } else {
            data.id_document_type.as_deref().map(|kind| match kind {
                "passport" => "Reisepass",
                "id_card" => "Personalausweis",
                "residence_permit" => "Aufenthaltstitel",
                other => other,
            })
        },
    );
    field(&mut layout, "Nummer", data.id_document_number.as_deref());
    field(
        &mut layout,
        "Ausstellende Behörde",
        data.id_issuing_authority.as_deref(),
    );
    field(
        &mut layout,
        "Ausstellungsstaat",
        country(data.id_issuing_country.as_deref()).as_deref(),
    );
    field(
        &mut layout,
        "Ausgestellt am",
        date(data.id_issued_on).as_deref(),
    );
    field(
        &mut layout,
        "Gültig bis",
        date(data.id_valid_until).as_deref(),
    );
    field(
        &mut layout,
        if paper {
            "Kopie beigefügt"
        } else {
            "Kopie übermittelt"
        },
        Some(if register_extract {
            "ja"
        } else if paper && !data.id_copy_on_file {
            PAPER_FORM_YES_NO
        } else if data.id_copy_on_file {
            "ja"
        } else {
            "nein"
        }),
    );

    if organisation {
        section.heading(&mut layout, "Wirtschaftlich Berechtigte");
        if data.beneficial_owners.is_empty() {
            field(
                &mut layout,
                "Wirtschaftlich Berechtigte",
                (data.beneficial_owners_none == Some(true)).then_some(
                    "Keine natürliche Person hält mehr als 25 % der Anteile oder Stimmrechte.",
                ),
            );
        }
        for (index, owner) in data.beneficial_owners.iter().enumerate() {
            let address = gwg_address_line(
                owner.address_supplement.as_deref(),
                owner.street.as_deref(),
                owner.zip.as_deref(),
                owner.city.as_deref(),
                owner.country.as_deref(),
            );
            let line = [
                Some(owner.name.clone()).filter(|name| !name.is_empty()),
                date(owner.date_of_birth).map(|day| format!("geb. am {day}")),
                text(owner.birth_place.as_ref()).map(|place| format!("in {place}")),
                (!owner.citizenships.is_empty()).then(|| {
                    format!(
                        "Staatsangehörigkeit(en): {}",
                        owner
                            .citizenships
                            .iter()
                            .map(|code| german_document_country(code))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }),
                Some(address).filter(|line| !line.is_empty()),
                Some(format!(
                    "Anteil {} %",
                    owner.share_percent.replace('.', ",")
                )),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
            field(
                &mut layout,
                &format!("Wirtschaftlich Berechtigte/r {}", index + 1),
                Some(line.as_str()),
            );
        }
    }

    section.heading(&mut layout, "Beziehung zur Patientin / zum Patienten");
    field(
        &mut layout,
        "Beziehung",
        payer_relationship_label(
            data.relationship_kind.as_deref(),
            data.relationship.as_deref(),
        )
        .as_deref(),
    );

    section.heading(&mut layout, "Herkunft der Mittel");
    let sources = data.funds_sources.join(", ");
    field(&mut layout, "Herkunft der Mittel", Some(sources.as_str()));
    field(
        &mut layout,
        "Beschreibung",
        data.funds_description.as_deref(),
    );
    field(
        &mut layout,
        if paper {
            "Nachweis beigefügt"
        } else {
            "Nachweis übermittelt"
        },
        Some(if paper && !data.funds_proof_on_file {
            PAPER_FORM_YES_NO
        } else if data.funds_proof_on_file {
            "ja"
        } else {
            "nein"
        }),
    );

    section.heading(&mut layout, "Zahlungsweg");
    let route = GwgPaymentRoute::from_declaration(&data.payment_route);
    let unknown = |line: String| (!(paper && line == "keine Angabe")).then_some(line);
    let route_line = unknown(route.line());
    field(&mut layout, "Zahlungsweg", route_line.as_deref());
    let third_party_line = unknown(route.third_party_line())
        .or_else(|| paper.then(|| format!("{PAPER_FORM_YES_NO}     Angaben: {PAPER_FORM_BLANK}")));
    field(
        &mut layout,
        "Zahlung über Dritte / Zahlungsdienstleister",
        third_party_line.as_deref(),
    );

    section.heading(&mut layout, "Erklärungen");
    let high_risk_details = data
        .high_risk_country_code
        .as_deref()
        .map(|code| format!("Staat: {}", german_document_country(code)));
    let declarations: [(&str, Option<bool>, Option<&str>); 4] = if organisation {
        [
            (
                "Vertretungsberechtigte Personen oder wirtschaftlich Berechtigte sind politisch exponierte Personen",
                data.pep_self,
                data.pep_self_details.as_deref(),
            ),
            (
                "Vertretungsberechtigte Personen oder wirtschaftlich Berechtigte sind Familienmitglieder politisch exponierter Personen oder ihnen bekanntermaßen nahestehend",
                data.pep_related,
                data.pep_related_details.as_deref(),
            ),
            (
                "Bezug der vertretungsberechtigten Personen oder wirtschaftlich Berechtigten zu einem Drittstaat mit hohem Risiko",
                data.high_risk_country,
                high_risk_details.as_deref(),
            ),
            (
                "Bezug der vertretungsberechtigten Personen oder wirtschaftlich Berechtigten zu Sanktionen",
                data.sanctions_links,
                data.sanctions_links_details.as_deref(),
            ),
        ]
    } else {
        [
            (
                "Ich bin eine politisch exponierte Person",
                data.pep_self,
                data.pep_self_details.as_deref(),
            ),
            (
                "Ich bin Familienmitglied einer politisch exponierten Person oder ihr bekanntermaßen nahestehend",
                data.pep_related,
                data.pep_related_details.as_deref(),
            ),
            (
                "Bezug zu einem Drittstaat mit hohem Risiko",
                data.high_risk_country,
                high_risk_details.as_deref(),
            ),
            (
                "Bezug zu Sanktionen",
                data.sanctions_links,
                data.sanctions_links_details.as_deref(),
            ),
        ]
    };
    for (label, answer, details) in declarations {
        if answer.is_none() && label.contains("Drittstaat mit hohem Risiko") {
            continue;
        }
        let line = if paper && answer.is_none() {
            format!("{PAPER_FORM_YES_NO}     Angaben: {PAPER_FORM_BLANK}")
        } else {
            payer_yes_no(answer, details)
        };
        field(&mut layout, label, Some(line.as_str()));
    }
    admin_block(
        &mut layout,
        if organisation {
            "Wir bestätigen, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Uns ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
        } else {
            "Ich bestätige, dass die für die Bezahlung verwendeten Mittel nicht aus strafbaren Handlungen stammen. Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
        },
        0.0,
        2.0,
    );

    section.heading(&mut layout, "Datenschutz");
    let acknowledged = data.privacy_ack_at.map(|at| {
        format!(
            "Datenschutzhinweise zur Kenntnis genommen am {} (Fassung {})",
            payer_date_time(at).0,
            privacy_version_label(
                data.privacy_text_version
                    .as_deref()
                    .unwrap_or(crate::routes::lead_payer_link::PRIVACY_TEXT_VERSION)
            )
        )
    });
    let acknowledged = acknowledged.or_else(|| {
        paper.then(|| {
            format!(
                "[  ] Die Datenschutzhinweise von GMED (Fassung {}) habe ich erhalten und zur Kenntnis genommen.",
                privacy_version_label(crate::routes::lead_payer_link::PRIVACY_TEXT_VERSION)
            )
        })
    });
    field(&mut layout, "Datenschutzhinweise", acknowledged.as_deref());
    let channels = data
        .contact_channels
        .iter()
        .map(|channel| match channel.as_str() {
            "email" => "E-Mail",
            "phone" => "Telefon",
            "messenger" => "Messenger",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(", ");
    let channels = if paper && channels.is_empty() {
        "[  ] E-Mail     [  ] Telefon     [  ] Messenger".to_string()
    } else {
        channels
    };
    field(&mut layout, "Kontaktwege", Some(channels.as_str()));

    section.heading(&mut layout, "Versicherung");
    admin_block(
        &mut layout,
        if organisation {
            "Wir versichern, dass die vorstehenden Angaben vollständig und richtig sind. Ändern sie sich während der Geschäftsbeziehung, teilen wir dies GMED unverzüglich mit. Uns ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
        } else {
            "Ich versichere, dass die vorstehenden Angaben vollständig und richtig sind. Ändern sie sich während der Geschäftsbeziehung, teile ich dies GMED unverzüglich mit. Mir ist bekannt, dass GMED – Agentur für Patientenbetreuung berechtigt ist, die Zusammenarbeit abzulehnen oder zu beenden, wenn die Angaben nicht oder nur unzureichend gemacht werden."
        },
        0.0,
        2.0,
    );
    let signer = if organisation {
        payer_signer_line(
            data.representative_first_name.as_deref(),
            data.representative_last_name.as_deref(),
            Some(payer_name.as_str()),
            data.representative_role.as_deref(),
        )
    } else {
        Some(person_name).filter(|name| !name.is_empty())
    };
    payer_signature_block(
        &mut layout,
        signer.as_deref().unwrap_or("____________________"),
        organisation.then_some(payer_name.as_str()),
    );
    Ok(finalize_generated_pdf(document, layout))
}
