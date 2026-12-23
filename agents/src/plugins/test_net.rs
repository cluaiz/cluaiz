use super::*;
use std::io::Write;
use std::net::TcpListener;

#[test]
fn the_users_choice_switches_the_network() {
    let dir = std::env::temp_dir().join(format!("cluaiz-net-perm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"permissions": {"network": {"info": "x", "access": "strict", "hosts": ["api.example.com"]}}});
    let on = NetAccess::for_plugin("p", &manifest, &dir);
    assert!(on.allowed);
    assert!(!on.host_allowed(&Url::parse("https://other.example.org/").unwrap()), "strict access limits the plugin");
    let full = json!({"permissions": {"network": {"info": "x", "access": "full", "hosts": ["api.example.com"]}}});
    assert!(NetAccess::for_plugin("p", &full, &dir).host_allowed(&Url::parse("https://other.example.org/").unwrap()), "full access reaches any host");
    crate::permissions::set(&dir, "plugin", "p", "network", false).unwrap();
    let mut off = NetAccess::for_plugin("p", &manifest, &dir);
    let answer = off.fetch(br#"{"url":"https://api.example.com/"}"#);
    assert_eq!(answer["code"], "permission_off");
    assert!(answer["error"].as_str().unwrap().contains("cluaiz plugin permission p network on"));
    let undeclared = NetAccess::for_plugin("q", &json!({}), &dir).fetch(br#"{"url":"https://api.example.com/"}"#);
    assert_eq!(undeclared["code"], "no_permission");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn single_hop_get_still_checks_network_permissions() {
    let mut access = NetAccess::for_hosts(vec!["api.example.com".into()]);
    let answer = access.fetch(br#"{"url":"https://other.example.com/","method":"GET_NO_REDIRECT"}"#);
    assert_eq!(answer["code"], "no_permission");
}

#[test]
fn a_flow_module_reaches_only_its_hosts() {
    let mut access = NetAccess::for_hosts(vec!["api.example.com".into(), "*.github.com".into()]);
    let refused = access.fetch(br#"{"url":"https://evil.example.net/x"}"#);
    assert_eq!(refused["code"], "no_permission");
    assert!(access.host_allowed(&Url::parse("https://api.github.com/").unwrap()));
    assert!(!access.host_allowed(&Url::parse("https://github.com.evil.net/").unwrap()));
    assert_eq!(NetAccess::for_hosts(vec![]).fetch(br#"{"url":"https://api.example.com/"}"#)["code"], "no_permission");
}

fn access(settings: &[(&str, &str)]) -> NetAccess {
    let settings = settings.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut access = NetAccess::new(vec!["KEY".to_string(), "OWN_URL".to_string()], settings);
    access.allowed = true;
    access
}

#[test]
fn a_key_goes_only_where_the_plugin_may_reach() {
    let url = Url::parse("https://api.example.com/").unwrap();
    let mut strict = access(&[("KEY", "abc")]);
    strict.hosts = Some(vec!["api.example.com".into()]);
    assert_eq!(strict.fill_secrets("Bearer {{secret:KEY}}", &url).ok().as_deref(), Some("Bearer abc"));
    let other = Url::parse("https://evil.example.net/").unwrap();
    assert!(strict.fill_secrets("{{secret:KEY}}", &other).is_err(), "strict access keeps a key to its hosts");
    assert!(strict.fill_secrets("{{secret:UNLISTED}}", &url).is_err(), "a name not in env is refused");
}

fn code(answer: &Value) -> &str {
    answer["code"].as_str().unwrap_or("")
}

#[test]
fn a_plugin_without_the_permission_cannot_call() {
    let answer = NetAccess::none().fetch(br#"{"url":"https://example.com"}"#);
    assert_eq!(code(&answer), "no_permission");
}

#[test]
fn local_and_private_addresses_are_refused() {
    for url in [
        "https://127.0.0.1/",
        "https://localhost/",
        "https://0x7f.1/",
        "https://10.0.0.1/",
        "https://169.254.169.254/latest/meta-data/",
        "https://192.168.1.1/",
        "https://[::1]/",
        "https://[::ffff:127.0.0.1]/",
    ] {
        let answer = access(&[]).fetch(json!({ "url": url }).to_string().as_bytes());
        assert_eq!(code(&answer), "blocked", "{url}: {answer}");
    }
}

#[test]
fn a_nat64_address_counts_as_the_address_inside_it() {
    assert!(is_public("64:ff9b::2cd7:2032".parse().unwrap()));
    assert!(!is_public("64:ff9b::7f00:1".parse().unwrap()));
    assert!(!is_public("64:ff9b::a9fe:a9fe".parse().unwrap()));
    assert!(!is_public("64:ff9b:1::1".parse().unwrap()));
}

#[test]
fn plain_http_and_other_schemes_are_refused() {
    for url in ["http://example.com/", "file:///etc/passwd", "ftp://example.com/"] {
        let answer = access(&[]).fetch(json!({ "url": url }).to_string().as_bytes());
        assert_eq!(code(&answer), "blocked", "{url}: {answer}");
    }
}

#[test]
fn a_url_with_a_password_is_refused() {
    let answer = access(&[]).fetch(br#"{"url":"https://me:secret@example.com/"}"#);
    assert_eq!(code(&answer), "blocked");
}

#[test]
fn a_secret_that_is_not_set_is_reported_without_a_request() {
    let answer = access(&[]).fetch(
        br#"{"url":"https://api.example.com/","headers":{"Authorization":"Bearer {{secret:KEY}}"}}"#,
    );
    assert_eq!(code(&answer), "missing_setting");
}

#[test]
fn requests_per_call_are_limited() {
    let mut net = access(&[]);
    for _ in 0..MAX_REQUESTS {
        net.fetch(br#"{"url":"https://127.0.0.1/"}"#);
    }
    assert_eq!(code(&net.fetch(br#"{"url":"https://127.0.0.1/"}"#)), "limit");
}

/// Answers each connection in turn with the given raw responses
fn local_server(responses: Vec<String>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer);
            let _ = stream.write_all(response.as_bytes());
        }
    });
    port
}

#[test]
fn single_hop_metadata_is_bounded_and_selective() {
    let port = local_server(vec![
        "HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nLast-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\nSet-Cookie: ignore=yes\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".into(),
        "HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n".into(),
        format!("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 60\r\nETag: {}\r\nLast-Modified: a\r\nLast-Modified: b\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", "x".repeat(513)),
    ]);
    let base = format!("http://127.0.0.1:{port}");
    let mut http = access(&[("OWN_URL", base.as_str())]);
    let request = br#"{"url":"{{url:OWN_URL}}/doc","method":"GET_NO_REDIRECT"}"#;
    let a = http.fetch(request);
    assert_eq!(a["etag"], "\"v1\"");
    assert_eq!(a["last_modified"], "Wed, 21 Oct 2015 07:28:00 GMT");
    assert!(!a.to_string().contains("ignore=yes"));
    let b = http.fetch(br#"{"url":"{{url:OWN_URL}}/doc","method":"GET_NO_REDIRECT","headers":{"If-None-Match":"\"v1\""}}"#);
    assert_eq!(b["status"], 304);
    assert_eq!(b["body"], "");
    let c = http.fetch(request);
    assert_eq!(c["retry_after"], "60");
    assert!(c.get("etag").is_none() && c.get("last_modified").is_none());
}

include!("test_http_reads.rs");
include!("test_http_once.rs");

#[test]
fn crawl_get_refuses_a_redirect_before_following_it() {
    let response = "HTTP/1.1 302 Found\r\nLocation: /private\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let port = local_server(vec![response.into()]);
    let base = format!("http://127.0.0.1:{port}");
    let answer = access(&[("OWN_URL", base.as_str())]).fetch(br#"{"url":"{{url:OWN_URL}}/go","method":"GET_NO_REDIRECT"}"#);
    assert_eq!(code(&answer), "redirect_blocked", "{answer}");
}

#[test]
fn the_page_reader_only_reads_public_addresses_and_is_told_of_a_redirect() {
    for url in ["https://127.0.0.1/", "https://192.168.1.1/", "http://example.com/", "https://me:secret@example.com/"] {
        let request = json!({ "url": url, "method": "GET_NO_REDIRECT" }).to_string();
        assert_eq!(code(&NetAccess::for_reader().fetch(request.as_bytes())), "blocked", "{url}");
    }
    for method in ["GET", "POST", "HEAD", "APPROVED_HTTP"] {
        let request = json!({ "url": "https://example.com/", "method": method }).to_string();
        assert_ne!(code(&NetAccess::for_reader().fetch(request.as_bytes())), "", "{method}");
    }
    let port = local_server(vec!["HTTP/1.1 302 Found\r\nLocation: /private\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()]);
    let base = format!("http://127.0.0.1:{port}");
    let mut reader = access(&[("OWN_URL", base.as_str())]);
    reader.reader = true;
    let answer = reader.fetch(br#"{"url":"{{url:OWN_URL}}/go","method":"GET_NO_REDIRECT"}"#);
    assert_eq!(answer["location"], format!("{base}/private"), "{answer}");
    assert!(answer.get("body").is_none());
}

#[test]
fn the_address_the_user_chose_may_be_local() {
    let port = local_server(vec!["HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".into()]);
    let base = format!("http://127.0.0.1:{port}/");
    let answer = access(&[("OWN_URL", base.as_str())]).fetch(br#"{"url":"{{url:OWN_URL}}/search?q=x"}"#);
    assert_eq!(answer["status"], 200, "{answer}");
    assert_eq!(answer["body"], "ok");
}

#[test]
fn a_redirect_cannot_leave_the_chosen_address_for_another_local_one() {
    let redirect = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/secret\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let port = local_server(vec![redirect.into()]);
    let base = format!("http://127.0.0.1:{port}");
    let answer = access(&[("OWN_URL", base.as_str())]).fetch(br#"{"url":"{{url:OWN_URL}}/"}"#);
    assert_eq!(code(&answer), "blocked", "{answer}");
}

#[test]
fn a_tool_is_asked_only_for_the_settings_its_manifest_names() {
    let root = std::env::temp_dir().join(format!("cluaiz-user-settings-{}", uuid::Uuid::new_v4()));
    let (plugin, server, config) = (root.join("search"), root.join("docs"), root.join("config"));
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::create_dir_all(&server).unwrap();
    std::fs::write(
        plugin.join("package.json"),
        r#"{"id":"search","permissions":{"network":{"info":"x","access":"full"}},"env":{"KEY":{"info":"a key","need":"required"},"BASE_URL":{"info":"your server"}}}"#,
    )
    .unwrap();
    std::fs::write(server.join("package.json"), r#"{"id":"docs","env":{"TOKEN":{"info":"a token"}}}"#).unwrap();

    let names = |kind: &str, dir: &Path| -> Vec<(String, bool, bool)> {
        user_settings(kind, dir, &config).into_iter().map(|s| (s.name, s.required, s.set)).collect()
    };
    assert_eq!(names("plugin", &plugin), [("BASE_URL".into(), false, false), ("KEY".into(), true, false)]);
    assert_eq!(names("mcp", &server), [("TOKEN".into(), false, false)]);
    assert_eq!(names("skill", &plugin).len(), 2, "every tool type follows the same rule");

    save_user_setting("plugin", &plugin, "KEY", " abc ", &config).unwrap();
    assert_eq!(read_settings("search", &config).get("KEY").map(String::as_str), Some("abc"));
    assert!(names("plugin", &plugin).contains(&("KEY".into(), true, true)));
    // A name the manifest does not give is refused, and nothing is written
    let refused = save_user_setting("plugin", &plugin, "OTHER", "x", &config).unwrap_err();
    assert!(refused.contains("BASE_URL, KEY"), "{refused}");
    assert!(read_settings("search", &config).get("OTHER").is_none());
    // Empty removes it
    save_user_setting("plugin", &plugin, "KEY", "", &config).unwrap();
    assert!(read_settings("search", &config).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_saved_setting_reaches_only_its_own_plugin() {
    let folder = std::env::temp_dir().join(format!("cluaiz-net-{}", uuid::Uuid::new_v4()));
    save_setting("one", "KEY", "abc", &folder).unwrap();
    save_setting("two", "OTHER", "def", &folder).unwrap();
    assert_eq!(read_settings("one", &folder).get("KEY").map(String::as_str), Some("abc"));
    assert!(read_settings("one", &folder).get("OTHER").is_none());
    save_setting("one", "KEY", "", &folder).unwrap();
    assert!(settings_set("one", &folder).is_empty());
    assert_eq!(settings_set("two", &folder), ["OTHER"]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_large_answer_is_cut_at_the_limit() {
    let port = local_server(vec!["HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789".into()]);
    let base = format!("http://127.0.0.1:{port}");
    let answer =
        access(&[("OWN_URL", base.as_str())]).fetch(br#"{"url":"{{url:OWN_URL}}/","max_bytes":4}"#);
    assert_eq!(answer["body"], "0123");
    assert_eq!(answer["truncated"], true);
}

#[test]
fn an_ipv4_address_written_as_ipv6_and_site_local_ones_are_not_public() {
    for address in ["::7f00:1", "::a9fe:a9fe", "::808:808", "fec0::1", "feff::1"] {
        assert!(!is_public(address.parse().unwrap()), "{address}");
    }
    assert!(is_public("2606:4700:4700::1111".parse().unwrap()));
}

#[test]
fn settings_saved_at_once_are_all_kept() {
    let folder = std::env::temp_dir().join(format!("cluaiz-net-many-{}", uuid::Uuid::new_v4()));
    std::thread::scope(|threads| {
        for n in 0..24 {
            let folder = &folder;
            threads.spawn(move || save_setting(&format!("tool-{}", n % 3), &format!("K{n}"), "value", folder).unwrap());
        }
    });
    let kept: usize = (0..3).map(|tool| read_settings(&format!("tool-{tool}"), &folder).len()).sum();
    assert_eq!(kept, 24);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_damaged_settings_file_is_never_written_over() {
    let folder = std::env::temp_dir().join(format!("cluaiz-net-damaged-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("tool_settings.json");
    for damaged in ["{ \"one\": { \"KEY\": \"kept\" ", "[1]", "{ \"one\": 5 }"] {
        std::fs::write(&file, damaged).unwrap();
        for value in ["new", ""] {
            let error = save_setting("one", "OTHER", value, &folder).unwrap_err().to_string();
            assert!(error.contains("tool_settings.json") && !error.contains("kept"), "{error}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), damaged);
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// With a key, the whole answer is searched for it before the answer is cut
#[test]
fn a_cut_answer_to_a_call_with_a_key_is_shown_only_without_the_key() {
    let ask = |body: String| {
        let port = local_server(vec![format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())]);
        let base = format!("http://127.0.0.1:{port}");
        let mut net = access(&[("OWN_URL", &base)]);
        let mut grant = crate::plugins::http::prepare(&json!({ "url": "https://fixture.test/", "max_bytes": 20 })).unwrap();
        grant.headers.insert("authorization".into(), "Bearer fixture-only-key".into());
        net.authorize(grant);
        net.approved.as_mut().unwrap().url = "{{url:OWN_URL}}/".into();
        net.fetch(br#"{"method":"APPROVED_HTTP","url":""}"#)
    };
    let clean = ask(format!("\"{}\"", "a".repeat(100)));
    assert_eq!((clean["body"].as_str().map(str::len), &clean["truncated"]), (Some(20), &json!(true)), "{clean}");
    // Whole, cut in two by the limit, after the limit, and written with an escape
    for echo in ["fixture-only-key".to_owned(), format!("{}fixture-only-key", "a".repeat(10)), format!("{}fixture-only-key", "a".repeat(60)), format!("{}fixture-only-\\u006bey", "a".repeat(10))] {
        let answer = ask(format!("\"{echo}\""));
        assert_eq!(code(&answer), "private_response", "{answer}");
    }
}
