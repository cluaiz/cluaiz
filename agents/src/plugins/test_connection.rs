use super::*;
use serde_json::json;

#[test]
fn connection_scope_and_destination_precede_transport() {
    let dir = std::env::temp_dir().join(format!("http-{}",uuid::Uuid::new_v4()));
    let a = Scope { id:"one".into(),section:"$http:local:one".into() };
    let b = Scope { id:"two".into(),section:"$http:local:two".into() };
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
    std::fs::remove_dir(dir).unwrap();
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
