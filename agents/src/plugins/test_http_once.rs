#[test]
fn a_write_accepted_before_timeout_cannot_spend_its_grant_again() {
    use std::io::Read;
    use std::sync::mpsc;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}",listener.local_addr().unwrap());
    let (sent,received) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let until = std::time::Instant::now()+std::time::Duration::from_secs(3);
        loop {
            match listener.accept() {
                Ok((mut socket,_)) => {
                    // The accepted socket keeps the listener's non-blocking mode on Windows, so a read before
                    // the request arrived failed with WouldBlock (10035); the reads below wait instead
                    socket.set_nonblocking(false).unwrap();
                    socket.set_read_timeout(Some(std::time::Duration::from_secs(1))).unwrap();
                    let mut request = Vec::new();
                    let mut bytes = [0u8;1024];
                    while !request.ends_with(b"accepted-once") {
                        let count = socket.read(&mut bytes).unwrap();
                        assert!(count>0); request.extend_from_slice(&bytes[..count]);
                        assert!(request.len()<8192);
                    }
                    assert!(request.starts_with(b"POST /accepted HTTP/1.1\r\n"));
                    sent.send(()).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(600));
                    return;
                }
                Err(error) if error.kind()==std::io::ErrorKind::WouldBlock => {
                    assert!(std::time::Instant::now()<until,"host never sent the approved write");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(error) => panic!("fixture accept failed: {error}"),
            }
        }
    });
    let mut net = access(&[("OWN_URL",&base)]);
    let grant = crate::plugins::http::prepare(&json!({"url":"https://fixture.test/accepted",
        "method":"POST","text":"accepted-once","timeout_ms":250})).unwrap();
    net.authorize(grant);
    // Test-only trusted URL adapter, as used by other transport fixtures.
    net.approved.as_mut().unwrap().url="{{url:OWN_URL}}/accepted".into();
    let input = br#"{"method":"APPROVED_HTTP","url":"https://ignored.test/"}"#;
    let failed = net.fetch(input);
    assert_eq!(code(&failed),"network");
    received.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
    assert_eq!(code(&net.fetch(input)),"approval_required");
    assert_eq!(net.requests,1,"the lost response must not cause a second transport call");
    worker.join().unwrap();
}

#[test]
fn a_grant_cannot_be_forged_or_reused() {
    let mut net=NetAccess::for_hosts(vec![]);
    net.api_only=true;
    assert_eq!(code(&net.fetch(br#"{"method":"POST","url":"https://site.test"}"#)), "approval_required");
    net.api_only=false;
    let raw=br#"{"method":"APPROVED_HTTP","url":"https://other.test","approved":true}"#;
    assert_eq!(code(&net.fetch(raw)),"approval_required");
    for method in ["PUT","PATCH","DELETE"] {
        let req=json!({"method":method,"url":"https://site.test"});
        assert_eq!(code(&net.fetch(req.to_string().as_bytes())),"bad_request");
        net.authorize(crate::plugins::http::prepare(&req).unwrap());
        let post=br#"{"method":"POST","url":"https://other.test","body":"outside"}"#;
        assert_eq!(code(&net.fetch(post)),"approval_required");
        let reply=net.fetch(raw);
        assert_eq!(code(&reply),"no_permission");
        assert!(reply["error"].as_str().unwrap().contains("site.test"));
        assert_eq!(code(&net.fetch(raw)),"approval_required");
        assert_eq!(code(&net.fetch(post)),"approval_required");
        net=NetAccess::for_hosts(vec![]);
    }
}

#[test]
fn a_query_credential_reaches_the_wire_once_and_not_the_response_url() {
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    let worker=std::thread::spawn(move || {
        let until=std::time::Instant::now()+std::time::Duration::from_secs(3);
        let mut socket=loop {
            match listener.accept() {
                Ok((socket,_)) => break socket,
                Err(error) if error.kind()==std::io::ErrorKind::WouldBlock => {
                    assert!(std::time::Instant::now()<until,"approved query request was not sent");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(error) => panic!("fixture accept failed: {error}"),
            }
        };
        // The accepted socket keeps the listener's non-blocking mode on Windows (see above)
        socket.set_nonblocking(false).unwrap();
        socket.set_read_timeout(Some(std::time::Duration::from_secs(1))).unwrap();
        let mut request=Vec::new();
        let mut bytes=[0;1024];
        while !request.ends_with(b"\r\n\r\n") {
            let count=socket.read(&mut bytes).unwrap();
            assert!(count>0);request.extend_from_slice(&bytes[..count]);
            assert!(request.len()<=4096);
        }
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
        String::from_utf8(request).unwrap()
    });
    let mut grant=crate::plugins::http::prepare(&json!({"url":"https://fixture.test/data?tag=a&tag=b"})).unwrap();
    query_key::apply(&mut grant,"api_key".into(),"fixture-only+/=&?").unwrap();
    let query=grant.url.query().unwrap().to_owned();
    let mut net=access(&[("OWN_URL",&base)]);
    net.authorize(grant);
    net.approved.as_mut().unwrap().url=format!("{{{{url:OWN_URL}}}}/data?{query}");
    let result=net.fetch(br#"{"method":"APPROVED_HTTP","url":""}"#);
    assert_eq!(result["status"],200);
    assert_eq!(result["final_url"],format!("{base}/data?tag=a&tag=b"));
    assert!(!result.to_string().contains("fixture-only"));
    let wire=worker.join().unwrap();
    assert!(wire.starts_with("GET /data?tag=a&tag=b&api_key=fixture-only%2B%2F%3D%26%3F HTTP/1.1"));
    assert!(wire.to_ascii_lowercase().contains("cache-control: no-store"));
    assert_eq!(code(&net.fetch(br#"{"method":"APPROVED_HTTP","url":""}"#)),"approval_required");
}

#[test]
fn query_metadata_cannot_be_forged_and_encoded_echoes_are_private() {
    let forged: Request=serde_json::from_value(json!({"url":"https://site.test/?api_key=caller",
        "private_query":"api_key"})).unwrap();
    assert!(forged.private_query.is_none());
    let body="key=fixture-only%2B%2F%3D%26%3F";
    for reply in ["HTTP/1.1 302 Found\r\nLocation: https://other.test/\r\nContent-Length: 0\r\n\r\n".to_owned(),
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",body.len())] {
        let port=local_server(vec![reply.clone()]);
        let base=format!("http://127.0.0.1:{port}");
        let mut net=access(&[("OWN_URL",&base)]);
        let mut grant=crate::plugins::http::prepare(&json!({"url":"https://fixture.test/data"})).unwrap();
        query_key::apply(&mut grant,"api_key".into(),"fixture-only+/=&?").unwrap();
        let query=grant.url.query().unwrap().to_owned();
        net.authorize(grant);
        net.approved.as_mut().unwrap().url=format!("{{{{url:OWN_URL}}}}/data?{query}");
        let result=net.fetch(br#"{"method":"APPROVED_HTTP","url":""}"#);
        assert_eq!(code(&result),if reply.starts_with("HTTP/1.1 302") {"redirect_blocked"} else {"private_response"});
        assert!(!result.to_string().contains("fixture-only"));
    }
}
