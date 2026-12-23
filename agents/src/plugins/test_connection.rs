use super::*;
use serde_json::json;

#[test]
fn connection_scope_and_destination_precede_transport() {
    let dir = std::env::temp_dir().join(format!("http-{}",uuid::Uuid::new_v4()));
    let a = Scope { work:dir.clone(), id:"one".into(),section:"$http:local:one".into() };
    let b = Scope { work:dir.clone(), id:"two".into(),section:"$http:local:two".into() };
    let name="connection:one:orders";
    let sentinel="fixture-only-1234";
    assert!(Scope::owner(&dir,false).is_err());
    for kind in ["bearer","api_key"] {
        let raw=json!({"origin":"https://orders.test","kind":kind,"methods":["GET"],"secret":sentinel}).to_string();
        assert!(b.save(&dir,name,&raw).is_err());
        a.save(&dir,name,&raw).unwrap();
        assert!(b.list(&dir).is_empty());
        assert!(!serde_json::to_string(&a.list(&dir)).unwrap().contains(sentinel));
        for (url,method,ok) in [("https://orders.test/v1","GET",true),("https://orders.test:444","GET",false),
            ("https://other.test","GET",false),("https://orders.test","POST",false)] {
            let input=json!({"url":url,"method":method,"connection":name});
            let mut req=super::super::prepare(&input).unwrap();
            assert!(b.apply(&dir,name,&mut req).is_err());
            assert_eq!(a.apply(&dir,name,&mut req).is_ok(),ok);
            if ok {
                if kind=="bearer" { assert_eq!(req.headers["authorization"],format!("Bearer {sentinel}")); }
                else { assert_eq!(req.headers["x-api-key"],sentinel); }
            } else { assert!(req.headers.is_empty()); }
        }
        a.save(&dir,name,"").unwrap();
        assert!(a.list(&dir).is_empty());
    }
    std::fs::remove_file(dir.join("tool_settings.json")).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_reflected_key_is_withheld() {
    let s="fixture-only-1234";
    for v in [json!({"body":s}),json!({"etag":s}),json!({"error":s}),json!({"truncated":true})] {
        assert_eq!(filter(v,Some(s))["code"],"private_response");
    }
    let escaped = json!({"body":r#"{"value":"fixture\u002donly-1234"}"#});
    assert_eq!(filter(escaped,Some(s))["code"],"private_response");
    assert_eq!(filter(json!({"status":200}),Some(s))["status"],200);
    for name in ["connection:one:","connection::x","connection:one:a:b","connection:one:../a"] {
        assert!(!valid_reference(name));
    }
}

#[test]
fn basic_connection_checks_both_encoded_and_decoded_echoes() {
    let dir=std::env::temp_dir().join(format!("connection-{}",uuid::Uuid::new_v4()));
    let scope=Scope{work:dir.clone(),id:"one".into(),section:"$http:local:one".into()};
    let name="connection:one:orders";
    let mut raw=json!({"origin":"https://orders.test","methods":["GET"],"kind":"basic","secret":"no-user-here"});
    assert!(scope.save(&dir,name,&raw.to_string()).is_err());
    raw["secret"]=json!("fixture:password-only");
    scope.save(&dir,name,&raw.to_string()).unwrap();
    let mut req=super::super::prepare(&json!({"url":"https://orders.test/v1","connection":name})).unwrap();
    scope.apply(&dir,name,&mut req).unwrap();
    let encoded=STANDARD.encode("fixture:password-only");
    assert_eq!(req.headers["authorization"],format!("Basic {encoded}"));
    let values=private_values(&req.headers);
    for text in [encoded.as_str(),"password-only"] {
        let out=values.iter().fold(json!({"body":text}),|v,s|filter(v,Some(s)));
        assert_eq!(out["code"],"private_response");
    }
    scope.save(&dir,name,"").unwrap();
    std::fs::remove_file(dir.join("tool_settings.json")).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn host_field_names_are_not_server_echoes() {
    let clean=json!({"truncated":false,"body":"ok"});
    assert_eq!(filter(clean.clone(),Some("truncated")),clean);
    assert_eq!(filter(json!({"body":"truncated"}),Some("truncated"))["code"],"private_response");
}

#[test]
fn query_key_uses_saved_name_and_preserves_existing_scope_checks() {
    let dir=std::env::temp_dir().join(format!("connection-{}",uuid::Uuid::new_v4()));
    let scope=Scope{work:dir.clone(),id:"one".into(),section:"$http:local:one".into()};
    let name="connection:one:orders";
    let raw=json!({"origin":"https://orders.test","methods":["GET"],"kind":"api_key_query",
        "parameter":"subscription_key","secret":"fixture-only+/=&?"});
    scope.save(&dir,name,&raw.to_string()).unwrap();
    let input=json!({"url":"https://orders.test/v1?tag=a&tag=b","connection":name});
    let mut request=super::super::prepare(&input).unwrap();
    scope.apply(&dir,name,&mut request).unwrap();
    assert_eq!(request.url.query_pairs().last().unwrap().1,"fixture-only+/=&?");
    assert_eq!(request.private_query.as_deref(),Some("subscription_key"));
    assert_eq!(request.headers["cache-control"],"no-store");
    assert!(!request.headers.contains_key("x-api-key"));
    assert_eq!(query_key::public_url(request.url.clone(),request.private_query.as_deref()).as_str(),input["url"].as_str().unwrap());
    assert!(!serde_json::to_string(&scope.list(&dir)).unwrap().contains("fixture-only"));
    for url in ["https://orders.test:444/v1","https://other.test/v1",
        "https://orders.test/?subscription_key=caller","https://orders.test/?SUBSCRIPTION_KEY=caller",
        "https://orders.test/?%73ubscription_key=caller"] {
        let mut request=super::super::prepare(&json!({"url":url,"connection":name})).unwrap();
        assert!(scope.apply(&dir,name,&mut request).is_err());
        assert!(request.private_query.is_none());
    }
    let mut denied=super::super::prepare(&json!({"url":"https://orders.test","method":"POST"})).unwrap();
    assert!(scope.apply(&dir,name,&mut denied).is_err());
    let other=Scope{work:dir.clone(),id:"two".into(),section:"$http:local:two".into()};
    assert!(other.apply(&dir,name,&mut denied).is_err());
    for parameter in [json!(null),json!(""),json!("a&b"),json!("x".repeat(65))] {
        let mut invalid=raw.clone();invalid["parameter"]=parameter;
        assert!(scope.save(&dir,name,&invalid.to_string()).is_err());
    }
    let mut invalid=raw.clone();invalid["kind"]=json!("bearer");
    assert!(scope.save(&dir,name,&invalid.to_string()).is_err());
    let long=format!("https://orders.test/{}","x".repeat(4050));
    let mut request=super::super::prepare(&json!({"url":long})).unwrap();
    assert!(query_key::apply(&mut request,"subscription_key".into(),&"x".repeat(2048)).is_err());
    assert!(request.private_query.is_none());
    scope.save(&dir,name,"").unwrap();
    std::fs::remove_file(dir.join("tool_settings.json")).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn query_key_reflection_is_withheld_after_form_and_json_decoding() {
    let secret="fixture-only+/=&?";
    let encoded=url::form_urlencoded::Serializer::new(String::new()).append_pair("key",secret).finish();
    let lower=encoded.replace("%2B","%2b").replace("%2F","%2f").replace("%3D","%3d");
    for body in [secret.to_owned(),encoded,lower] {
        assert_eq!(filter(json!({"body":body}),Some(secret))["code"],"private_response");
    }
    let nested=json!({"body":r#"{"url":"https://orders.test/?key=fixture-only%2B%2F%3D%26%3F"}"#});
    assert_eq!(filter(nested,Some(secret))["code"],"private_response");
}
