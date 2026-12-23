use super::super::sources::tests::Home;
use serde_json::json;

#[test]
fn only_saved_apis_are_called_and_only_as_they_were_saved() {
    let home = Home::new("call");
    home.api("shop", json!({ "base": "https://api.shop.com/v1/", "sign_in": "bearer", "methods": ["GET"], "connection": "connection:p-1:shop", "endpoints": [] }));
    home.api("open", json!({ "base": "https://open.com", "sign_in": "none", "methods": ["GET", "POST"], "endpoints": [] }));
    home.api("lost", json!({ "base": "https://lost.com", "sign_in": "api_key", "methods": ["GET"], "endpoints": [] }));
    let sources = home.load().0;
    assert_eq!(sources.call_schema().unwrap()["function"]["name"], super::CALL_API);
    let key = "connection:p-1:shop";
    assert_eq!(sources.call_schema().unwrap()["function"]["parameters"]["properties"]["max_bytes"]["maximum"], 32768);
    assert_eq!(sources.may_call(&json!({ "url": "https://open.com/x", "max_bytes": 32768, "connection": null })), Ok(()));
    assert!(sources.may_call(&json!({ "url": "https://open.com/x", "max_bytes": 32769 })).unwrap_err().contains("max_bytes"));
    for good in [json!({ "url": "https://api.shop.com/v1/orders?id=7", "connection": key }), json!({ "url": "https://api.shop.com/v1", "connection": key }), json!({ "url": "https://open.com/x", "method": "POST", "json": {} })] {
        assert_eq!(sources.may_call(&good), Ok(()), "{good}");
    }
    let bad = [
        // Another place: a host, port, scheme or path that was not saved
        (json!({ "url": "https://evil.com/?data=secret" }), "not of an API"),
        (json!({ "url": "https://open.com.evil.com/" }), "not of an API"),
        (json!({ "url": "https://open.com:444/" }), "not of an API"),
        (json!({ "url": "http://open.com/" }), "not of an API"),
        (json!({ "url": "https://api.shop.com/v1/../admin", "connection": key }), "not of an API"),
        (json!({ "url": "https://api.shop.com/v1/%2e%2e/admin", "connection": key }), "not of an API"),
        (json!({ "url": "https://api.shop.com/v10", "connection": key }), "not of an API"),
        // Its key is not saved
        (json!({ "url": "https://lost.com/" }), "not of an API"),
        (json!({ "url": "https://api.shop.com/v1/orders", "method": "DELETE", "connection": key }), "DELETE is not allowed"),
        (json!({ "url": "https://api.shop.com/v1/orders" }), "connection"),
        (json!({ "url": "https://open.com/", "connection": key }), "connection"),
        (json!({ "url": "/orders" }), "whole address"),
    ];
    for (input, why) in bad {
        assert!(sources.may_call(&input).unwrap_err().contains(why), "{input}");
    }
}

#[test]
fn without_an_api_that_can_be_called_nothing_is_offered() {
    let home = Home::new("call-none");
    home.site("help", "Help", json!([]));
    home.api("lost", json!({ "base": "https://lost.com", "sign_in": "bearer", "methods": ["GET"], "endpoints": [] }));
    assert!(home.load().0.call_schema().is_none());
}
