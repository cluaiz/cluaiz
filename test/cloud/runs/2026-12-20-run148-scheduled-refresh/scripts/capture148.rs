
#[test]
fn capture_refresh_for_scheduler() {
    let mut rows = Vec::new();
    for i in 0..104 {
        let mut args = json!({"url":format!("https://site.test/{i}"),"refresh":{}});
        let old = read(&args,page("\"first\"","before"),json!({}));
        args["refresh"] = old["refresh"].clone();
        let response = match i {
            2 | 39 | 77 => page("\"second\"", "after"),
            100 => json!({"status":429,"retry_after":"60"}),
            101 => json!({"status":503}),
            102 => json!({"status":200,"body":"partial","truncated":true}),
            103 => page("\"first\"", "before"),
            _ => json!({"status":304}),
        };
        let reply = read(&args,response,json!({"If-None-Match":"\"first\"","If-Modified-Since":DATE}));
        rows.push(json!({"id":i,"old":old,"reply":reply}));
    }
    std::fs::write(std::env::var("CAPTURE").unwrap(),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
}
