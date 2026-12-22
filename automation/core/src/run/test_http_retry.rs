use super::*;

#[test]
fn native_sql_write_is_never_automatically_retried() {
    assert_eq!(http_read("tool","mcp:sql-database-write/execute_sql",&json!({"sql":"SELECT 1"})),Some(false));
    assert_eq!(http_read("call","tools.call",&json!({"kind":"mcp","name":"sql-database-write"})),Some(false));
    assert_eq!(http_read("tool","mcp:sql-database/execute_sql",&json!({"sql":"SELECT 1"})),None);
    assert_eq!(http_read("tool","mcp:mongodb-write/insert-many",&json!({})),Some(false));
    assert_eq!(http_read("call","tools.call",&json!({"kind":"mcp","name":"mongodb-write"})),Some(false));
}

#[test]
fn http_write_is_never_a_retry_candidate() {
    for (method,read) in [("POST",false),("PUT",false),("PATCH",false),("DELETE",false),
                           ("GET",true),("HEAD",true),("OPTIONS",true),("other",false)] {
        let input=json!({"method":method});
        assert_eq!(http_read("tool","plugin:http-request/http_request",&input),Some(read));
        assert_eq!(http_read("call","tools.call",&json!({"kind":"plugin","name":"http-request","input":input})),Some(read));
        assert_eq!(http_read("tool","plugin:other/http_request",&input),None);
    }
}

#[test]
fn http_read_reuses_the_flow_clock_and_ceiling() {
    let retry=Retry::of(Some(&json!({"max":1,"jitter":false,"max_delay":"10s"}))).unwrap();
    for status in [429,503] {
        for (header,ms) in [("3",3000),("60",10000),("bad",5000)] {
            let error=http_delay(&json!({"status":"response","http_status":status,"headers":{"retry_after":header}})).unwrap();
            assert!(retry.allows(&error,0));
            assert!(!retry.allows(&error,1));
            assert_eq!(retry.wait_ms(0,&error),ms);
        }
    }
    assert!(http_delay(&json!({"status":"response","http_status":403})).is_none());
}
