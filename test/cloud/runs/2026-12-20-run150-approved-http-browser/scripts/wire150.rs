#[test]
fn approved_wasm_writes_on_a_trusted_fixture() {
    let wasm = std::path::PathBuf::from(std::env::var_os("HTTP_WASM").unwrap());
    let project=crate::workspace::projects::Projects::shared().create(&format!("wire-{}",uuid::Uuid::new_v4()),None).unwrap();
    let scope=crate::plugins::http::connection::Scope::owner(&project.work_dir,true).unwrap();
    let config=cluaiz_core::EnvironmentManager::current().config_dir();
    let reference=format!("connection:{}:orders",project.project.id);
    for (i,method) in ["POST","PUT","PATCH","DELETE"].iter().enumerate() {
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let base=format!("http://{}",listener.local_addr().unwrap());
        let mut net=access(&[("OWN_URL",&base)]);
        let input=json!({"connection":reference,"method":method,"url":"https://fixture.test/items?id=7","json":{"units":3}});
        let sentinel="test-header-only";
        let field=if i%2==0 {"authorization"} else {"x-api-key"};
        let auth=if i%2==0 {format!("Bearer {sentinel}")} else {sentinel.to_owned()};
        let kind=if i%2==0 {"bearer"} else {"api_key"};
        let raw=json!({"origin":"https://fixture.test","kind":kind,"methods":[method],"secret":sentinel});
        scope.save(&config,&reference,&raw.to_string()).unwrap();
        let grant=crate::plugins::http::grant(&input,Some(&scope)).unwrap();
        scope.save(&config,&reference,"").unwrap();
        net.authorize(grant);
        // Substitute only the test fixture's trusted destination. The production parser rejects this syntax.
        net.approved.as_mut().unwrap().url="{{url:OWN_URL}}/items?id=7".into();
        let worker=std::thread::spawn(move || {
            let (mut stream,_)=listener.accept().unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(4))).unwrap();
            let mut data=Vec::new();
            while !data.ends_with(br#"{"units":3}"#) {
                let mut buf=[0;1024];
                let n=stream.read(&mut buf).unwrap();
                assert!(n>0 && data.len()<8192);
                data.extend(&buf[..n]);
            }
            let body=if i==3 {sentinel} else {"ok"};
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            String::from_utf8(data).unwrap()
        });
        let payload=json!({"operation":"spend_approval","method":method}).to_string();
        let bytes=crate::plugins::wasm::run_file(&wasm,payload.as_bytes(),None,net).unwrap();
        let response:Value=serde_json::from_slice(&bytes).unwrap();
        assert!(!response.to_string().contains(sentinel));
        if i==3 { assert_eq!(response["code"],"private_response"); } else { assert_eq!(response["text"],"ok"); }
        let wire=worker.join().unwrap();
        assert!(wire.starts_with(&format!("{method} /items?id=7 HTTP/1.1")));
        assert!(wire.contains(&format!("{field}: {auth}")));
        println!("{method} exact target, body, {field} and response checked");
    }
}
