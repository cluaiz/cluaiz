//! Path prefixes a crawl keeps to. `/docs` is `/docs` and what is under it, not `/docstore`.
use super::error;
use serde_json::Value;
use url::Url;

pub struct Paths {
    include: Vec<String>,
    exclude: Vec<String>,
}

fn prefixes(args: &Value, name: &str, seed: &Url) -> Result<Vec<String>, Value> {
    let Some(list) = args.get(name) else {
        return Ok(Vec::new());
    };
    let invalid = || {
        error(format!(
            "{name} needs 1 to 32 normalized paths starting with /"
        ))
    };
    let items = list
        .as_array()
        .filter(|a| (1..=32).contains(&a.len()))
        .ok_or_else(invalid)?;
    items
        .iter()
        .map(|item| {
            let path = item.as_str().ok_or_else(invalid)?;
            if !path.starts_with('/')
                || path.starts_with("//")
                || path.len() > 2048
                || seed.join(path).map_err(|_| invalid())?.path() != path
            {
                return Err(invalid());
            }
            Ok(path.trim_end_matches('/').to_owned())
        })
        .collect()
}

impl Paths {
    pub fn parse(args: &Value, seed: &Url) -> Result<Self, Value> {
        let paths = Self {
            include: prefixes(args, "include_paths", seed)?,
            exclude: prefixes(args, "exclude_paths", seed)?,
        };
        if paths.excluded(seed) {
            return Err(error("Seed matches exclude_paths"));
        }
        Ok(paths)
    }

    fn matches(url: &Url, paths: &[String]) -> bool {
        paths.iter().any(|p| {
            url.path()
                .strip_prefix(p.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    pub fn excluded(&self, url: &Url) -> bool {
        Self::matches(url, &self.exclude)
    }

    pub fn allows(&self, url: &Url) -> bool {
        !self.excluded(url) && (self.include.is_empty() || Self::matches(url, &self.include))
    }
}
