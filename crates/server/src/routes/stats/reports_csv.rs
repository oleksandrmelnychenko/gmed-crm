use super::*;

pub(super) async fn reports_export(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ReportsExportQuery>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::ReportsView) {
        return resp;
    }

    let section = query
        .section
        .as_deref()
        .unwrap_or("clinics")
        .trim()
        .to_lowercase();
    let role = auth.role;
    let full_access = role.has_full_access();
    let can_see_financial = role.can_see_financial_data();
    let taxonomy_filter = ReportTaxonomyFilter::new(query.taxonomy_node_id, query.taxonomy_code);

    let (filename, csv_result) = match section.as_str() {
        "clinics"
            if full_access
                || matches!(
                    role,
                    Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
                ) =>
        {
            (
                "clinic-report.csv",
                load_report_clinics(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map(export_clinics_csv),
            )
        }
        "countries"
            if full_access
                || matches!(
                    role,
                    Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Sales
                ) =>
        {
            (
                "country-report.csv",
                load_report_countries(&state, can_see_financial)
                    .await
                    .map(export_countries_csv),
            )
        }
        "service_types"
            if full_access
                || matches!(
                    role,
                    Role::Ceo
                        | Role::CeoAssistant
                        | Role::PatientManager
                        | Role::Billing
                        | Role::Sales
                ) =>
        {
            (
                "service-type-report.csv",
                load_report_service_types(&state, can_see_financial)
                    .await
                    .map(export_service_types_csv),
            )
        }
        "medical_providers"
            if full_access
                || matches!(
                    role,
                    Role::Ceo
                        | Role::CeoAssistant
                        | Role::PatientManager
                        | Role::Billing
                        | Role::Sales
                ) =>
        {
            (
                "medical-provider-report.csv",
                load_report_medical_providers(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map(export_medical_providers_csv),
            )
        }
        "provider_costs"
            if full_access
                || matches!(
                    role,
                    Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
                ) =>
        {
            (
                "provider-cost-report.csv",
                load_report_provider_costs(&state, query.provider_id, &taxonomy_filter)
                    .await
                    .map(export_provider_costs_csv),
            )
        }
        "doctors"
            if full_access
                || matches!(
                    role,
                    Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
                ) =>
        {
            (
                "doctor-report.csv",
                load_report_doctors(
                    &state,
                    can_see_financial,
                    query.provider_id,
                    &taxonomy_filter,
                )
                .await
                .map(export_doctors_csv),
            )
        }
        "non_medical_providers"
            if full_access
                || matches!(
                    role,
                    Role::Ceo
                        | Role::CeoAssistant
                        | Role::PatientManager
                        | Role::Billing
                        | Role::Sales
                ) =>
        {
            (
                "non-medical-provider-report.csv",
                load_report_non_medical_providers(&state, can_see_financial, &taxonomy_filter)
                    .await
                    .map(export_non_medical_providers_csv),
            )
        }
        "clinics"
        | "countries"
        | "service_types"
        | "medical_providers"
        | "provider_costs"
        | "doctors"
        | "non_medical_providers" => {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid report export section",
            );
        }
    };

    match csv_result {
        Ok(csv) => {
            let content_disposition =
                HeaderValue::from_str(&crate::content_disposition::attachment(filename))
                    .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
            (
                [
                    (
                        CONTENT_TYPE,
                        HeaderValue::from_static("text/csv; charset=utf-8"),
                    ),
                    (CONTENT_DISPOSITION, content_disposition),
                ],
                csv,
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, section = %section, "export reports workspace");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to export reports workspace",
            )
        }
    }
}

pub(super) fn neutralise_csv_formula(value: &str) -> String {
    let plain_number = value.strip_prefix(['+', '-']).is_some_and(|rest| {
        rest.starts_with(|ch: char| ch.is_ascii_digit())
            && rest
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',')
    });
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) && !plain_number {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

pub(super) fn csv_escape(value: &str) -> String {
    let value = neutralise_csv_formula(value);
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

pub(super) fn csv_row(values: &[String]) -> String {
    values
        .iter()
        .map(|value| csv_escape(value))
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn export_clinics_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "clinic".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_name".to_string(),
        "doctor_count".to_string(),
        "patients_90d".to_string(),
        "appointments_90d".to_string(),
        "delivered_items".to_string(),
        "feedback".to_string(),
        "treatment_score".to_string(),
        "doctor_score".to_string(),
        "organization_score".to_string(),
        "service_score".to_string(),
        "infrastructure_score".to_string(),
        "price_value_score".to_string(),
        "treatment_success_yes_rate".to_string(),
        "treatment_success_partial_rate".to_string(),
        "complication_rate".to_string(),
        "avg_response_hours".to_string(),
        "avg_findings_turnaround_hours".to_string(),
        "findings_sample_count".to_string(),
        "response_sample_count".to_string(),
        "open_communication_count".to_string(),
        "followup_completed_orders".to_string(),
        "followup_orders_total".to_string(),
        "followup_completion_rate".to_string(),
        "gross_service_volume".to_string(),
    ])];

    for row in rows {
        lines.push(csv_row(&[
            row["name"].as_str().unwrap_or_default().to_string(),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_name_de"]
                .as_str()
                .or_else(|| row["taxonomy_node_name_ru"].as_str())
                .unwrap_or_default()
                .to_string(),
            row["doctor_count"].as_i64().unwrap_or_default().to_string(),
            row["active_patients_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["appointments_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["delivered_items"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["avg_feedback_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_treatment_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_doctor_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_organization_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_service_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_infrastructure_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_price_value_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["treatment_success_yes_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["treatment_success_partial_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["complication_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_response_hours"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_findings_turnaround_hours"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["findings_sample_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["response_sample_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["open_communication_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_completed_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_orders_total"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_completion_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["gross_service_volume"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

pub(super) fn export_countries_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "country".to_string(),
        "active_patients".to_string(),
        "active_orders".to_string(),
        "gross_invoiced".to_string(),
    ])];

    for row in rows {
        lines.push(csv_row(&[
            row["country"].as_str().unwrap_or_default().to_string(),
            row["patient_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["active_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["gross_invoiced"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

pub(super) fn export_service_types_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "service_type".to_string(),
        "items".to_string(),
        "patients".to_string(),
        "orders".to_string(),
        "gross_total".to_string(),
    ])];

    for row in rows {
        lines.push(csv_row(&[
            row["service_type"].as_str().unwrap_or_default().to_string(),
            row["item_count"].as_i64().unwrap_or_default().to_string(),
            row["patient_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["order_count"].as_i64().unwrap_or_default().to_string(),
            row["gross_total"].as_str().unwrap_or_default().to_string(),
        ]));
    }

    lines.join("\n")
}

pub(super) fn export_medical_providers_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "provider".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_name".to_string(),
        "active_patients_90d".to_string(),
        "appointments_90d".to_string(),
        "active_orders".to_string(),
        "delivered_items".to_string(),
        "doctor_count".to_string(),
        "gross_service_volume".to_string(),
        "doctor_specialties".to_string(),
        "service_focus".to_string(),
        "patient_country_mix".to_string(),
        "last_activity_at".to_string(),
    ])];

    for row in rows {
        let doctor_specialties = row["doctor_specialties"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();
        let service_focus = row["service_focus"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();
        let patient_country_mix = row["patient_country_mix"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();

        lines.push(csv_row(&[
            row["name"].as_str().unwrap_or_default().to_string(),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_name_de"]
                .as_str()
                .or_else(|| row["taxonomy_node_name_ru"].as_str())
                .unwrap_or_default()
                .to_string(),
            row["active_patients_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["appointments_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["active_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["delivered_items"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["doctor_count"].as_i64().unwrap_or_default().to_string(),
            row["gross_service_volume"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            doctor_specialties,
            service_focus,
            patient_country_mix,
            row["last_activity_at"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

pub(super) fn export_provider_costs_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "provider".to_string(),
        "service".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_name".to_string(),
        "sample_count".to_string(),
        "first_recorded_at".to_string(),
        "last_recorded_at".to_string(),
        "earliest_unit_gross".to_string(),
        "latest_unit_gross".to_string(),
        "avg_unit_gross".to_string(),
        "min_unit_gross".to_string(),
        "max_unit_gross".to_string(),
        "change_pct".to_string(),
        "trend_points".to_string(),
    ])];

    for row in rows {
        let trend_points = row["trend_points"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        format!(
                            "{}:{}",
                            item["month"].as_str().unwrap_or_default(),
                            item["avg_unit_gross"]
                                .as_str()
                                .map(str::to_string)
                                .unwrap_or_else(|| item["avg_unit_gross"].to_string())
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();

        lines.push(csv_row(&[
            row["provider_name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["service_label"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_name_de"]
                .as_str()
                .or_else(|| row["taxonomy_node_name_ru"].as_str())
                .unwrap_or_default()
                .to_string(),
            row["sample_count"].as_i64().unwrap_or_default().to_string(),
            row["first_recorded_at"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["last_recorded_at"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["earliest_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["latest_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["avg_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["min_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["max_unit_gross"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["change_pct"]
                .as_f64()
                .map(|value| format!("{value:.2}"))
                .unwrap_or_default(),
            trend_points,
        ]));
    }

    lines.join("\n")
}

pub(super) fn report_specializations_label(row: &Value) -> String {
    let mut labels: Vec<String> = Vec::new();
    if let Some(items) = row["specializations"].as_array() {
        for item in items {
            let label = item["name_de"]
                .as_str()
                .or_else(|| item["name_ru"].as_str())
                .or_else(|| item["name_en"].as_str())
                .or_else(|| item["code"].as_str())
                .unwrap_or_default()
                .trim();
            if label.is_empty() || labels.iter().any(|existing| existing.as_str() == label) {
                continue;
            }
            labels.push(label.to_string());
        }
    }
    if labels.is_empty() {
        row["fachbereich"].as_str().unwrap_or_default().to_string()
    } else {
        labels.join(", ")
    }
}

pub(super) fn export_doctors_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "clinic".to_string(),
        "doctor".to_string(),
        "title".to_string(),
        "specialty".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_name".to_string(),
        "patients_90d".to_string(),
        "appointments_90d".to_string(),
        "active_orders".to_string(),
        "delivered_items".to_string(),
        "feedback_count".to_string(),
        "treatment_score".to_string(),
        "doctor_score".to_string(),
        "organization_score".to_string(),
        "service_score".to_string(),
        "infrastructure_score".to_string(),
        "price_value_score".to_string(),
        "treatment_success_yes_rate".to_string(),
        "treatment_success_partial_rate".to_string(),
        "complication_rate".to_string(),
        "avg_response_hours".to_string(),
        "avg_findings_turnaround_hours".to_string(),
        "findings_sample_count".to_string(),
        "response_sample_count".to_string(),
        "open_communication_count".to_string(),
        "followup_completed_orders".to_string(),
        "followup_orders_total".to_string(),
        "followup_completion_rate".to_string(),
        "gross_service_volume".to_string(),
    ])];

    for row in rows {
        lines.push(csv_row(&[
            row["provider_name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["name"].as_str().unwrap_or_default().to_string(),
            row["title"].as_str().unwrap_or_default().to_string(),
            report_specializations_label(&row),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_name_de"]
                .as_str()
                .or_else(|| row["taxonomy_node_name_ru"].as_str())
                .unwrap_or_default()
                .to_string(),
            row["active_patients_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["appointments_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["active_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["delivered_items"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["feedback_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["avg_treatment_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_doctor_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_organization_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_service_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_infrastructure_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_price_value_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["treatment_success_yes_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["treatment_success_partial_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["complication_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_response_hours"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["avg_findings_turnaround_hours"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["findings_sample_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["response_sample_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["open_communication_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_completed_orders"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_orders_total"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["followup_completion_rate"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["gross_service_volume"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}

pub(super) fn export_non_medical_providers_csv(rows: Vec<Value>) -> String {
    let mut lines = vec![csv_row(&[
        "provider".to_string(),
        "city".to_string(),
        "country".to_string(),
        "taxonomy_code".to_string(),
        "taxonomy_path".to_string(),
        "internal_rating".to_string(),
        "taxonomy_attributes".to_string(),
        "service_count".to_string(),
        "service_focus".to_string(),
        "patients_90d".to_string(),
        "appointments_90d".to_string(),
        "concierge_requests_90d".to_string(),
        "open_concierge_requests".to_string(),
        "completed_concierge_requests_90d".to_string(),
        "delivered_items".to_string(),
        "vendor_count".to_string(),
        "feedback_count".to_string(),
        "concierge_score".to_string(),
        "gross_service_volume".to_string(),
    ])];

    for row in rows {
        let service_focus = row["service_focus"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();
        let taxonomy_attributes = row["taxonomy_attributes"]
            .as_object()
            .filter(|attributes| !attributes.is_empty())
            .map(|_| row["taxonomy_attributes"].to_string())
            .unwrap_or_default();

        lines.push(csv_row(&[
            row["name"].as_str().unwrap_or_default().to_string(),
            row["address_city"].as_str().unwrap_or_default().to_string(),
            row["address_country"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_node_code"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["taxonomy_path_label"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            row["internal_rating"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            taxonomy_attributes,
            row["service_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            service_focus,
            row["active_patients_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["appointments_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["concierge_requests_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["open_concierge_requests"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["completed_concierge_requests_90d"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["delivered_items"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["vendor_count"].as_i64().unwrap_or_default().to_string(),
            row["feedback_count"]
                .as_i64()
                .unwrap_or_default()
                .to_string(),
            row["avg_concierge_score"]
                .as_f64()
                .map(|value| format!("{value:.1}"))
                .unwrap_or_default(),
            row["gross_service_volume"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ]));
    }

    lines.join("\n")
}
