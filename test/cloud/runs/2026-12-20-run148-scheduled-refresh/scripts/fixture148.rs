// Test-only HTTP adapter. No outbound request. Only the two fixture URLs exist.
pub struct Engine;
impl Http for Engine {
    fn fetch(&mut self, r: &Value) -> Value {
        use serde_json::json;
        let url = &r["url"];
        if r["method"] != "GET_NO_REDIRECT" { return json!({"error":"wrong method"}); }
        if url == "https://site.test/robots.txt" {
            return json!({"status":404,"final_url":url});
        }
        if url != "https://site.test/news" { return json!({"error":"wrong address"}); }
        match r["headers"]["If-None-Match"].as_str() {
            Some("\"new\"") => json!({"status":304,"final_url":url,"etag":"\"new\""}),
            None => json!({"status":200,"final_url":url,"etag":"\"new\"","truncated":false,
                           "body":"<p>updated</p>","content_type":"text/html"}),
            _ => json!({"error":"unexpected etag"}),
        }
    }
}
