use super::record_org;
use std::collections::BTreeMap;

#[test]
fn native_export_checks_the_session_even_with_one_membership() {
    let headers = BTreeMap::from([("daily".to_owned(), "org_a".to_owned())]);
    assert_eq!(record_org(&headers, "daily", "org_a", false).unwrap(), "org_a");
    assert_eq!(record_org(&headers, "new", "org_a", false).unwrap(), "org_a");
    assert!(record_org(&headers, "daily", "org_b", false).is_err());
    assert!(record_org(&headers, "daily", "org_a", true).is_err());
    assert!(record_org(&headers, "new", "org_a", true).is_err());
}