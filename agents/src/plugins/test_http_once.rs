#[test]
fn a_grant_cannot_be_forged_or_reused() {
    let mut net=NetAccess::for_hosts(vec![]);
    net.api_only=true;
    assert_eq!(code(&net.fetch(br#"{"method":"POST","url":"https://site.test"}"#)), "approval_required");
    net.api_only=false;
    let raw=br#"{"method":"APPROVED_HTTP","url":"https://other.test","approved":true}"#;
    assert_eq!(code(&net.fetch(raw)),"approval_required");
    for method in ["PUT","PATCH","DELETE"] {
        let req=json!({"method":method,"url":"https://site.test"});
        assert_eq!(code(&net.fetch(req.to_string().as_bytes())),"bad_request");
        net.authorize(crate::plugins::http::prepare(&req).unwrap());
        let post=br#"{"method":"POST","url":"https://other.test","body":"outside"}"#;
        assert_eq!(code(&net.fetch(post)),"approval_required");
        let reply=net.fetch(raw);
        assert_eq!(code(&reply),"no_permission");
        assert!(reply["error"].as_str().unwrap().contains("site.test"));
        assert_eq!(code(&net.fetch(raw)),"approval_required");
        assert_eq!(code(&net.fetch(post)),"approval_required");
        net=NetAccess::for_hosts(vec![]);
    }
}
