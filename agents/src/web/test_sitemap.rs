use super::test_site::{handle, Fake};
use serde_json::{json, Value};

fn args() -> Value {
    json!({"url":"https://site.test/", "sitemap_url":"https://site.test/map", "max_pages":15})
}

fn run(input: Value, map: &str, child: &str, robots: &str) -> (Value, Vec<String>) {
    let mut host = Fake::new(|r| {
        assert_eq!(r["method"], "GET_NO_REDIRECT");
        let path = r["url"]
            .as_str()
            .unwrap()
            .strip_prefix("https://site.test")
            .unwrap();
        let body = match path {
            "/robots.txt" => robots,
            "/map" => map,
            path if path.starts_with("/sub") => child,
            _ => "<p>No links</p>",
        };
        json!({"status":200,"final_url":r["url"],"content_type":"text/html",
               "truncated":false,"body":body})
    });
    let answer = handle(input.to_string().as_bytes(), &mut host);
    (answer, host.calls)
}

#[test]
fn sitemap_only_page_and_filtered_resume() {
    let map = r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
        <url><loc>https://site.test/docs?q=1&amp;p=2</loc></url>
        <url><loc>https://site.test/docs?q=1&amp;p=2#dup</loc></url>
        <url><loc>https://site.test/docs/private</loc></url>
        <url><loc>https://site.test/other</loc></url>
        <url><loc>https://outside.test/docs</loc></url>
        </urlset>"#;
    let mut input = args();
    input["include_paths"] = json!(["/docs"]);
    input["exclude_paths"] = json!(["/docs/private"]);
    input["max_pages"] = json!(1);
    let (a, calls) = run(input.clone(), map, "", "");
    assert_eq!(calls.len(), 3);
    assert_eq!(a["pending"], 1);
    input["continuation"] = a["continuation"].clone();
    let (b, calls) = run(input.clone(), "", "", "");
    assert_eq!(b["sitemap_requests"], 0);
    assert_eq!(
        calls,
        [
            "https://site.test/robots.txt",
            "https://site.test/docs?q=1&p=2"
        ]
    );
    assert_eq!(b["pages"][0]["depth"], 1);
    let (blocked, calls) = run(input.clone(), "", "", "User-agent: *\nDisallow: /docs");
    assert_eq!(blocked["blocked"], 1);
    assert_eq!(calls.len(), 1);
    input["sitemap_url"] = json!("https://site.test/changed");
    assert!(run(input, "", "", "").1.is_empty());
}

#[test]
fn sitemap_index_budget_and_caps() {
    let maps: String = (0..4)
        .map(|i| format!("<sitemap><loc>https://site.test/sub{i}</loc></sitemap>"))
        .collect();
    let urls: String = (0..150)
        .map(|i| format!("<url><loc>https://site.test/d{i}</loc></url>"))
        .collect();
    let (result, calls) = run(
        args(),
        &format!("<sitemapindex>{maps}</sitemapindex>"),
        &format!("<urlset>{urls}</urlset>"),
        "",
    );
    assert_eq!(calls.len(), 16);
    assert_eq!(result["status"], "partial");
    assert_eq!(result["pages"].as_array().unwrap().len(), 11);
    assert_eq!(result["pending"], 117);
    assert_eq!(result["sitemap_requests"], 4);
    assert_eq!(result["sitemap_truncated"], true);
    assert!(!calls.iter().any(|c| c.ends_with("sub3")));
}

#[test]
fn sitemap_rejects_invalid_inputs_and_denied_maps() {
    for bad in [
        json!({"depth":0}),
        json!({"sitemap_url":"https://evil.test/"}),
        json!({"exclude_paths":["/map"]}),
        json!({"sitemap_url":"https://user@site.test/map"}),
    ] {
        let mut input = args();
        input
            .as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        assert!(run(input, "", "", "").1.is_empty());
    }
    let index = "<sitemapindex><sitemap><loc>https://site.test/sub</loc></sitemap></sitemapindex>";
    for (path, n) in [("/", 1), ("/map", 1), ("/sub", 2)] {
        let (result, calls) = run(
            args(),
            index,
            "",
            &format!("User-agent: *\nDisallow: {path}"),
        );
        assert_eq!(result["status"], "error");
        assert_eq!(calls.len(), n);
    }
    for bad in [
        "<html/>",
        "<urlset>",
        "<!DOCTYPE urlset [<!ENTITY x 'bad'>]><urlset/>",
        "<urlset><url/></urlset>",
        "<urlset><url><loc>file:///x</loc></url></urlset>",
        index,
    ] {
        assert_eq!(run(args(), bad, index, "").0["status"], "error");
    }
}

#[test]
fn sitemap_rejects_partial_or_redirected_xml() {
    for (status, cut) in [(200, true), (302, false), (403, false)] {
        let mut host = Fake::new(|r| {
            if r["url"] == "https://site.test/robots.txt" {
                return json!({"status":404,"final_url":r["url"]});
            }
            json!({"status":status,"truncated":cut,"final_url":r["url"],"body":"<urlset/>"})
        });
        assert_eq!(
            handle(args().to_string().as_bytes(), &mut host)["status"],
            "error"
        );
        assert_eq!(host.calls.len(), 2);
    }
}

#[test]
fn sitemap_urls_are_never_html_pages() {
    let root = "<sitemapindex><sitemap><loc>https://site.test/sub</loc></sitemap></sitemapindex>";
    let child = "<urlset><url><loc>https://site.test/map</loc></url>
        <url><loc>https://site.test/sub</loc></url></urlset>";
    let (reply, calls) = run(args(), root, child, "");
    assert_eq!(reply["status"], "success");
    assert_eq!(calls.len(), 4);
    assert_eq!(reply["pages"].as_array().unwrap().len(), 1);
}
