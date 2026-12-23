//! Exact HTTPS origins only. Listing a subdomain never grants its siblings or parent.
use super::{discovery, error};
use serde_json::Value;
use url::Url;

pub struct Origins(Vec<String>);

impl Origins {
    pub fn parse(args: &Value, seed: &Url) -> Result<Self, Value> {
        let mut names = vec![seed.origin().ascii_serialization()];
        if let Some(raw) = args.get("allowed_origins") {
            let list = raw.as_array().filter(|v| (1..=8).contains(&v.len()))
                .ok_or_else(|| error("Use 1 to 8 exact HTTPS allowed_origins"))?;
            for value in list {
                let url = discovery::seed(value)?;
                if url.path() != "/" || url.query().is_some() || value.as_str().is_some_and(|v| v.contains('#')) {
                    return Err(error("An allowed origin has no path, query or fragment"));
                }
                names.push(url.origin().ascii_serialization());
            }
        }
        names.sort();
        names.dedup();
        Ok(Self(names))
    }

    pub fn allows(&self, url: &Url) -> bool { self.0.contains(&url.origin().ascii_serialization()) }
    pub fn names(&self) -> &[String] { &self.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn origins_are_exact_including_ports_and_subdomains() {
        let seed = Url::parse("https://example.org/").unwrap();
        let scope = Origins::parse(&json!({"allowed_origins":["https://docs.example.org:8443"]}), &seed).unwrap();
        assert!(scope.allows(&seed));
        assert!(scope.allows(&Url::parse("https://docs.example.org:8443/a").unwrap()));
        assert!(!scope.allows(&Url::parse("https://docs.example.org/a").unwrap()));
        assert!(!scope.allows(&Url::parse("https://other.example.org/").unwrap()));
        for raw in [json!([]),json!(["https://other.org/path"]),json!(["http://other.org"]),json!(["https://other.org/#x"])] {
            assert!(Origins::parse(&json!({"allowed_origins":raw}), &seed).is_err());
        }
    }
}
