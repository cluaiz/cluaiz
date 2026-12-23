//! Redirects: each destination is a new address with its own robots.txt.
use super::test_site::{handle, handle_read, Fake};
use serde_json::{json, Value};

/// `acme.test` moves to `www.acme.test`; there `/old` moves to `/new/` and `/out` to another website
fn site(request: &Value) -> Value {
    let url = request["url"].as_str().unwrap();
    let moved = |to: &str| json!({"status":301,"final_url":url,"location":to});
    let page = |body: &str| json!({"status":200,"final_url":url,"content_type":"text/html","body":body,"truncated":false});
    match url {
        "https://acme.test/robots.txt" => moved("http://www.acme.test/robots.txt"),
        "https://acme.test/" => moved("https://www.acme.test/"),
        "https://www.acme.test/robots.txt" => page("User-agent: *\nDisallow: /secret"),
        "https://www.acme.test/" => page("<a href=/old>a</a><a href=/out>b</a><a href=/hop>c</a>"),
        "https://www.acme.test/old" => moved("https://www.acme.test/new/"),
        "https://www.acme.test/new/" => page("<title>New</title>"),
        "https://www.acme.test/out" => moved("https://evil.test/"),
        "https://www.acme.test/hop" => moved("https://www.acme.test/secret"),
        "https://www.acme.test/loop" => moved("https://www.acme.test/loop"),
        _ => panic!("unexpected address {url}"),
    }
}

#[test]
fn a_crawl_starts_where_the_address_leads_and_never_leaves_that_website() {
    let mut http = Fake::new(site);
    let out = handle(br#"{"url":"acme.test","max_pages":15}"#, &mut http);
    assert_eq!(out["url"], "https://www.acme.test/", "{out}");
    let pages: Vec<_> = out["pages"].as_array().unwrap().iter().map(|page| (page["url"].as_str().unwrap(), page["status"].as_str().unwrap())).collect();
    assert_eq!(pages, [("https://www.acme.test/", "success"), ("https://www.acme.test/new/", "success"), ("https://www.acme.test/out", "error")]);
    assert_eq!((&out["blocked"], &out["requests"]), (&json!(1), &json!(http.calls.len())));
    assert!(!http.calls.iter().any(|url| url.contains("evil") || url.contains("secret")));
}

#[test]
fn a_page_is_read_where_it_moved_and_robots_of_that_place_decide() {
    let mut http = Fake::new(site);
    let out = handle_read(br#"{"url":"https://www.acme.test/old"}"#, &mut http);
    assert_eq!((&out["title"], &out["url"], &out["refresh"]["url"]), (&json!("New"), &json!("https://www.acme.test/new/"), &json!("https://www.acme.test/new/")));
    for (path, asked) in [("hop", 2), ("loop", 7)] {
        let mut http = Fake::new(site);
        let input = json!({"url":format!("https://www.acme.test/{path}")}).to_string();
        assert_eq!(handle_read(input.as_bytes(), &mut http)["status"], "error");
        assert_eq!(http.calls.len(), asked, "{path}");
    }
}

#[test]
fn a_crawl_stops_at_the_request_limit_and_goes_on_later() {
    // Every page is on a website of its own, which costs a robots.txt too
    let origins: Vec<String> = (0..8).map(|i| format!("https://s{i}.test")).collect();
    let links: String = origins.iter().map(|origin| format!("<a href={origin}/>x</a>")).collect();
    let mut http = Fake::new(|r| json!({"status":200,"final_url":r["url"],"content_type":"text/html","truncated":false,
        "body":if r["url"].as_str().unwrap().ends_with("robots.txt") { "" } else { &links }}));
    let mut args = json!({"url":"https://site.test/","max_pages":15,"allowed_origins":origins});
    let first = handle(args.to_string().as_bytes(), &mut http);
    assert_eq!((&first["requests"], &first["failed"], &first["pending"]), (&json!(16), &json!(0), &json!(1)), "{first}");
    args["continuation"] = first["continuation"].clone();
    let rest = handle(args.to_string().as_bytes(), &mut http);
    assert_eq!((rest["pages"].as_array().unwrap().len(), &rest["continuation"]), (1, &Value::Null));
}
