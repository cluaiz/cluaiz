#[test]
fn a_get_after_post_drops_the_body_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        let mut data = [0; 4096];
        let (mut first, _) = listener.accept().unwrap();
        let _ = first.read(&mut data).unwrap();
        first.write_all(b"HTTP/1.1 303 See Other\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        let (mut second, _) = listener.accept().unwrap();
        let n = second.read(&mut data).unwrap();
        second.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        String::from_utf8_lossy(&data[..n]).to_lowercase()
    });
    let request = br#"{"url":"{{url:OWN_URL}}/","method":"POST","body":"x","headers":{"Content-Length":"1","Content-Type":"text/plain"}}"#;
    let reply = access(&[("OWN_URL", &base)]).fetch(request);
    assert_eq!(reply["status"], 200, "{reply}");
    let wire = worker.join().unwrap();
    assert!(wire.starts_with("get /next "));
    assert!(!wire.contains("content-length: 1") && !wire.contains("content-type:"));
}

#[test]
fn api_reads_do_not_repair_invalid_json_bytes() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let _ = socket.read(&mut [0; 4096]).unwrap();
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 3\r\nConnection: close\r\n\r\n\"\xff\"").unwrap();
    });
    let reply = access(&[("OWN_URL", &base)]).fetch(br#"{"url":"{{url:OWN_URL}}/","method":"GET_NO_REDIRECT"}"#);
    assert_eq!(code(&reply), "invalid_encoding");
    assert!(reply.get("body").is_none());
}

#[test]
fn read_verbs_use_the_wire_method_and_hide_cookies() {
    for verb in ["HEAD", "OPTIONS"] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut data = [0; 4096];
            let n = socket.read(&mut data).unwrap();
            socket.write_all(b"HTTP/1.1 200 OK\r\nAllow: GET, HEAD\r\nSet-Cookie: no=yes\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            String::from_utf8_lossy(&data[..n]).to_string()
        });
        let request = json!({"url":"{{url:OWN_URL}}/probe","method":verb,"timeout_ms":3000});
        let reply = access(&[("OWN_URL", &base)]).fetch(request.to_string().as_bytes());
        assert_eq!(reply["status"], 200, "{reply}");
        assert!(worker.join().unwrap().starts_with(&format!("{verb} /probe ")));
        assert_eq!(reply["allow"], "GET, HEAD");
        assert_eq!(reply["body"], "");
        assert!(!reply.to_string().contains("no=yes"));
    }
}

#[test]
fn metadata_requests_cannot_send_bodies_or_follow_redirects() {
    for method in ["HEAD", "OPTIONS"] {
        for status in [301, 302, 303, 307, 308] {
            let port = local_server(vec![format!("HTTP/1.1 {status} Redirect\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n")]);
            let base = format!("http://127.0.0.1:{port}");
            let mut net = access(&[("OWN_URL", &base)]);
            let mut req = json!({"url":"{{url:OWN_URL}}/","method":method});
            assert_eq!(code(&net.fetch(req.to_string().as_bytes())), "redirect_blocked");
            req["body"] = json!("data");
            assert_eq!(code(&net.fetch(req.to_string().as_bytes())), "bad_request");
        }
    }
    let mut net = NetAccess::for_hosts(vec![]);
    assert_eq!(code(&net.fetch(br#"{"method":"HEAD","url":"https://site.test","timeout_ms":0}"#)), "bad_request");
    assert_eq!(code(&net.fetch(br#"{"method":"OPTIONS","url":"https://site.test"}"#)), "no_permission");
}

#[test]
fn redirects_never_replay_post_across_ports() {
    for status in [301, 302, 303, 307, 308] {
        let port = local_server(vec![format!("HTTP/1.1 {status} Redirect\r\nLocation: http://127.0.0.1:1/next\r\nContent-Length: 0\r\n\r\n")]);
        let base = format!("http://127.0.0.1:{port}");
        let mut net = access(&[("OWN_URL", &base)]);
        let reply = net.fetch(br#"{"method":"POST","url":"{{url:OWN_URL}}/","body":"example"}"#);
        assert_eq!(code(&reply), if status < 307 { "blocked" } else { "redirect_blocked" });
    }
}
