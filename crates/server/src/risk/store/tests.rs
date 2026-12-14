use super::*;

fn level_two_triggers() -> Vec<Sticky> {
    let now = Utc::now();
    ["T1", "T2"]
        .iter()
        .map(|key| Sticky {
            key: (*key).to_string(),
            subject: super::super::SUBJECT_REPRESENTATIVE.to_string(),
            variant: Some(super::super::VARIANT_LIST_1.to_string()),
            points: 2,
            knockout: false,
            first_fired_at: now,
            last_fired_at: now,
            active: true,
            inactive_since: None,
            representative_id: None,
        })
        .collect()
}

#[test]
fn a_requested_cabinet_block_waits_for_the_leads_send() {
    let config = RiskConfig::default();
    let triggers = level_two_triggers();
    let level = score(&triggers, &config).level;
    assert_eq!(level, 2);
    let filled = BlockAnswers {
        payer: Some(Declaration {
            payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.to_string(),
            own_account_answered: true,
            acts_on_own_account: true,
            ..Declaration::default()
        }),
        occupation: Some("Lehrerin".into()),
        sector: Some("Bildung".into()),
        birth_place: Some("Berlin".into()),
        birth_country: Some("DE".into()),
        pep_self_answer: Some(false),
        pep_related_answer: Some(false),
        sanctions_links_answer: Some(false),
        ..Default::default()
    };
    let complete = block_states(&triggers, level, &[], &config, &filled);
    assert!(complete["A"].answered && complete["K"].answered && complete["L"].answered);
    assert_eq!(computed_status(level, &complete), STATUS_REVIEW);
    let requested = vec!["A".to_string(), "D".to_string()];
    let sent = block_states(&triggers, level, &requested, &config, &filled);
    assert!(sent["A"].answered, "{:?}", sent["A"]);
    let unsent = BlockAnswers {
        follow_up_unsent: true,
        ..filled.clone()
    };
    let waiting = block_states(&triggers, level, &requested, &config, &unsent);
    assert_eq!(waiting["A"].missing, [FOLLOW_UP_SUBMIT]);
    assert!(!waiting["A"].answered);
    assert_eq!(computed_status(level, &waiting), STATUS_AWAITING);
    assert!(waiting["K"].answered && waiting["L"].answered);
    assert_eq!(waiting["D"].missing, ["payer_link_submit"]);
    assert!(requests_cabinet_answer(&["A".to_string()], &filled));
    assert!(!requests_cabinet_answer(
        &["D".to_string(), "E".to_string()],
        &filled
    ));
}

#[test]
fn a_staff_route_answers_block_c_and_a_sent_statement_block_d() {
    let route = |method: Option<&str>| Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.to_string(),
        payment_method: method.map(str::to_string),
        account_country: Some("DE".into()),
        account_holder: Some("Beispiel Logistik GmbH".into()),
        bank_name: Some("Hafenbank".into()),
        via_third_party: Some(false),
        ..Declaration::default()
    };
    let waiting = BlockAnswers {
        payer: Some(route(Some("bank_transfer"))),
        route_by: Some(PaymentRouteBy::Payer),
        ..Default::default()
    };
    assert_eq!(block_missing("C", &waiting).1, ["payer_link_submit"]);
    assert_eq!(block_missing("D", &waiting).1, ["payer_link_submit"]);
    let staff_route = BlockAnswers {
        route_entered_by_staff: true,
        ..waiting.clone()
    };
    assert!(block_missing("C", &staff_route).1.is_empty());
    let incomplete = BlockAnswers {
        payer: Some(route(None)),
        ..staff_route.clone()
    };
    assert_eq!(block_missing("C", &incomplete).1, ["payment_method"]);
    let sent = BlockAnswers {
        statement_submitted: true,
        ..waiting
    };
    assert!(block_missing("C", &sent).1.is_empty());
    assert!(block_missing("D", &sent).1.is_empty());
}

#[test]
fn a_minor_is_asked_no_occupation_sector_pep_status_or_economic_interest() {
    let config = RiskConfig::default();
    let triggers = level_two_triggers();
    let level = score(&triggers, &config).level;
    let child = BlockAnswers {
        minor: true,
        ..Default::default()
    };
    let states = block_states(&triggers, level, &[], &config, &child);
    assert!(states["A"].open && states["L"].open);
    assert!(states["A"].missing.is_empty(), "{:?}", states["A"]);
    assert_eq!(states["L"].missing, ["pep_related", "sanctions_links"]);
    let adult = BlockAnswers::default();
    let states = block_states(&triggers, level, &[], &config, &adult);
    assert_eq!(states["A"].missing, ["occupation", "sector"]);
    assert_eq!(
        states["L"].missing,
        [
            "pep_self",
            "pep_related",
            "sanctions_links",
            "payer_own_account"
        ]
    );
}

#[test]
fn representatives_countries_at_level_two_open_their_block_and_the_enhanced_check_blocks() {
    let config = RiskConfig::default();
    let now = Utc::now();
    let triggers: Vec<Sticky> = ["T1", "T2"]
        .iter()
        .map(|key| Sticky {
            key: (*key).to_string(),
            subject: super::super::SUBJECT_REPRESENTATIVE.to_string(),
            variant: Some(super::super::VARIANT_LIST_1.to_string()),
            points: 2,
            knockout: false,
            first_fired_at: now,
            last_fired_at: now,
            active: true,
            inactive_since: None,
            representative_id: None,
        })
        .collect();
    let level = score(&triggers, &config).level;
    assert_eq!(level, 2);
    let states = block_states(&triggers, level, &[], &config, &BlockAnswers::default());
    for block in ["A", "K", "L", "R"] {
        assert!(states[block].open, "{block}");
    }
    for block in ["F", "H", "J"] {
        assert!(!states[block].open, "{block}");
    }
    assert!(funds_asked(level, &[]));
}

#[test]
fn a_representatives_pep_is_the_leads_level_three_with_the_enhanced_check_and_its_blocks() {
    let config = RiskConfig::default();
    let now = Utc::now();
    let triggers = vec![Sticky {
        key: "T14".into(),
        subject: super::super::SUBJECT_REPRESENTATIVE.into(),
        variant: None,
        points: 0,
        knockout: true,
        first_fired_at: now,
        last_fired_at: now,
        active: true,
        inactive_since: None,
        representative_id: None,
    }];
    let score = score(&triggers, &config);
    assert_eq!((score.knockout, score.level), (true, 3));
    let assessment = Assessment {
        lead_id: Uuid::nil(),
        started_at: Some(now),
        config_version: 1,
        score,
        triggers: triggers.clone(),
        fingerprint: String::new(),
        requested_blocks: Vec::new(),
        follow_up_answered_at: None,
        status: STATUS_REVIEW.into(),
        released_fingerprint: None,
        representative_country_ids: Vec::new(),
        country_answers_pending: true,
    };
    assert_eq!(assessment.level(), 3);
    assert!(assessment.holds());
    let check =
        crate::routes::lead_enhanced_check::with_risk_level(Default::default(), assessment.level());
    assert!(check.required);
    let states = block_states(
        &triggers,
        assessment.level(),
        &[],
        &config,
        &BlockAnswers::default(),
    );
    for block in ["A", "K", "L", "R"] {
        assert!(states[block].open, "{block}");
    }
    assert!(funds_asked(assessment.level(), &[]));
    assert!(!states["H"].open);
}

#[test]
fn a_patients_list_one_country_alone_opens_only_f_and_holds_nothing_once_answered() {
    let config = RiskConfig::default();
    let now = Utc::now();
    let triggers = vec![Sticky {
        key: "T1".into(),
        subject: super::super::SUBJECT_PATIENT.into(),
        variant: Some(super::super::VARIANT_LIST_1.into()),
        points: 2,
        knockout: false,
        first_fired_at: now,
        last_fired_at: now,
        active: true,
        inactive_since: None,
        representative_id: None,
    }];
    let score = score(&triggers, &config);
    assert_eq!(score.level, 1);
    let open = |answers: &BlockAnswers| -> Vec<&'static str> {
        block_states(&triggers, score.level, &[], &config, answers)
            .iter()
            .filter(|(_, state)| state.open)
            .map(|(key, _)| *key)
            .collect()
    };
    assert_eq!(open(&BlockAnswers::default()), vec!["F"]);
    assert!(!funds_asked(score.level, &[]));
    assert!(
        !crate::routes::lead_enhanced_check::with_risk_level(Default::default(), score.level)
            .required
    );
    let pending = block_states(
        &triggers,
        score.level,
        &[],
        &config,
        &BlockAnswers::default(),
    );
    assert_eq!(computed_status(score.level, &pending), STATUS_AWAITING);
    let answered = BlockAnswers {
        residence_since: Some("2010".into()),
        stay_reason: Some("work".into()),
        ..Default::default()
    };
    let complete = block_states(&triggers, score.level, &[], &config, &answered);
    assert_eq!(computed_status(score.level, &complete), STATUS_CLEAR);
    let assessment = Assessment {
        lead_id: Uuid::nil(),
        started_at: Some(now),
        config_version: 1,
        score,
        triggers,
        fingerprint: String::new(),
        requested_blocks: Vec::new(),
        follow_up_answered_at: None,
        status: STATUS_CLEAR.into(),
        released_fingerprint: None,
        representative_country_ids: Vec::new(),
        country_answers_pending: true,
    };
    assert!(!assessment.holds());
    let requested = blocks(&["K"]);
    let asked = block_states(
        &assessment.triggers,
        assessment.level(),
        &requested,
        &config,
        &answered,
    );
    assert!(asked["K"].open && !asked["A"].open && !asked["L"].open);
}

fn blocks(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| key.to_string()).collect()
}

#[test]
fn a_stored_confirmed_sanctions_match_cannot_be_released() {
    let now = Utc::now();
    let sticky = |key: &str, active: bool| Sticky {
        key: key.into(),
        subject: super::super::SUBJECT_PATIENT.into(),
        variant: None,
        points: 0,
        knockout: key == "T16" || key == "T14",
        first_fired_at: now,
        last_fired_at: now,
        active,
        inactive_since: None,
        representative_id: None,
    };
    let mut assessment = Assessment {
        lead_id: Uuid::nil(),
        started_at: Some(now),
        config_version: 1,
        score: Score {
            level: 3,
            ..Default::default()
        },
        triggers: vec![sticky("T14", true)],
        fingerprint: String::new(),
        requested_blocks: Vec::new(),
        follow_up_answered_at: None,
        status: STATUS_REVIEW.into(),
        released_fingerprint: None,
        representative_country_ids: Vec::new(),
        country_answers_pending: true,
    };
    assert!(
        !assessment.sanctions_confirmed(),
        "a PEP alone may be released"
    );
    assessment.triggers.push(sticky("T16", true));
    assert!(assessment.sanctions_confirmed());
    assessment.triggers[1].active = false;
    assert!(assessment.sanctions_confirmed());
}

#[test]
fn only_pending_started_patient_country_questions_hold_level_one_actions() {
    let now = Utc::now();
    let mut assessment = Assessment {
        lead_id: Uuid::nil(),
        started_at: Some(now),
        config_version: 1,
        score: Score {
            level: 1,
            points: 2,
            patient_points: 2,
            ..Default::default()
        },
        triggers: Vec::new(),
        fingerprint: String::new(),
        requested_blocks: Vec::new(),
        follow_up_answered_at: None,
        status: STATUS_AWAITING.into(),
        released_fingerprint: None,
        representative_country_ids: Vec::new(),
        country_answers_pending: true,
    };
    let trigger = |key: &str, subject: &str| Sticky {
        key: key.into(),
        subject: subject.into(),
        variant: None,
        points: 2,
        knockout: false,
        first_fired_at: now,
        last_fired_at: now,
        active: true,
        inactive_since: None,
        representative_id: None,
    };
    assert!(
        !assessment.holds(),
        "unrelated pending requests at level one keep existing behavior"
    );
    assessment.triggers = vec![trigger("T12", super::super::SUBJECT_PATIENT)];
    assert!(
        !assessment.holds(),
        "this change is not a blanket hold for pending blocks"
    );
    assessment.triggers = vec![trigger("T1", super::super::SUBJECT_PAYER)];
    assert!(
        !assessment.holds(),
        "patient-country requirement does not cover the payer"
    );
    for key in ["T1", "T2", "T3"] {
        assessment.triggers = vec![trigger(key, super::super::SUBJECT_PATIENT)];
        assert!(
            assessment.holds(),
            "{key}: a started country request waits for its answers"
        );
        assessment.triggers[0].active = false;
        assert!(
            assessment.holds(),
            "the submitted ratchet retains the requirement"
        );
    }
    assessment.status = STATUS_CLEAR.into();
    assert!(
        !assessment.holds(),
        "completed country questions unblock level one"
    );
    assessment.status = STATUS_RELEASED.into();
    assert!(!assessment.holds(), "an explicit release remains effective");
    assessment.status = STATUS_AWAITING.into();
    assessment.started_at = None;
    assert!(
        !assessment.holds(),
        "a pure preview is not a started assessment"
    );
    assessment.started_at = Some(now);
    assessment.status = STATUS_GRANDFATHERED.into();
    assert!(!assessment.holds(), "grandfathering stays unchanged");
    assessment.status = STATUS_REJECTED.into();
    assessment.triggers.clear();
    assert!(
        assessment.holds(),
        "a reject still holds without a country trigger"
    );
    assert_eq!((assessment.score.points, assessment.score.level), (2, 1));
}

#[test]
fn patient_country_questions_open_only_f_at_level_one_without_inventing_legal_answers() {
    let now = Utc::now();
    let config = RiskConfig {
        level_2_blocks_automatic: false,
        ..Default::default()
    };
    for key in ["T1", "T2", "T3"] {
        let trigger = Sticky {
            key: key.into(),
            subject: super::super::SUBJECT_PATIENT.into(),
            variant: Some(super::super::VARIANT_LIST_1.into()),
            points: 2,
            knockout: false,
            first_fired_at: now,
            last_fired_at: now,
            active: true,
            inactive_since: None,
            representative_id: None,
        };
        let answers = BlockAnswers {
            identity_issue: true,
            ..Default::default()
        };
        let states = block_states(std::slice::from_ref(&trigger), 1, &[], &config, &answers);
        let open: Vec<&str> = states
            .iter()
            .filter(|(_, state)| state.open)
            .map(|(key, _)| *key)
            .collect();
        assert_eq!(open, vec!["F"], "{key}");
        assert_eq!(
            states["F"].missing,
            vec!["residence_since", "stay_reason"],
            "{key}"
        );
        for field in ["pep_self", "pep_related", "sanctions_links"] {
            assert!(
                states["L"].missing.contains(&field.to_string()),
                "a country is no legal answer: {key}"
            );
        }
        assert!(!states["L"].open, "{key}");
        let self_payer = BlockAnswers {
            payer: Some(Declaration {
                payer_kind: lead_payer::PAYER_KIND_SELF.into(),
                ..Declaration::default()
            }),
            ..answers.clone()
        };
        let level_one = block_states(std::slice::from_ref(&trigger), 1, &[], &config, &self_payer);
        assert!(!level_one["A"].open, "{key}");
        assert_eq!(
            level_one["A"].missing,
            vec!["occupation", "sector"],
            "{key}: the source waits for the enhanced check"
        );
        assert!(!funds_asked(1, &[]));
        for (level, requested) in [(2, blocks(&[])), (1, blocks(&["A"]))] {
            let asked = block_states(
                std::slice::from_ref(&trigger),
                level,
                &requested,
                &config,
                &self_payer,
            );
            assert_eq!(
                asked["A"].missing,
                vec!["funds_source", "occupation", "sector", "funds_proof_upload"],
                "{key} level {level}"
            );
        }
        let payer_trigger = Sticky {
            subject: super::super::SUBJECT_PAYER.into(),
            ..trigger
        };
        let payer = block_states(&[payer_trigger], 1, &[], &config, &answers);
        assert!(
            payer.values().all(|state| !state.open),
            "patient preview is not a payer-country rule"
        );
    }
}

#[test]
fn parent_requirements_do_not_depend_on_the_viewing_login() {
    let payer = Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        ..Declaration::default()
    };
    let parent = BlockAnswers {
        payer: Some(payer),
        paying_parent: true,
        sector: Some("IT".into()),
        route_by: Some(PaymentRouteBy::Patient),
        ..Default::default()
    };
    assert!(block_missing("A", &parent).1.is_empty());
    assert!(
        !block_missing("B", &parent)
            .1
            .contains(&"payment_background".to_string())
    );
    let other = BlockAnswers {
        paying_parent: false,
        ..parent
    };
    assert_eq!(block_missing("A", &other).1, vec!["occupation"]);
}

#[test]
fn a_paying_parent_states_no_funds_in_block_a() {
    let parent = BlockAnswers {
        payer: Some(Declaration {
            payer_kind: lead_payer::PAYER_KIND_REPRESENTATIVE.into(),
            ..Declaration::default()
        }),
        paying_parent: true,
        ..Default::default()
    };
    assert_eq!(block_missing("A", &parent).1, vec!["sector"]);
    let unstated = BlockAnswers {
        minor: true,
        paying_parent_funds_missing: (true, false),
        ..parent.clone()
    };
    assert_eq!(block_missing("A", &unstated).1, vec!["payer_funds_source"]);
    let config = RiskConfig::default();
    let level_two = block_states(&[], 2, &[], &config, &unstated);
    assert!(level_two["A"].open && !level_two["A"].answered);
    assert_eq!(computed_status(2, &level_two), STATUS_AWAITING);
    let level_one = block_states(&[], 1, &[], &config, &unstated);
    assert!(level_one["A"].missing.is_empty());
    let other_words = BlockAnswers {
        paying_parent_funds_missing: (false, true),
        ..unstated.clone()
    };
    assert_eq!(
        block_missing("A", &other_words).1,
        vec!["payer_funds_description"]
    );
    let stated = BlockAnswers {
        paying_parent_funds_missing: (false, false),
        ..unstated
    };
    assert!(block_missing("A", &stated).1.is_empty());
    let own = BlockAnswers {
        payer: Some(Declaration {
            payer_kind: lead_payer::PAYER_KIND_SELF.into(),
            ..Declaration::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        block_missing("A", &own).1,
        vec!["funds_source", "occupation", "sector", "funds_proof_upload"]
    );
    let income = BlockAnswers {
        payer: Some(Declaration {
            payer_kind: lead_payer::PAYER_KIND_SELF.into(),
            self_funds_source: Some("income".into()),
            ..Declaration::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        block_missing("A", &income).1,
        vec!["occupation", "sector", "funds_proof_upload"]
    );
    let other = BlockAnswers {
        payer: Some(Declaration {
            payer_kind: lead_payer::PAYER_KIND_SELF.into(),
            self_funds_source: Some("other".into()),
            ..Declaration::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        block_missing("A", &other).1,
        vec![
            "funds_description",
            "occupation",
            "sector",
            "funds_proof_upload"
        ]
    );
}

#[test]
fn legal_details_require_a_positive_answer() {
    let empty = BlockAnswers::default();
    assert!(block_missing("H", &empty).1.is_empty());
    assert!(block_missing("J", &empty).1.is_empty());
    let yes = BlockAnswers {
        pep_self_answer: Some(true),
        sanctions_links_answer: Some(true),
        ..empty
    };
    assert!(!block_missing("H", &yes).1.is_empty());
    assert!(!block_missing("J", &yes).1.is_empty());
}

#[test]
fn patient_legal_details_open_even_when_automatic_level_two_blocks_are_off() {
    let now = Utc::now();
    let trigger = |key: &str, subject: &str| Sticky {
        key: key.into(),
        subject: subject.into(),
        variant: None,
        points: 1,
        knockout: false,
        first_fired_at: now,
        last_fired_at: now,
        active: true,
        inactive_since: None,
        representative_id: None,
    };
    let config = RiskConfig {
        level_2_blocks_automatic: false,
        ..RiskConfig::default()
    };
    let answers = BlockAnswers {
        pep_self_answer: Some(true),
        sanctions_links_answer: Some(true),
        ..Default::default()
    };
    let states = block_states(
        &[trigger("T14", "patient"), trigger("T15", "patient")],
        1,
        &[],
        &config,
        &answers,
    );
    assert!(states["H"].open && states["J"].open);
    let payer = block_states(
        &[trigger("T14", "payer"), trigger("T15", "payer")],
        1,
        &[],
        &config,
        &answers,
    );
    assert!(!payer["H"].open && !payer["J"].open);
}

#[test]
fn a_requested_cabinet_block_asks_the_lead_to_answer_again_the_payer_links_do_not() {
    let answers = BlockAnswers {
        route_by: Some(PaymentRouteBy::Payer),
        birth_place: Some("Testgrad".to_string()),
        birth_country: Some("DE".to_string()),
        ..Default::default()
    };
    assert!(!requests_cabinet_answer(
        &blocks(&["C", "D", "E"]),
        &answers
    ));
    assert!(requests_cabinet_answer(&blocks(&["K"]), &answers));
    assert!(requests_cabinet_answer(&blocks(&["D", "F"]), &answers));
    let self_payer = BlockAnswers {
        route_by: Some(PaymentRouteBy::Patient),
        ..Default::default()
    };
    assert!(requests_cabinet_answer(&blocks(&["C"]), &self_payer));
}

#[test]
fn a_release_of_before_is_upgraded_to_the_current_representative_digest() {
    let released = "T13:patient:1,T1:representative:4,representative:a:old";
    let current = "T1:representative:4,T13:patient:1,representative:a:new";
    let upgraded = upgraded_release(released, current);
    assert_eq!(
        upgraded,
        "T13:patient:1,T1:representative:4,representative:a:new"
    );
    assert!(within_release(current, &upgraded));
    assert!(!within_release(
        "T14:representative:5,representative:a:new",
        &upgraded
    ));
}
