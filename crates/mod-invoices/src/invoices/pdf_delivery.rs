use super::*;

pub(super) async fn load_invoice_pdf_context<D: InvoicesDeps>(
    state: &AppState,
    invoice_id: Uuid,
    deps: &D,
) -> Result<Option<InvoicePdfContext>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(error = %error, invoice_id = %invoice_id, "load invoice pdf context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load invoice PDF context",
        )
    };
    let mut conn = state.db.acquire().await.map_err(failed)?;
    load_invoice_pdf_context_on(&mut conn, invoice_id, deps)
        .await
        .map_err(failed)
}

/// The issued interim invoices of a final invoice's quote (number, gross
/// less credits): they billed part of the services, the final bills the rest
/// only. Printed on the final and noted in its e-invoice, so the document
/// and the dialog's «Фактически − Zwischenrechnung» agree (QA 2026-11-19,
/// C F10). Empty for any other invoice.
pub(super) async fn load_previous_interims(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
) -> Result<Vec<(String, Decimal)>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT COALESCE(interim.invoice_number, '') AS invoice_number,
                  interim.total_gross - interim.credited_amount AS gross
           FROM invoices final_invoice
           -- Interims of the order: a new estimate version supersedes the quote
           -- they were issued from (QA3 A S2-1).
           JOIN invoices interim ON interim.order_id = final_invoice.order_id
                                AND interim.quote_id IS NOT NULL
           WHERE final_invoice.id = $1
             AND final_invoice.invoice_type = 'final'
             AND interim.invoice_type = 'interim'
             AND interim.id <> final_invoice.id
             AND interim.released_at IS NOT NULL
             -- An interim issued after the final (a line credited on it
             -- billed again) is not part of what the final states.
             AND (final_invoice.released_at IS NULL
                  OR interim.released_at <= final_invoice.released_at)
             AND interim.status <> 'cancelled'
             AND interim.total_gross - interim.credited_amount > 0
           ORDER BY interim.release_sequence NULLS FIRST, interim.issued_at, interim.id"#,
    )
    .bind(invoice_id)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.try_get::<String, _>("invoice_number")
                    .unwrap_or_default(),
                row.try_get::<Decimal, _>("gross").unwrap_or(Decimal::ZERO),
            )
        })
        .collect())
}

/// Everything printed on the invoice, read through one connection so a
/// release can render the document inside its own transaction.
pub(super) async fn load_invoice_pdf_context_on<D: InvoicesDeps>(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
    deps: &D,
) -> Result<Option<InvoicePdfContext>, sqlx::Error> {
    let sql = format!(
        r#"SELECT i.id, i.patient_id, i.order_id, i.invoice_number, i.invoice_type, i.status,
                  i.released_at IS NOT NULL AS released,
                  i.issued_at, i.due_date, i.total_net, i.total_vat, i.total_gross,
                  i.prepayment_applied_amount, i.line_items, i.notes,
                  i.portal_visible, i.hide_amounts_from_patient, i.pdf_visible_to_patient,
                  i.service_period_from, i.service_period_to,
                  i.payment_received_on, i.payment_received_amount,
                  i.recipient_language,
                  o.order_number, i.currency, q.quote_number,
                  p.patient_id AS patient_pid, p.title, p.first_name, p.last_name,
                  p.languages,
                  {recipient_columns},
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_name') AS agency_name,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_care_of') AS agency_care_of,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_address') AS agency_address,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_phone') AS agency_phone,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_email') AS agency_email,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_website') AS agency_website,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_bank_holder') AS agency_bank_holder,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_bank_name') AS agency_bank_name,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_bank_swift') AS agency_bank_swift,
                  (SELECT value #>> '{{}}' FROM system_settings WHERE key = 'agency_bank_iban') AS agency_bank_iban,
                  {vat_id} AS agency_vat_id,
                  {tax_number} AS agency_tax_number
           FROM invoices i
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN patients p ON p.id = i.patient_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           WHERE i.id = $1"#,
        recipient_columns = document::RECIPIENT_COLUMNS,
        // The registration of the release, not of today (QA D2-09).
        vat_id = release::issued_tax_registration_sql("i", "vat_id"),
        tax_number = release::issued_tax_registration_sql("i", "tax_number"),
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };

    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let mut line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| serde_json::json!([]));
    // A draft previews the German catalogue texts its release will store
    // (`release::refresh_draft_catalog_texts`); an issued invoice prints what
    // it was issued with.
    if !row.try_get::<bool, _>("released").unwrap_or(false) {
        gmed_doc_engine::order_document_texts::germanize_legacy_catalog_lines(&mut line_items);
    }
    let languages = row
        .try_get::<Option<Vec<String>>, _>("languages")
        .unwrap_or_default()
        .unwrap_or_default();
    // One answer for the printed invoice, the e-invoice and the warning
    // before the release (QA 2026-11-10, D-01).
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let (service_period, services_not_rendered) = document::load_invoice_service_timing(
        conn,
        &invoice_type,
        row.try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        &line_items,
    )
    .await?;
    // Nothing rendered yet: the order's planned period is printed as the
    // expected one, next to the statement (owner 2026-11-17).
    let expected_service_period = match (
        services_not_rendered,
        row.try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
    ) {
        (document::ServicesNotRendered::All, Some(order_id)) => {
            document::order_planned_period(conn, order_id).await?
        }
        _ => None,
    };
    let mut deducted_advances = document::load_deducted_advances(conn, invoice_id).await?;
    let mut advance_rests = document::load_set_off_advance_rests(conn, invoice_id).await?;
    // A draft final previews the deductions and the advance rests its
    // release will set off (QA3 D S3-3).
    if deducted_advances.is_empty() && advance_rests.is_empty() {
        (deducted_advances, advance_rests) =
            final_preview::planned_draft_deductions(conn, invoice_id).await?;
    }
    let previous_interims = load_previous_interims(&mut *conn, invoice_id).await?;
    // An interim names the paid advances of its order the final sets off
    // («Покрывается авансом», QA3 A S3-8).
    let advance_cover_numbers = sqlx::query_scalar::<_, String>(
        r#"SELECT advance.invoice_number
           FROM invoices interim
           JOIN invoices advance ON advance.order_id = interim.order_id
           WHERE interim.id = $1
             AND interim.invoice_type = 'interim'
             AND advance.invoice_type = 'advance'
             AND advance.status NOT IN ('draft', 'cancelled')
             AND advance.invoice_number IS NOT NULL
             AND LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                 > COALESCE((
                     SELECT SUM(allocation.amount_gross)
                     FROM invoice_prepayment_allocations allocation
                     WHERE allocation.advance_invoice_id = advance.id
                 ), 0)
           ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#,
    )
    .bind(invoice_id)
    .fetch_all(&mut *conn)
    .await?;
    let payment_term_days = if row.try_get::<bool, _>("released").unwrap_or(false) {
        release::DEFAULT_INVOICE_PAYMENT_TERM_DAYS
    } else {
        release::load_invoice_payment_term_days(&mut *conn).await?
    };
    // A draft previews the recipient its release will freeze: the
    // Leistungsempfänger line, the declared e-mail and tax numbers.
    let recipient = document::read_recipient(
        conn,
        &row,
        patient_id,
        row.try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        deps,
    )
    .await?;
    let setting = |key: &str| {
        row.try_get::<Option<String>, _>(key)
            .unwrap_or_default()
            .filter(|value| !value.trim().is_empty())
    };
    let third_party_payer = recipient.is_third_party_payer();
    let mut pdf_lines = parse_invoice_pdf_line_items(&line_items);
    // The day each position was rendered (owner 2026-11-28). A third-party
    // payer reads categories and amounts only, no visit days.
    if !third_party_payer {
        for (line, day) in pdf_lines
            .iter_mut()
            .zip(line_dates::invoice_line_days(&mut *conn, &line_items).await?)
        {
            line.service_day = day;
        }
    }
    for (line, terms) in pdf_lines
        .iter_mut()
        .zip(line_terms::invoice_line_terms(&mut *conn, &line_items).await?)
    {
        line.exemption_reason = terms.exemption.map(|exemption| exemption.reason);
        if let Some(description) = terms.german_description {
            line.description = description;
        }
    }
    pdf_lines.sort_by_key(|line| line_dates::printed_order(line.service_day));
    if third_party_payer {
        let catalog = deps.payer_estimate_catalog_rows(&mut *conn).await?;
        for line in &mut pdf_lines {
            line.description = gmed_doc_pdfs::documents::payer_pdfs::payer_invoice_line_label(
                &line.description,
                line.is_cost_passthrough,
                line.vat_rate_value,
                &catalog,
            );
            line.comment = None;
        }
    }

    Ok(Some(InvoicePdfContext {
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        invoice_id,
        patient_id,
        invoice_number: row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default(),
        invoice_type: row.try_get::<String, _>("invoice_type").unwrap_or_default(),
        released: row.try_get::<bool, _>("released").unwrap_or(false),
        portal_visible: row.try_get::<bool, _>("portal_visible").unwrap_or(true),
        hide_amounts_from_patient: row
            .try_get::<bool, _>("hide_amounts_from_patient")
            .unwrap_or(false),
        pdf_visible_to_patient: row
            .try_get::<bool, _>("pdf_visible_to_patient")
            .unwrap_or(true),
        issued_at: row
            .try_get::<DateTime<Utc>, _>("issued_at")
            .unwrap_or_else(|_| Utc::now()),
        due_date: row
            .try_get::<Option<NaiveDate>, _>("due_date")
            .unwrap_or_default(),
        payment_term_days,
        total_net: decimal_to_string(
            row.try_get::<Decimal, _>("total_net")
                .unwrap_or(Decimal::ZERO),
        ),
        total_vat: decimal_to_string(
            row.try_get::<Decimal, _>("total_vat")
                .unwrap_or(Decimal::ZERO),
        ),
        total_gross: decimal_to_string(
            row.try_get::<Decimal, _>("total_gross")
                .unwrap_or(Decimal::ZERO),
        ),
        prepayment_applied_amount: {
            let stored = row
                .try_get::<Decimal, _>("prepayment_applied_amount")
                .unwrap_or(Decimal::ZERO);
            let released = row.try_get::<bool, _>("released").unwrap_or(false);
            let effective = if !released && stored == Decimal::ZERO && !deducted_advances.is_empty()
            {
                deducted_advances
                    .iter()
                    .flat_map(|advance| advance.rows.iter().map(|row| row.gross))
                    .sum::<Decimal>()
                    .round_cents()
            } else {
                stored
            };
            decimal_to_string(effective)
        },
        deducted_advances,
        advance_rests,
        previous_interims,
        advance_cover_numbers,
        notes: row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty() && !third_party_payer),
        patient_pid: row
            .try_get::<Option<String>, _>("patient_pid")
            .unwrap_or_default()
            .unwrap_or_default(),
        patient_name: format!(
            "{} {}",
            row.try_get::<Option<String>, _>("first_name")
                .unwrap_or_default()
                .unwrap_or_default(),
            row.try_get::<Option<String>, _>("last_name")
                .unwrap_or_default()
                .unwrap_or_default()
        )
        .trim()
        .to_string(),
        patient_title: row
            .try_get::<Option<String>, _>("title")
            .unwrap_or_default()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        recipient,
        service_period,
        services_not_rendered,
        expected_service_period,
        stated_service_period: document::StatedServicePeriod::from_columns(
            row.try_get("service_period_from").unwrap_or_default(),
            row.try_get("service_period_to").unwrap_or_default(),
        ),
        received_payment: document::ReceivedPayment::from_columns(
            row.try_get("payment_received_on").unwrap_or_default(),
            row.try_get("payment_received_amount").unwrap_or_default(),
        ),
        quote_number: row
            .try_get::<Option<String>, _>("quote_number")
            .unwrap_or_default()
            .filter(|_| invoice_bills_quote(&invoice_type, &line_items)),
        language: row
            .try_get::<Option<String>, _>("recipient_language")
            .unwrap_or_default()
            .filter(|lang| !lang.trim().is_empty() && !is_retired_document_language(lang))
            .unwrap_or_else(|| resolve_invoice_pdf_language(&languages)),
        pay_link_url: None,
        line_items: pdf_lines,
        agency: InvoicePdfAgency {
            name: setting("agency_name")
                .unwrap_or_else(|| "GMED – Agentur für Patientenbetreuung".to_string()),
            care_of: setting("agency_care_of"),
            address: setting("agency_address"),
            phone: setting("agency_phone"),
            email: setting("agency_email"),
            website: setting("agency_website"),
            bank_holder: setting("agency_bank_holder"),
            bank_name: setting("agency_bank_name"),
            bank_swift: setting("agency_bank_swift"),
            bank_iban: setting("agency_bank_iban"),
            vat_id: setting("agency_vat_id"),
            tax_number: setting("agency_tax_number"),
        },
    }))
}

pub(super) async fn download_invoice_pdf<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let Some(context) = (match load_invoice_pdf_context(&state, invoice_id, &deps).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if let Err(resp) =
        ensure_invoice_access(&state, &auth, invoice_id, context.patient_id, &deps).await
    {
        return resp;
    }

    let context = std::sync::Arc::new(context);
    let (pdf_bytes, file_name, source) = match invoice_pdf_for_download(
        &state,
        std::sync::Arc::clone(&context),
        auth.user_id,
        &deps,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    state.audit_sender.try_send(audit::domain_event(
        "download_invoice_pdf",
        Some(auth.user_id),
        "invoice",
        Some(context.invoice_id),
        serde_json::json!({
            "invoice_number": context.invoice_number,
            "source": "staff_workspace",
            "document": source,
        }),
    ));

    let disposition = gmed_doc_engine::content_disposition::inline(&file_name);

    invoice_pdf_response(pdf_bytes, disposition, source)
}

pub(super) async fn download_my_invoice_pdf<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let Some(context) = (match load_invoice_pdf_context(&state, invoice_id, &deps).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if context.patient_id != Some(patient_id) {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if !context.released || !context.portal_visible {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if context.hide_amounts_from_patient || !context.pdf_visible_to_patient {
        return err(StatusCode::FORBIDDEN, "Invoice PDF is hidden from patient");
    }

    let context = std::sync::Arc::new(context);
    let (pdf_bytes, file_name, source) = match invoice_pdf_for_download(
        &state,
        std::sync::Arc::clone(&context),
        auth.user_id,
        &deps,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    state.audit_sender.try_send(audit::domain_event(
        "download_portal_invoice_pdf",
        Some(auth.user_id),
        "invoice",
        Some(context.invoice_id),
        serde_json::json!({
            "invoice_number": context.invoice_number,
            "source": "patient_portal",
            "document": source,
        }),
    ));

    let disposition = gmed_doc_engine::content_disposition::inline(&file_name);

    invoice_pdf_response(pdf_bytes, disposition, source)
}

/// The deducted advances as the e-invoice note states them, in German like
/// the statutory texts of the XML and with the wording of the printed
/// settlement invoice: every advance invoice with its net, VAT and gross per
/// rate, then what remains of the invoice.
pub(super) fn einvoice_prepayment_note(
    advances: &[document::DeductedAdvance],
    currency: &str,
    (total_net, total_vat, total_gross): (Decimal, Decimal, Decimal),
) -> Option<String> {
    if advances.is_empty() {
        return None;
    }
    let money = |value: Decimal| format_invoice_pdf_money(&value.to_string(), currency);
    let amounts = |(net, vat, gross): (Decimal, Decimal, Decimal)| {
        format!(
            "{} {}, {} {}, {} {}",
            invoice_pdf_label("de", "column_net"),
            money(net),
            invoice_pdf_label("de", "column_vat"),
            money(vat),
            invoice_pdf_label("de", "column_gross"),
            money(gross)
        )
    };
    let mut deducted = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    let mut parts = Vec::with_capacity(advances.len() + 1);
    for advance in advances {
        let rows = advance
            .rows
            .iter()
            .map(|row| {
                deducted.0 += row.net;
                deducted.1 += row.vat;
                deducted.2 += row.gross;
                format!(
                    "{}: {}",
                    invoice_pdf_vat_group_label("de", row),
                    amounts((row.net, row.vat, row.gross))
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        parts.push(format!(
            "{}: {rows}",
            invoice_pdf_advance_reference("de", advance)
        ));
    }
    parts.push(format!(
        "{}: {}",
        invoice_pdf_label("de", "remaining_amount"),
        amounts((
            total_net - deducted.0,
            total_vat - deducted.1,
            total_gross - deducted.2
        ))
    ));
    Some(format!(
        "{} (§ 14 Abs. 5 Satz 2 UStG): {}.",
        invoice_pdf_label("de", "advances_heading"),
        parts.join(". ")
    ))
}

/// What the printed invoice says about services billed ahead of their
/// delivery (§ 14 Abs. 4 Nr. 6 UStG), as the e-invoice note: EN 16931 has a
/// delivery date and an invoicing period, but no field for "not rendered
/// yet". German, like the other notes of the XML.
pub(super) fn einvoice_service_note(not_rendered: document::ServicesNotRendered) -> Option<String> {
    let statement = invoice_pdf_label("de", "service_not_rendered");
    match not_rendered {
        document::ServicesNotRendered::None => None,
        document::ServicesNotRendered::All => Some(statement.to_string()),
        document::ServicesNotRendered::Some => Some(format!(
            "{}: {statement}",
            invoice_pdf_label("de", "service_remaining")
        )),
    }
}

/// Invoice data for the ZUGFeRD XML, read from the same rows the PDF uses.
pub(super) async fn load_einvoice<D: InvoicesDeps>(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
    deps: &D,
) -> Result<Option<zugferd::EInvoice>, sqlx::Error> {
    let sql = format!(
        r#"SELECT i.invoice_number, i.invoice_type, i.issued_at, i.created_at, i.due_date,
                  i.currency, i.total_net, i.total_vat, i.total_gross,
                  i.prepayment_applied_amount, i.line_items, i.notes, i.order_id,
                  i.service_period_from, i.service_period_to,
                  i.payment_received_on, i.payment_received_amount,
                  i.patient_id, o.order_number,
                  {recipient_columns},
                  (SELECT jsonb_object_agg(key, value #>> '{{}}') FROM system_settings
                    WHERE key LIKE 'agency\_%') AS agency,
                  {vat_id} AS issued_vat_id,
                  {tax_number} AS issued_tax_number
           FROM invoices i
           LEFT JOIN patients p ON p.id = i.patient_id
           LEFT JOIN orders o ON o.id = i.order_id
           WHERE i.id = $1"#,
        recipient_columns = document::RECIPIENT_COLUMNS,
        // The registration of the release, not of today (QA D2-09).
        vat_id = release::issued_tax_registration_sql("i", "vat_id"),
        tax_number = release::issued_tax_registration_sql("i", "tax_number"),
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    // The buyer is the recipient printed on the invoice: the payer with the
    // payer's own address, or the patient; with the e-mail and the USt-IdNr.
    // the payer declaration gives for that recipient.
    let order_id = row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();
    let recipient = document::read_recipient(
        conn,
        &row,
        row.try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        order_id,
        deps,
    )
    .await?;
    let line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| json!([]));
    // Service period, services billed ahead and deducted advances as printed
    // on the invoice.
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let (mut service_period, services_not_rendered) =
        document::load_invoice_service_timing(conn, &invoice_type, order_id, &line_items).await?;
    // The period staff set replaces the computed one, as printed; one known
    // only by its end month has no BT-73/74 days.
    if services_not_rendered != document::ServicesNotRendered::All
        && let Some(range) = document::StatedServicePeriod::from_columns(
            row.try_get("service_period_from").unwrap_or_default(),
            row.try_get("service_period_to").unwrap_or_default(),
        )
        .and_then(document::StatedServicePeriod::range)
    {
        service_period = Some(range);
    }
    let deducted_advances = document::load_deducted_advances(conn, invoice_id).await?;
    let currency = row
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let total_gross = row
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    let mut prepayment_note = einvoice_prepayment_note(
        &deducted_advances,
        &currency,
        (
            row.try_get::<Decimal, _>("total_net")
                .unwrap_or(Decimal::ZERO),
            row.try_get::<Decimal, _>("total_vat")
                .unwrap_or(Decimal::ZERO),
            total_gross,
        ),
    );

    let agency = row
        .try_get::<Option<Value>, _>("agency")
        .unwrap_or_default()
        .unwrap_or_else(|| json!({}));
    let setting = |key: &str| normalize_optional(agency.get(key).and_then(Value::as_str));
    let optional = |column: &str| {
        normalize_optional(
            row.try_get::<Option<String>, _>(column)
                .unwrap_or_default()
                .as_deref(),
        )
    };
    let decimal = |value: Option<&Value>| match value {
        Some(Value::String(text)) => Decimal::from_str(text.trim()).ok(),
        Some(Value::Number(number)) => Decimal::from_str(&number.to_string()).ok(),
        _ => None,
    };

    let (seller_street, seller_postcode, seller_city) =
        zugferd::split_german_address(&setting("agency_address").unwrap_or_default());
    // The XML says what the printed invoice says: a third party who pays
    // reads the type of each service only.
    let third_party_payer = recipient.is_third_party_payer();
    let payer_catalog = if third_party_payer {
        deps.payer_estimate_catalog_rows(&mut *conn).await?
    } else {
        Vec::new()
    };
    // Unit and exemption reason per line (QA3, `line_terms`).
    let terms = line_terms::invoice_line_terms(&mut *conn, &line_items).await?;
    // The day of each position, as the printed row states it (XML = PDF):
    // none for a third-party payer.
    let line_days = if third_party_payer {
        Vec::new()
    } else {
        line_dates::invoice_line_days(&mut *conn, &line_items).await?
    };
    let mut lines = line_items
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let terms = terms.get(index).cloned().unwrap_or_default();
            let quantity = decimal(line.get("quantity")).unwrap_or(Decimal::ONE);
            let unit_net = decimal(line.get("unit_price")).unwrap_or(Decimal::ZERO);
            let vat_rate = decimal(line.get("vat_rate")).unwrap_or(Decimal::ZERO);
            let is_cost_passthrough = gmed_shared::money::json_line_pass_through(&line);
            let description = terms.german_description.as_deref().unwrap_or_else(|| {
                line.get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            });
            // The amounts the printed invoice shows: stored, or derived per
            // line for legacy lines (`invoice_pdf_line_items`).
            let (net, vat, _) = compute_invoice_line_parts(
                quantity,
                unit_net,
                vat_rate,
                money::json_discount_percent(line),
            );
            zugferd::EInvoiceLine {
                name: if third_party_payer {
                    gmed_doc_pdfs::documents::payer_pdfs::payer_invoice_line_label(
                        description,
                        is_cost_passthrough,
                        vat_rate,
                        &payer_catalog,
                    )
                } else {
                    description.to_string()
                },
                note: line_comments::line_comment(line).filter(|_| !third_party_payer),
                service_day: line_days.get(index).copied().flatten().map(|days| days.day),
                service_day_end: line_days
                    .get(index)
                    .copied()
                    .flatten()
                    .and_then(|days| days.until),
                quantity,
                unit_net,
                line_net: decimal(line.get("line_net")).unwrap_or(net),
                line_vat: Some(decimal(line.get("line_vat")).unwrap_or(vat)),
                vat_rate,
                is_cost_passthrough,
                unit_code: zugferd::unit_code(terms.unit.as_deref()),
                // The printed position's «Rabatt» line (XML = PDF, fix-99).
                discount: zugferd::stored_line_discount(line),
                exemption: terms.exemption,
            }
        })
        .collect::<Vec<_>>();
    // XML = PDF, the order of the positions included.
    lines.sort_by_key(|line| {
        line_dates::printed_order(line.service_day.map(|day| line_dates::ServiceDays {
            day,
            until: line.service_day_end,
        }))
    });
    let issued_at = row
        .try_get::<Option<DateTime<Utc>>, _>("issued_at")
        .unwrap_or_default()
        .or(row.try_get::<DateTime<Utc>, _>("created_at").ok())
        .unwrap_or_else(Utc::now);

    // Money received before the invoice is paid already (BT-113), as the
    // printed invoice deducts it; nothing left to pay, no due date.
    // Advance rests set off at the release (owner 2026-11-17) are paid
    // already as well: the printed invoice deducts them.
    let advance_rests = document::load_set_off_advance_rests(conn, invoice_id).await?;
    if !advance_rests.is_empty() {
        let rests = advance_rests
            .iter()
            .map(|rest| {
                format!(
                    "{} {}: {}",
                    invoice_pdf_label("de", "advance_rest_set_off"),
                    rest.invoice_number.trim(),
                    format_invoice_pdf_money(&rest.amount.to_string(), &currency)
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        prepayment_note = Some(match prepayment_note {
            Some(note) => format!("{note}; {rests}"),
            None => rests,
        });
    }
    // The interim invoices that billed part of the services, as the PDF
    // names them (C F10). They are separate invoices, not prepayments: the
    // final bills only the rest, so BT-113 does not include them.
    if let Some(interims) = previous_interims_text(
        "de",
        &load_previous_interims(&mut *conn, invoice_id).await?,
        &currency,
    ) {
        prepayment_note = Some(match prepayment_note {
            Some(note) => format!("{note}; {interims}"),
            None => interims,
        });
    }
    let advances_credited = row
        .try_get::<Decimal, _>("prepayment_applied_amount")
        .unwrap_or(Decimal::ZERO)
        + advance_rests
            .iter()
            .map(|rest| rest.amount)
            .sum::<Decimal>();
    let received_payment = document::ReceivedPayment::from_columns(
        row.try_get("payment_received_on").unwrap_or_default(),
        row.try_get("payment_received_amount").unwrap_or_default(),
    );
    let received_before = received_payment.map_or(Decimal::ZERO, |received| {
        received
            .amount
            .min((total_gross - advances_credited).max(Decimal::ZERO))
    });
    // Its day (§ 14 Abs. 4 Nr. 6 UStG) and an excess, as the PDF prints them.
    let received_note = received_payment
        .map(|received| einvoice_received_note(received, received_before, &currency));
    let prepaid_amount = advances_credited + received_before;
    let due_date = if received_before > Decimal::ZERO && prepaid_amount >= total_gross {
        None
    } else {
        row.try_get("due_date").unwrap_or_default()
    };

    Ok(Some(zugferd::EInvoice {
        number: row.try_get("invoice_number").unwrap_or_default(),
        invoice_type,
        issue_date: invoice_document_date(issued_at),
        due_date,
        service_period,
        service_note: einvoice_service_note(services_not_rendered),
        currency,
        order_number: optional("order_number"),
        buyer_reference: recipient.buyer_reference.clone(),
        note: optional("notes").filter(|_| !third_party_payer),
        seller: zugferd::EInvoiceParty {
            name: setting("agency_name").unwrap_or_default(),
            address_line: seller_street,
            address_line_two: None,
            postcode: seller_postcode,
            city: seller_city,
            country_code: setting("agency_country_code").map(|code| code.to_uppercase()),
            email: setting("agency_email"),
            vat_id: optional("issued_vat_id"),
            tax_number: optional("issued_tax_number"),
        },
        buyer: {
            let (buyer_line_one, buyer_line_two) =
                zugferd::party_address_lines(recipient.street, recipient.address_supplement);
            zugferd::EInvoiceParty {
                name: recipient.name,
                address_line: buyer_line_one,
                address_line_two: buyer_line_two,
                postcode: recipient.zip,
                city: recipient.city,
                country_code: recipient.country_code,
                email: recipient.email,
                // BT-48; EN 16931 has no tax number of the buyer, so the
                // Steuernummer stays in the snapshot and out of the XML.
                vat_id: zugferd::buyer_vat_identifier(recipient.vat_id.as_deref()),
                tax_number: None,
            }
        },
        lines,
        total_gross,
        prepaid_amount,
        prepaid_invoices: deducted_advances
            .iter()
            .map(|advance| zugferd::EInvoiceReference {
                number: advance.invoice_number.clone(),
                issue_date: advance.issue_date,
            })
            .collect(),
        prepayment_note,
        received_note,
        bank_iban: setting("agency_bank_iban"),
        bank_bic: setting("agency_bank_swift"),
        bank_holder: setting("agency_bank_holder"),
        payment_terms: None,
    }))
}

/// The printed invoice, as a ZUGFeRD hybrid when the e-invoice can be built.
/// Offloads synchronous `printpdf` rendering and `lopdf` XML embedding onto
/// Tokio's blocking pool so async worker threads are never stalled.
pub(super) async fn render_invoice_pdf_on<D: InvoicesDeps>(
    conn: &mut sqlx::PgConnection,
    context: std::sync::Arc<InvoicePdfContext>,
    deps: &D,
) -> Result<Vec<u8>, &'static str> {
    let pdf_context = std::sync::Arc::clone(&context);
    let invoice_id = context.invoice_id;
    let pdf = tokio::task::spawn_blocking(move || build_invoice_pdf(&pdf_context))
        .await
        .map_err(|error| {
            tracing::error!(%error, %invoice_id, "build invoice pdf task");
            "Failed to build invoice PDF"
        })??;
    attach_zugferd_xml(conn, &context, pdf, deps).await
}

pub(super) async fn render_invoice_pdf<D: InvoicesDeps>(
    state: &AppState,
    context: std::sync::Arc<InvoicePdfContext>,
    deps: &D,
) -> Result<Vec<u8>, axum::response::Response> {
    let mut conn = state.db.acquire().await.map_err(|error| {
        tracing::error!(%error, invoice_id = %context.invoice_id, "acquire invoice pdf connection");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build invoice PDF",
        )
    })?;
    render_invoice_pdf_on(&mut conn, context, deps)
        .await
        .map_err(|message| err(StatusCode::INTERNAL_SERVER_ERROR, message))
}

/// Turns the rendered PDF into a ZUGFeRD hybrid when the invoice is released
/// and every mandatory EN 16931 field is known; otherwise the PDF stays as is.
pub(super) async fn attach_zugferd_xml<D: InvoicesDeps>(
    conn: &mut sqlx::PgConnection,
    context: &InvoicePdfContext,
    pdf: Vec<u8>,
    deps: &D,
) -> Result<Vec<u8>, &'static str> {
    if !context.released {
        return Ok(pdf);
    }
    let invoice = match load_einvoice(conn, context.invoice_id, deps).await {
        Ok(Some(invoice)) => invoice,
        Ok(None) => return Ok(pdf),
        Err(error) => {
            tracing::error!(%error, invoice_id = %context.invoice_id, "load zugferd invoice");
            return Ok(pdf);
        }
    };
    let missing = zugferd::missing_requirements(&invoice);
    if !missing.is_empty() {
        tracing::warn!(invoice_id = %context.invoice_id, ?missing, "released invoice pdf served without zugferd xml");
        return Ok(pdf);
    }
    let invoice_id = context.invoice_id;
    let invoice_number = context.invoice_number.clone();
    let issued_at = context.issued_at;
    match tokio::task::spawn_blocking(move || {
        let xml = zugferd::build_cii_xml(&invoice);
        match zugferd::embed_xml_in_pdf(&pdf, &xml, &invoice_number, issued_at) {
            Ok(hybrid) => Ok(hybrid),
            Err(error) => Err((pdf, error)),
        }
    })
    .await
    {
        Ok(Ok(hybrid)) => Ok(hybrid),
        Ok(Err((pdf, error))) => {
            tracing::error!(%error, %invoice_id, "embed zugferd xml");
            Ok(pdf)
        }
        Err(error) => {
            tracing::error!(%error, %invoice_id, "embed zugferd xml task");
            Err("Failed to build invoice PDF")
        }
    }
}

pub(super) async fn download_invoice_zugferd_xml<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let row =
        match sqlx::query("SELECT patient_id, released_at, status FROM invoices WHERE id = $1")
            .bind(invoice_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(error) => {
                tracing::error!(%error, %invoice_id, "load zugferd access context");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to build e-invoice",
                );
            }
        };
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }
    let released_at = row
        .try_get::<Option<DateTime<Utc>>, _>("released_at")
        .unwrap_or_default();
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    if released_at.is_none() || status == "draft" {
        return err(
            StatusCode::CONFLICT,
            "E-invoice is available only for released invoices",
        );
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "acquire zugferd connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            );
        }
    };
    let invoice = match load_einvoice(&mut conn, invoice_id, &deps).await {
        Ok(Some(invoice)) => invoice,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load zugferd invoice");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            );
        }
    };
    // An issued invoice's e-invoice is the XML embedded in its stored
    // document, so it cannot drift from the archived PDF.
    let stored_xml = match stored_documents::load(&mut conn, invoice_id, None).await {
        Ok(Some(document)) => match stored_documents::read_bytes(&document, &deps).await {
            Ok(bytes) => {
                match tokio::task::spawn_blocking(move || zugferd::extract_xml_from_pdf(&bytes))
                    .await
                {
                    Ok(xml) => xml,
                    Err(error) => {
                        tracing::error!(%error, %invoice_id, "extract zugferd xml task");
                        return err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to build e-invoice",
                        );
                    }
                }
            }
            Err(resp) => return resp,
        },
        Ok(None) => None,
        Err(error) => {
            tracing::error!(%error, %invoice_id, "load stored invoice document for zugferd");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            );
        }
    };
    let (xml, source) = match stored_xml {
        Some(xml) => (xml, "stored"),
        None => {
            let missing = zugferd::missing_requirements(&invoice);
            if !missing.is_empty() {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({
                        "message": format!("E-invoice is missing mandatory data: {}", missing.join(", ")),
                        "missing": missing,
                    })),
                )
                    .into_response();
            }
            (zugferd::build_cii_xml(&invoice), "live")
        }
    };
    state.audit_sender.try_send(audit::domain_event(
        "download_invoice_zugferd_xml",
        Some(auth.user_id),
        "invoice",
        Some(invoice_id),
        json!({ "invoice_number": invoice.number, "document": source }),
    ));
    let filename = invoice
        .number
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect::<String>();
    match axum::response::Response::builder()
        .header("content-type", "application/xml; charset=utf-8")
        .header(
            "content-disposition",
            format!(
                "attachment; filename=\"{filename}-{}\"",
                zugferd::ZUGFERD_XML_FILENAME
            ),
        )
        .header(INVOICE_DOCUMENT_SOURCE_HEADER, source)
        .body(Body::from(xml))
    {
        Ok(response) => response,
        Err(error) => {
            tracing::error!(%error, "build zugferd xml response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build e-invoice",
            )
        }
    }
}

/// Response header naming where a served invoice document came from:
/// `stored`, `stored-on-first-download` or `draft-preview`.
pub(super) const INVOICE_DOCUMENT_SOURCE_HEADER: &str = "x-gmed-invoice-document";

/// The PDF a download serves: the stored document of a released invoice
/// (stored now when it was released before documents were kept), or a live
/// preview of a draft that is marked as such and never stored.
pub(super) async fn invoice_pdf_for_download<D: InvoicesDeps>(
    state: &AppState,
    context: std::sync::Arc<InvoicePdfContext>,
    actor: Uuid,
    deps: &D,
) -> Result<(Vec<u8>, String, &'static str), axum::response::Response> {
    if !context.released {
        let file_name = invoice_pdf_filename(&context);
        let bytes = render_invoice_pdf(state, context, deps).await?;
        return Ok((bytes, file_name, "draft-preview"));
    }
    let mut conn = state.db.acquire().await.map_err(|error| {
        tracing::error!(%error, invoice_id = %context.invoice_id, "acquire invoice document connection");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load the invoice document",
        )
    })?;
    let (bytes, file_name, source) =
        stored_documents::released_invoice_pdf(&mut conn, context.invoice_id, actor, deps).await?;
    if source == stored_documents::InvoicePdfSource::StoredOnFirstDownload {
        write_invoice_audit(
            state,
            actor,
            "store_invoice_document",
            context.invoice_id,
            json!({
                "trigger": stored_documents::TRIGGER_FIRST_DOWNLOAD,
                "sha256": stored_documents::sha256_hex(&bytes),
                "file_name": file_name,
            }),
        )
        .await;
    }
    Ok((bytes, file_name, source.header_value()))
}

pub(super) fn invoice_pdf_response(
    pdf_bytes: Vec<u8>,
    disposition: String,
    source: &'static str,
) -> axum::response::Response {
    match axum::response::Response::builder()
        .header("content-type", "application/pdf")
        .header("content-disposition", disposition)
        .header(INVOICE_DOCUMENT_SOURCE_HEADER, source)
        .body(Body::from(pdf_bytes))
    {
        Ok(response) => response,
        Err(error) => {
            tracing::error!(error = %error, "build invoice pdf response");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build invoice PDF response",
            )
        }
    }
}
