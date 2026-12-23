use super::*;

fn reply(status: u16, mime: &str, body: &str) -> Value {
    json!({ "status": status, "content_type": mime, "body": body, "truncated": false })
}

fn blocking(input: Value) -> Result<Value> {
    tokio::runtime::Runtime::new().unwrap().block_on(call(input, None))
}

/// The plugin is not installed in a test home, and nothing asks for it: the network checks answer
#[test]
fn a_call_needs_no_plugin_and_passes_the_same_network_checks() {
    for input in [json!({ "url": "https://127.0.0.1/orders" }), json!({ "url": "https://127.0.0.1/orders", "method": "POST", "json": { "n": 1 } })] {
        let out = blocking(input.clone()).unwrap();
        assert_eq!((&out["status"], &out["code"]), (&json!("error"), &json!("blocked")), "{input}: {out}");
    }
    // A key needs the project it belongs to; a file needs the plugin's own permission
    for input in [json!({ "url": "https://127.0.0.1/", "connection": "connection:p-1:shop" }), json!({ "url": "https://127.0.0.1/", "method": "POST", "file": {} }),
        json!({ "url": "http://127.0.0.1/" }), json!({ "url": "https://127.0.0.1/?token=x" }), json!({ "url": "https://127.0.0.1/", "approved": true })] {
        assert!(blocking(input.clone()).is_err(), "{input}");
    }
}

#[test]
fn an_unapproved_write_is_not_sent() {
    for method in ["POST", "DELETE", "APPROVED_HTTP", "GET"] {
        let request = json!({ "url": "https://127.0.0.1/", "method": method }).to_string();
        assert_eq!(NetAccess::for_api().fetch(request.as_bytes())["code"], "approval_required", "{method}");
    }
}

#[test]
fn an_answer_says_what_came_and_never_shows_a_cut_body_as_whole() {
    let get = json!({ "method": "GET" });
    assert_eq!(answer(&get, &reply(200, "application/problem+json; charset=UTF-8", "{\"n\":1}"))["json"], json!({ "n": 1 }));
    assert_eq!(answer(&get, &reply(200, "text/plain", "ok"))["text"], "ok");
    assert_eq!(answer(&get, &reply(200, "application/json", "{"))["body_error"], "invalid_json");
    assert_eq!(answer(&get, &reply(200, "image/png", "x"))["body_error"], "unsupported_content_type");
    let mut cut = reply(200, "text/plain", "prefix");
    cut["truncated"] = json!(true);
    for (input, reply) in [(&get, cut), (&get, reply(206, "text/plain", "prefix")), (&json!({ "method": "HEAD" }), reply(200, "text/plain", "x")), (&get, reply(204, "text/plain", "x"))] {
        assert!(answer(input, &reply).get("text").is_none(), "{reply}");
    }
    let mut limited = reply(429, "text/plain", "later");
    limited["retry_after"] = json!("5");
    limited["set-cookie"] = json!("hidden");
    let out = answer(&get, &limited);
    assert!(out["http_status"] == 429 && out["headers"] == json!({ "retry_after": "5" }) && !out.to_string().contains("hidden"));
}

#[test]
fn numbered_pages_stop_at_the_first_that_fails_and_are_all_checked_before() {
    let input = json!({ "url": "https://site.test/", "query": [["tag", "a b"]], "pagination": { "parameter": "page", "first": 2, "pages": 3 } });
    let mut urls = Vec::new();
    let out = public(&input, |request| {
        assert_eq!(request["method"], "GET_NO_REDIRECT");
        urls.push(request["url"].as_str().unwrap().to_owned());
        reply(if urls.len() == 2 { 429 } else { 200 }, "application/json", "{}")
    }).unwrap();
    assert_eq!(urls, ["https://site.test/?tag=a+b&page=2", "https://site.test/?tag=a+b&page=3"]);
    assert_eq!((&out["status"], &out["next_page"]), (&json!("partial"), &json!(3)));
    let whole = public(&input, |_| reply(200, "application/json", "[]")).unwrap();
    assert_eq!((&whole["status"], &whole["next_page"], whole["pages"].as_array().unwrap().len()), (&json!("success"), &json!(5), 3));
    let long = format!("https://site.test/{}", "a".repeat(4071));
    for bad in [json!({ "url": "https://site.test/?page=7", "pagination": input["pagination"] }), json!({ "url": long, "pagination": { "parameter": "page", "first": 9, "pages": 2 } })] {
        assert!(public(&bad, |_| panic!("no request")).is_err());
    }
}

/// The model gets something of a long answer, and is told that it is not all of it
#[test]
fn the_beginning_of_a_cut_answer_is_given_as_what_it_is() {
    let mut cut = reply(200, "application/json", "[{\"n\":1},{\"n\u{fffd}");
    cut["truncated"] = json!(true);
    let out = answer(&json!({ "method": "GET" }), &cut);
    assert_eq!((&out["beginning"], &out["truncated"]), (&json!("[{\"n\":1},{\"n"), &json!(true)));
    assert!(out["note"].as_str().is_some_and(|note| note.contains("max_bytes")), "{out}");
    assert!(out.get("json").is_none() && out.get("text").is_none());
    cut["content_type"] = json!("image/png");
    assert!(answer(&json!({ "method": "GET" }), &cut).get("beginning").is_none());
}

#[test]
fn a_field_that_is_null_is_a_field_that_was_not_given() {
    use super::super::{needs_project, protected};
    let input = json!({ "url": "https://127.0.0.1/", "connection": null, "file": null });
    assert!(!needs_project(&input) && !protected(&input));
    assert_eq!(blocking(input).unwrap()["code"], "blocked");
    let write = json!({ "url": "https://127.0.0.1/", "method": "POST", "connection": null });
    assert!(protected(&write) && !needs_project(&write));
}
