use super::*;

fn resolve(
    current: (&str, &str),
    status: Option<&'static str>,
    lifecycle: Option<&'static str>,
) -> Option<(String, String)> {
    resolve_recommendation_state(current.0, current.1, status, lifecycle).ok()
}

fn pair(status: &str, lifecycle: &str) -> Option<(String, String)> {
    Some((status.to_string(), lifecycle.to_string()))
}

#[test]
fn status_and_lifecycle_cannot_disagree() {
    let active = ("active", "aktiv");
    assert_eq!(
        resolve(active, None, Some("erfolg")),
        pair("completed", "erfolg")
    );
    assert_eq!(
        resolve(active, None, Some("nicht_erfolgt")),
        pair("cancelled", "nicht_erfolgt")
    );
    assert_eq!(
        resolve(("declined", "nicht_erfolgt"), None, Some("nicht_erfolgt")),
        pair("declined", "nicht_erfolgt")
    );
    assert_eq!(
        resolve(active, Some("completed"), None),
        pair("completed", "erfolg")
    );
    assert_eq!(
        resolve(active, Some("superseded"), Some("aktiv")),
        pair("superseded", "unbekannt")
    );
    assert_eq!(
        resolve(active, Some("active"), Some("erfolg")),
        pair("completed", "erfolg")
    );
    assert_eq!(resolve(active, Some("declined"), Some("erfolg")), None);
    assert_eq!(resolve(active, None, None), pair("active", "aktiv"));
}
