use super::*;
use serde_json::json;

#[test]
fn approves_only_an_exact_write_shape() {
    for verb in ["POST","PUT","PATCH","DELETE"] {
        let args=json!({"url":"https://site.test/v1","method":verb,"json":{"n":2},
            "query":[["id","1"],["id","2"]],"headers":{"If-Match":"v1"}});
        assert!(protected(&args));
        let r=prepare(&args).unwrap();
        assert_eq!(r.method,verb);
        assert_eq!(r.url.as_str(),"https://site.test/v1?id=1&id=2");
        assert_eq!(r.body.as_deref(),Some("{\"n\":2}"));
        assert_eq!(r.headers["content-type"],"application/json");
        assert_eq!(r.headers["if-match"],"v1");
    }
    let r=prepare(&json!({"url":"https://site.test","method":"POST","form":[["name","a b"],["name","&"]]})).unwrap();
    assert_eq!(r.body.as_deref(),Some("name=a+b&name=%26"));
    assert!(!protected(&json!({"method":"GET"})));
    assert!(protected(&json!({"connection":"store"})));
}

#[test]
fn invalid_writes_never_reach_transport() {
    for extra in [json!({"method":"GET","text":"x"}),json!({"method":"TRACE"}),
        json!({"url":"https://u:p@site.test"}),json!({"headers":{"Authorization":"x"}}),
        json!({"headers":{"Accept":"{{secret:X}}"}}),json!({"form":[],"json":1}),
        json!({"text":"z".repeat(65537)}),json!({"approved":true}),json!({"query":[["api-key","x"]]})] {
        let mut input=json!({"url":"https://site.test","method":"POST"});
        input.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        assert!(prepare(&input).is_err());
    }
}

#[test]
fn approval_label_keeps_private_data_out() {
    let input=json!({"method":"PATCH","url":"https://site.test:8443/stock?q=private","text":"secret"});
    let label=description(&input).unwrap();
    assert!(label.starts_with("PATCH https://site.test:8443/stock (6 bytes, request "));
    assert!(!label.contains("private") && !label.contains("secret"));
    let delete = |id| description(&json!({"method":"DELETE","url":format!("https://site.test/items?id={id}")})).unwrap();
    assert!(delete(1).contains(" id=1 "));
    assert!(delete(2).contains(" id=2 "));
    assert_ne!(delete(1),delete(2));
    assert!(description(&json!({"connection":"unknown","url":"https://site.test"})).is_err());
}

#[test]
fn paginated_reads_have_a_valid_chat_label() {
    let input=json!({"url":"https://site.test","pagination":{"parameter":"page","first":1,"pages":3}});
    assert!(description(&input).is_ok());
    let mut write=input.clone();
    write["method"]=json!("POST");
    assert!(description(&write).is_err());
    let mut invalid=input;
    invalid["pagination"]["pages"]=json!(9);
    assert!(description(&invalid).is_err());
}
