use super::recommendation_request_texts;

#[test]
fn the_visit_request_of_a_recommendation_follows_the_cabinet_language() {
    assert_eq!(
        recommendation_request_texts("Контрольная ЭКГ", "follow_up", None, true),
        (
            "Рекомендация: Контрольная ЭКГ".to_string(),
            "Создано из рекомендации в портале пациента.".to_string(),
            "Контрольный визит",
        )
    );
    assert_eq!(
        recommendation_request_texts("Labor", "lab_test", Some("nüchtern"), false),
        (
            "Empfehlung: Labor".to_string(),
            "Anmerkung: nüchtern".to_string(),
            "Laboranalyse",
        )
    );
    assert_eq!(
        recommendation_request_texts("X", "something_new", None, false).2,
        "Kontrolltermin"
    );
}
