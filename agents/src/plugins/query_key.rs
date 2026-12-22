//! Host-only query credentials; no secret-bearing URL is returned to the plugin.
use super::super::Approved;
use anyhow::{ensure, Result};
use url::Url;

pub(in crate::plugins) fn apply(request: &mut Approved, parameter: String, secret: &str) -> Result<()> {
    ensure!(!request.url.query_pairs().any(|(name,_)| name.eq_ignore_ascii_case(&parameter)),
        "Omit the saved credential parameter from request arguments");
    let mut url = request.url.clone();
    url.query_pairs_mut().append_pair(&parameter,secret);
    ensure!(url.as_str().len()<=4096, "Credential-bearing URL exceeds 4096 bytes");
    request.url = url;
    request.private_query = Some(parameter);
    request.headers.insert("cache-control".into(),"no-store".into());
    Ok(())
}

pub(in crate::plugins) fn values(raw: &str, parameter: Option<&str>) -> Vec<String> {
    let (Ok(url), Some(parameter)) = (Url::parse(raw), parameter) else { return Vec::new() };
    url.query_pairs().filter(|(name,_)| name.as_ref()==parameter)
        .map(|(_,value)| value.into_owned()).collect()
}

pub(in crate::plugins) fn public_url(mut url: Url, parameter: Option<&str>) -> Url {
    if let Some(parameter) = parameter {
        let pairs: Vec<_> = url.query_pairs().filter(|(name,_)| name.as_ref()!=parameter)
            .map(|(name,value)|(name.into_owned(),value.into_owned())).collect();
        url.set_query(None);
        if !pairs.is_empty() { url.query_pairs_mut().extend_pairs(pairs); }
    }
    url
}
