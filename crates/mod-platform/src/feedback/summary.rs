use super::*;

struct SummaryAccumulator {
    sum: i64,
    count: i64,
}

impl SummaryAccumulator {
    fn push(&mut self, value: Option<i32>) {
        if let Some(value) = value {
            self.sum += i64::from(value);
            self.count += 1;
        }
    }

    fn average(&self) -> Option<f64> {
        if self.count == 0 {
            None
        } else {
            Some(self.sum as f64 / self.count as f64)
        }
    }
}

pub(super) fn percentage(value: i64, total: i64) -> Option<f64> {
    if total <= 0 {
        None
    } else {
        Some((value as f64 / total as f64) * 100.0)
    }
}

#[derive(Clone)]
struct PromoterSummary {
    patient_id: Uuid,
    patient_pid: Option<String>,
    patient_name: String,
    sum: i64,
    count: i64,
    last_submitted_at: Option<DateTime<Utc>>,
}

pub(super) fn is_promoter_average(sum: i64, count: i64) -> bool {
    count > 0 && sum >= 9 * count
}

pub(super) fn counted_interpreter_score(
    interpreter_id: Option<Uuid>,
    interpreter_score: Option<i32>,
) -> Option<(Uuid, i32)> {
    interpreter_id.zip(interpreter_score)
}

pub(super) fn stored_interpreter_score(
    patient_survey: bool,
    interpreter_id: Option<Uuid>,
    interpreter_score: Option<i32>,
) -> Option<i32> {
    if patient_survey && interpreter_id.is_none() {
        None
    } else {
        interpreter_score
    }
}

#[derive(Clone)]
struct StaffRankingSummary {
    user_id: Uuid,
    name: String,
    sum: i64,
    count: i64,
}

#[derive(Clone)]
struct ProviderRankingSummary {
    provider_id: Uuid,
    name: String,
    sum: i64,
    count: i64,
}

pub(super) async fn get_feedback_summary<D: FeedbackDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<FeedbackListQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::FeedbackView) {
        return resp;
    }

    let rows = match load_feedback_rows(&state, &auth, &query, None).await {
        Ok(rows) => rows,
        Err(resp) => return resp,
    };
    let scoped_rows = match filter_accessible_feedback_rows(&deps, &state, &auth, rows).await {
        Ok(rows) => rows,
        Err(resp) => return resp,
    };
    let redact_clinical = feedback_role_redacts_clinical(auth.role);

    let mut overall = SummaryAccumulator { sum: 0, count: 0 };
    let mut patient_manager = SummaryAccumulator { sum: 0, count: 0 };
    let mut interpreter = SummaryAccumulator { sum: 0, count: 0 };
    let mut concierge = SummaryAccumulator { sum: 0, count: 0 };
    let mut treatment = SummaryAccumulator { sum: 0, count: 0 };
    let mut doctor = SummaryAccumulator { sum: 0, count: 0 };
    let mut organization = SummaryAccumulator { sum: 0, count: 0 };
    let mut service = SummaryAccumulator { sum: 0, count: 0 };
    let mut infrastructure = SummaryAccumulator { sum: 0, count: 0 };
    let mut price_value = SummaryAccumulator { sum: 0, count: 0 };

    let mut total_feedback = 0_i64;
    let mut reviewed_feedback = 0_i64;
    let mut patient_portal_count = 0_i64;
    let mut staff_capture_count = 0_i64;
    let mut promoters = 0_i64;
    let mut passives = 0_i64;
    let mut detractors = 0_i64;
    let mut treatment_success_yes = 0_i64;
    let mut treatment_success_partial = 0_i64;
    let mut treatment_success_samples = 0_i64;
    let mut complication_count = 0_i64;

    let mut promoter_map: HashMap<Uuid, PromoterSummary> = HashMap::new();
    let mut interpreter_map: HashMap<Uuid, StaffRankingSummary> = HashMap::new();
    let mut provider_map: HashMap<Uuid, ProviderRankingSummary> = HashMap::new();

    for row in &scoped_rows {
        total_feedback += 1;
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        if status == "reviewed" {
            reviewed_feedback += 1;
        }

        let source = row.try_get::<String, _>("source").unwrap_or_default();
        if source == "patient_portal" {
            patient_portal_count += 1;
        } else if source == "staff_capture" {
            staff_capture_count += 1;
        }

        let overall_score = row.try_get::<i32, _>("overall_score").ok();
        let patient_manager_score = row
            .try_get::<Option<i32>, _>("patient_manager_score")
            .unwrap_or_default();
        let interpreter_score = row
            .try_get::<Option<i32>, _>("interpreter_score")
            .unwrap_or_default();
        let concierge_score = row
            .try_get::<Option<i32>, _>("concierge_score")
            .unwrap_or_default();
        let treatment_score = row
            .try_get::<Option<i32>, _>("treatment_score")
            .unwrap_or_default();
        let doctor_score = row
            .try_get::<Option<i32>, _>("doctor_score")
            .unwrap_or_default();
        let organization_score = row
            .try_get::<Option<i32>, _>("organization_score")
            .unwrap_or_default();
        let service_score = row
            .try_get::<Option<i32>, _>("service_score")
            .unwrap_or_default();
        let infrastructure_score = row
            .try_get::<Option<i32>, _>("infrastructure_score")
            .unwrap_or_default();
        let price_value_score = row
            .try_get::<Option<i32>, _>("price_value_score")
            .unwrap_or_default();
        let treatment_success = row
            .try_get::<Option<String>, _>("treatment_success")
            .unwrap_or_default();
        let complication_reported = row
            .try_get::<bool, _>("complication_reported")
            .unwrap_or(false);
        let nps_score = row.try_get::<i32, _>("nps_score").unwrap_or(0);

        overall.push(overall_score);
        patient_manager.push(patient_manager_score);
        let counted_interpreter = counted_interpreter_score(
            row.try_get::<Option<Uuid>, _>("interpreter_id")
                .unwrap_or_default(),
            interpreter_score,
        );
        interpreter.push(counted_interpreter.map(|(_, score)| score));
        concierge.push(concierge_score);
        if !redact_clinical {
            treatment.push(treatment_score);
            doctor.push(doctor_score);
        }
        organization.push(organization_score);
        service.push(service_score);
        infrastructure.push(infrastructure_score);
        price_value.push(price_value_score);

        if !redact_clinical {
            if let Some(value) = treatment_success {
                treatment_success_samples += 1;
                match value.as_str() {
                    "yes" => treatment_success_yes += 1,
                    "partial" => treatment_success_partial += 1,
                    _ => {}
                }
            }
            if complication_reported {
                complication_count += 1;
            }
        }

        if nps_score >= 9 {
            promoters += 1;
        } else if nps_score >= 7 {
            passives += 1;
        } else {
            detractors += 1;
        }

        let patient_id = row
            .try_get::<Uuid, _>("patient_id")
            .unwrap_or_else(|_| Uuid::nil());
        let patient_pid = row
            .try_get::<Option<String>, _>("patient_pid")
            .unwrap_or_default();
        let patient_name = row.try_get::<String, _>("patient_name").unwrap_or_default();
        let submitted_at = row.try_get::<DateTime<Utc>, _>("submitted_at").ok();

        promoter_map
            .entry(patient_id)
            .and_modify(|entry| {
                entry.sum += i64::from(nps_score);
                entry.count += 1;
                if submitted_at > entry.last_submitted_at {
                    entry.last_submitted_at = submitted_at;
                }
            })
            .or_insert(PromoterSummary {
                patient_id,
                patient_pid,
                patient_name,
                sum: i64::from(nps_score),
                count: 1,
                last_submitted_at: submitted_at,
            });

        if let Some((interpreter_id, score)) = counted_interpreter {
            let interpreter_name = row
                .try_get::<Option<String>, _>("interpreter_name")
                .unwrap_or_default()
                .unwrap_or_else(|| "Interpreter".to_string());
            interpreter_map
                .entry(interpreter_id)
                .and_modify(|entry| {
                    entry.sum += i64::from(score);
                    entry.count += 1;
                })
                .or_insert(StaffRankingSummary {
                    user_id: interpreter_id,
                    name: interpreter_name,
                    sum: i64::from(score),
                    count: 1,
                });
        }

        let is_non_medical_provider = row
            .try_get::<Option<String>, _>("provider_type")
            .unwrap_or_default()
            .as_deref()
            == Some("non_medical");
        if (!redact_clinical || is_non_medical_provider)
            && let Some(provider_id) = row
                .try_get::<Option<Uuid>, _>("provider_id")
                .unwrap_or_default()
        {
            let provider_name = row
                .try_get::<Option<String>, _>("provider_name")
                .unwrap_or_default()
                .unwrap_or_else(|| "Clinic".to_string());
            let rating = if redact_clinical {
                overall_score.unwrap_or(0)
            } else {
                treatment_score.or(overall_score).unwrap_or(0)
            };
            provider_map
                .entry(provider_id)
                .and_modify(|entry| {
                    entry.sum += i64::from(rating);
                    entry.count += 1;
                })
                .or_insert(ProviderRankingSummary {
                    provider_id,
                    name: provider_name,
                    sum: i64::from(rating),
                    count: 1,
                });
        }
    }

    let nps_score = if total_feedback == 0 {
        0
    } else {
        (((promoters - detractors) as f64 / total_feedback as f64) * 100.0).round() as i64
    };

    let mut top_promoters = promoter_map
        .into_values()
        .filter(|item| is_promoter_average(item.sum, item.count))
        .collect::<Vec<_>>();
    top_promoters.sort_by(|left, right| {
        let left_avg = left.sum as f64 / left.count as f64;
        let right_avg = right.sum as f64 / right.count as f64;
        right_avg
            .partial_cmp(&left_avg)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.last_submitted_at.cmp(&left.last_submitted_at))
    });

    let mut interpreter_ranking = interpreter_map.into_values().collect::<Vec<_>>();
    interpreter_ranking.sort_by(|left, right| {
        let left_avg = left.sum as f64 / left.count as f64;
        let right_avg = right.sum as f64 / right.count as f64;
        right_avg
            .partial_cmp(&left_avg)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.count.cmp(&left.count))
    });

    let mut clinic_ranking = provider_map.into_values().collect::<Vec<_>>();
    clinic_ranking.sort_by(|left, right| {
        let left_avg = left.sum as f64 / left.count as f64;
        let right_avg = right.sum as f64 / right.count as f64;
        right_avg
            .partial_cmp(&left_avg)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.count.cmp(&left.count))
    });

    Json(json!({
        "total_feedback": total_feedback,
        "reviewed_feedback": reviewed_feedback,
        "patient_portal_count": patient_portal_count,
        "staff_capture_count": staff_capture_count,
        "nps_score": nps_score,
        "promoters": promoters,
        "passives": passives,
        "detractors": detractors,
        "average_scores": {
            "overall": overall.average(),
            "patient_manager": patient_manager.average(),
            "interpreter": interpreter.average(),
            "concierge": concierge.average(),
            "treatment": treatment.average(),
            "doctor": doctor.average(),
            "organization": organization.average(),
            "service": service.average(),
            "infrastructure": infrastructure.average(),
            "price_value": price_value.average(),
        },
        "treatment_success_yes_rate": if redact_clinical {
            None
        } else {
            percentage(treatment_success_yes, treatment_success_samples)
        },
        "treatment_success_partial_rate": if redact_clinical {
            None
        } else {
            percentage(treatment_success_partial, treatment_success_samples)
        },
        "complication_rate": if redact_clinical {
            None
        } else {
            percentage(complication_count, total_feedback)
        },
        "top_promoters": top_promoters.into_iter().take(10).map(|item| {
            json!({
                "patient_id": item.patient_id,
                "patient_pid": item.patient_pid,
                "patient_name": item.patient_name,
                "average_nps": item.sum as f64 / item.count as f64,
                "feedback_count": item.count,
                "last_submitted_at": item.last_submitted_at.map(|value| value.to_rfc3339()),
            })
        }).collect::<Vec<_>>(),
        "interpreter_ranking": interpreter_ranking.into_iter().take(10).map(|item| {
            json!({
                "user_id": item.user_id,
                "name": item.name,
                "average_score": item.sum as f64 / item.count as f64,
                "feedback_count": item.count,
            })
        }).collect::<Vec<_>>(),
        "clinic_ranking": clinic_ranking.into_iter().take(10).map(|item| {
            json!({
                "provider_id": item.provider_id,
                "name": item.name,
                "average_score": item.sum as f64 / item.count as f64,
                "feedback_count": item.count,
            })
        }).collect::<Vec<_>>(),
    }))
    .into_response()
}
