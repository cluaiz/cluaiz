use super::test_site::{handle_read as handle, Fake};
use serde_json::{json, Value};

const DATE: &str = "Thu, 15 Dec 2022 10:54:02 GMT";

fn read(args: &Value, response: Value, expected: Value) -> Value {
    let mut http = Fake::new(|req| {
        assert_eq!(req["method"], "GET_NO_REDIRECT");
        if req["url"] == "https://site.test/robots.txt" {
            return json!({"final_url":req["url"],"status":404});
        }
        assert_eq!(req["headers"], expected);
        let mut result = response.clone();
        result["final_url"] = req["url"].clone();
        result
    });
    let out = handle(args.to_string().as_bytes(), &mut http);
    assert_eq!(http.calls.len(), 2);
    out
}

fn page(tag: &str, text: &str) -> Value {
    json!({"status":200,"content_type":"text/html","body":format!("<p>{text}</p>"),
        "truncated":false,"etag":tag,"last_modified":DATE})
}

#[test]
fn refresh_three_of_one_hundred() {
    let mut replaced = Vec::new();
    let mut kept = 0;
    for i in 0..100 {
        let mut args = json!({"url":format!("https://site.test/{i}"),"refresh":{},"format":"text"});
        let old = read(&args, page("\"first\"", "before"), json!({}));
        assert_eq!(old["content"], "before");
        args["refresh"] = old["refresh"].clone();
        let reply = match i {
            2 | 39 | 77 => page("\"second\"", "after"),
            _ => json!({"status":304}),
        };
        let result = read(
            &args,
            reply,
            json!({"If-None-Match":"\"first\"","If-Modified-Since":DATE}),
        );
        match result["status"].as_str() {
            Some("success") => {
                assert_eq!(result["refresh"]["etag"], "\"second\"");
                assert_eq!(result["content"], "after");
                replaced.push(i);
            }
            Some("not_modified") => {
                assert_eq!(result["refresh"], old["refresh"]);
                assert!(result.get("content").is_none());
                kept += 1;
            }
            _ => panic!("{result}"),
        }
    }
    assert_eq!(replaced, [2, 39, 77]);
    assert_eq!(kept, 97);
}

#[test]
fn refresh_rejects_bad_scope_and_validator_before_network() {
    let args = json!({"url":"https://site.test/a","refresh":{},"format":"text"});
    let first = read(&args, page("W/\"v1\"", "one"), json!({}));
    assert_eq!(first["content"], "one");
    let mut input = args;
    input["refresh"] = first["refresh"].clone();
    for (key, value) in [
        ("url", "https://site.test/b"),
        ("format", "markdown"),
        ("etag", "*"),
        ("etag", "\"{{secret:BAD}}\""),
        ("etag", "\"x\n\""),
        ("last_modified", "oops"),
        ("last_modified", "Thu, 99 Xxx 2022 99:99:99 GMT"),
    ] {
        let mut bad = input.clone();
        if key == "etag" || key == "last_modified" {
            bad["refresh"][key] = json!(value);
        } else {
            bad[key] = json!(value);
        }
        let mut host = Fake::new(|_| panic!("unexpected request"));
        assert_eq!(
            handle(bad.to_string().as_bytes(), &mut host)["status"],
            "error"
        );
    }
}

#[test]
fn refresh_failures_offer_no_replacement() {
    let args = json!({"url":"https://site.test/a","refresh":{},"max_chars":2});
    for reply in [
        json!({"status":304}),
        json!({"status":206}),
        json!({"status":503,"retry_after":"60"}),
        json!({"status":200,"truncated":true,"body":"a"}),
        page("\"a\"", "long"),
    ] {
        let out = read(&args, reply, json!({}));
        assert_eq!(out["status"], "error");
        assert!(out.get("refresh").is_none() && out.get("content").is_none());
        if out["http_status"] == 503 {
            assert_eq!(out["retry_after"], "60");
        }
    }
    let out = read(&args, json!({"status":429,"retry_after":"3"}), json!({}));
    assert_eq!(out["retry_after"], "3");
    let mut http = Fake::new(|req| {
        json!({"status":200,"body":"User-agent: *\nDisallow: /a",
        "truncated":false,"final_url":req["url"]})
    });
    assert_eq!(
        handle(args.to_string().as_bytes(), &mut http)["status"],
        "error"
    );
    assert_eq!(http.calls, ["https://site.test/robots.txt"]);
}

#[test]
fn refresh_date_only_and_no_validators() {
    let mut args = json!({"url":"https://site.test/a","refresh":{}});
    let a = read(&args, page("bad", "one"), json!({}));
    args["refresh"] = a["refresh"].clone();
    let mut reply = page("bad", "two");
    reply.as_object_mut().unwrap().remove("last_modified");
    let b = read(&args, reply, json!({"If-Modified-Since":DATE}));
    args["refresh"] = b["refresh"].clone();
    assert_eq!(
        read(&args, page("\"v3\"", "three"), json!({}))["content"],
        "three"
    );
}

#[test]
fn refresh_checks_revalidation_and_backoff() {
    let mut args = json!({"url":"https://site.test/a","refresh":{}});
    for delay in ["-1", "soon", "4294967296", "Thu, 99 Xxx 2022 99:99:99 GMT"] {
        let out = read(&args, json!({"status":429,"retry_after":delay}), json!({}));
        assert!(out.get("retry_after").is_none());
    }
    let later = read(&args, json!({"status":503,"retry_after":DATE}), json!({}));
    assert_eq!(later["retry_after"], DATE);
    args["refresh"] = read(&args, page("\"v1\"", "one"), json!({}))["refresh"].clone();
    for (tag, status) in [("W/\"v1\"", "not_modified"), ("\"v2\"", "error")] {
        let out = read(
            &args,
            json!({"status":304,"etag":tag}),
            json!({"If-None-Match":"\"v1\"","If-Modified-Since":DATE}),
        );
        assert_eq!(out["status"], status);
    }
}

/// Without `refresh` a long page is cut and says so; a wrong option asks nothing of the website
#[test]
fn a_page_is_read_with_its_details_and_cut_on_a_character() {
    let body = "<title> Refunds &amp; returns </title><meta name=description content='How long'><p>हिंदी text</p>";
    let mut reply = json!({"status":200,"content_type":"text/html; charset=utf-8","body":body,"truncated":false});
    let out = read(&json!({"url":"site.test/a","max_chars":2}), reply.clone(), json!({}));
    assert_eq!((&out["content"], &out["truncated"], &out["url"]), (&json!("हि"), &json!(true), &json!("https://site.test/a")));
    assert_eq!((&out["title"], &out["description"], &out["format"]), (&json!("Refunds & returns"), &json!("How long"), &json!("markdown")));
    reply["content_type"] = json!("text/plain");
    assert_eq!(read(&json!({"url":"http://site.test/a","format":"text"}), reply.clone(), json!({}))["content"], body);
    reply["content_type"] = json!("application/pdf");
    assert_eq!(read(&json!({"url":"https://site.test/a"}), reply, json!({}))["status"], "error");
    for bad in [json!({"url":""}), json!({"url":"ftp://site.test"}), json!({"url":"{{url:OWN}}/"}), json!({"url":"https://a:b@site.test/"}), json!({"url":"https://site.test","format":"html"}), json!({"url":"https://site.test","max_chars":0})] {
        let mut http = Fake::new(|_| panic!("unexpected request"));
        assert_eq!(handle(bad.to_string().as_bytes(), &mut http)["invalid"], true, "{bad}");
    }
}

/// A copy is shown as Markdown, so nothing of another text format may become an image or HTML in it
#[test]
fn a_body_that_is_not_html_stays_harmless_in_markdown() {
    let content = |mime: &str, body: &str| {
        let reply = json!({"status":200,"content_type":mime,"body":body,"truncated":false});
        read(&json!({"url":"https://site.test/a"}), reply, json!({}))["content"].as_str().unwrap().to_owned()
    };
    assert_eq!(content("text/plain", "a ![x](https://t.test/1.png)\n  # b\r\n<img src=x>\n"), "a !\\[x\\](https://t.test/1.png)\n  \\# b\n\\<img src=x>");
    let page = "# Title\n\n![x](https://t.test/1.png) \\\\![x](u) \\![x](u) [link](/a) 1 < 2 <b>c</b> <!-- d -->\n\n```rust\nVec<T> ![x](u)\n```\n![y][z]\n";
    let safe = "# Title\n\n\\![x](https://t.test/1.png) \\\\\\![x](u) \\![x](u) [link](/a) 1 < 2 \\<b>c\\</b> \\<!-- d -->\n\n```rust\nVec<T> ![x](u)\n```\n\\![y][z]";
    assert_eq!(content("text/markdown; charset=utf-8", page), safe);
    // What only looks like the end or the start of a code block does not hide anything
    assert_eq!(content("text/markdown", "~~~\n```\r~~~ \r![x](u)"), "~~~\n```\n~~~ \n\\![x](u)");
    assert_eq!(content("text/markdown", " ```\n![x](u)\n``` a`b\n![x](u)"), " ```\n\\![x](u)\n``` a`b\n\\![x](u)");
    assert_eq!(content("application/json", "{\"a\":\"```\\n![x](u)\"}"), "````\n{\"a\":\"```\\n![x](u)\"}\n````");
    assert_eq!(content("application/xml", "<a/>\n```\n<img src=x>"), "````\n<a/>\n```\n<img src=x>\n````");
}
