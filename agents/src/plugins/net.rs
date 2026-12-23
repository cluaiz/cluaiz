//! The one door a WebAssembly plugin has to the network: `cluaiz.http_fetch`.
//!
//! A plugin gets it by declaring the `network` permission in its `package.json`: `full` access
//! reaches any public host, `strict` only its `hosts`. Only public addresses over https are
//! reachable, and every redirect is checked again. The plugin never sees the user's keys: it writes
//! `{{secret:NAME}}` in a header and the Engine fills it in, for a name in the manifest's `env`.
//! `{{url:NAME}}` at the start of a URL means an address the user chose in such a setting, such as
//! their own SearXNG, which alone may be local.
//!
//! Saved values are per tool, in `config/tool_settings.json`: `{ "<tool id>": { "NAME": "value" } }`.
//! A value in the system environment comes first (see `crate::tool_env`).

use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, LOCATION};
use reqwest::{redirect::Policy, Method, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use super::http::connection::query_key;
use std::collections::HashMap;
use std::io::Read;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::Path;
use std::time::{Duration, Instant};


const MAX_BODY_BYTES: u64 = 5 * 1024 * 1024;
pub(crate) const MAX_REQUESTS: u32 = 16;
const MAX_REDIRECTS: u32 = 5;
const CALL_DEADLINE: Duration = Duration::from_secs(60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a request did not happen. `code` is for the plugin to act on
struct Refused {
    code: &'static str,
    message: String,
}

fn refuse<T>(code: &'static str, message: impl Into<String>) -> Result<T, Refused> {
    Err(Refused { code, message: message.into() })
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    method: Option<String>,
    url: String,
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(skip)]
    private_query: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(skip)]
    upload: Option<Vec<u8>>,
    #[serde(default)]
    max_bytes: Option<u64>,
    timeout_ms: Option<u64>,
}

/// What one plugin call may reach, and how much of it it has used
pub struct NetAccess {
    allowed: bool,
    /// Set when the plugin declares the network but the user refused it
    off: Option<String>,
    /// When set, the only hosts reachable (`api.example.com`, `*.example.com`)
    hosts: Option<Vec<String>>,
    /// The names in the manifest's `env`: the only ones `{{secret:NAME}}` and `{{url:NAME}}` may use
    names: Vec<String>,
    /// Their values: the system environment first, then the user's saved values
    settings: HashMap<String, String>,
    api_only: bool,
    /// The Engine's own page reader (`crate::web`): single reads, told where a redirect leads
    reader: bool,
    approved_only: bool,
    approved: Option<Request>,
    private_values: Vec<String>,
    /// Bytes of an answer to a call with a key that are given on, after the key was looked for in all of it
    shown: Option<usize>,
    requests: u32,
    started: Instant,
}

impl NetAccess {
    pub fn none() -> Self {
        Self::new(Vec::new(), HashMap::new())
    }

    /// `plugin_id` is the installed folder's name, so a plugin reads only its own settings.
    /// `manifest` is the plugin's `package.json`; the user's permission choices apply to it.
    pub fn for_plugin(plugin_id: &str, manifest: &Value, config_dir: &Path) -> Self {
        use crate::permissions as perm;
        let declared = perm::effective(config_dir, "plugin", plugin_id, manifest);
        let network = declared.iter().find(|p| p.kind == "network");
        let allowed = network.is_some_and(|p| p.on);
        let names = crate::tool_env::declared(manifest).into_iter().map(|setting| setting.name).collect();
        let settings = if allowed { crate::tool_env::values(plugin_id, manifest, config_dir) } else { HashMap::new() };
        let mut access = Self::new(names, settings);
        access.api_only = plugin_id == "http-request";
        access.allowed = allowed;
        access.off = network.filter(|p| !p.on).map(|_| perm::off_message("plugin", plugin_id, "network"));
        access.hosts = network.and_then(|p| p.strict_hosts());
        access
    }

    /// For an automation's `code` step: only these hosts (`permissions.network`), no secrets or settings
    pub fn for_hosts(hosts: Vec<String>) -> Self {
        let mut access = Self::none();
        // Every request is checked against `hosts`; an empty list reaches nothing
        access.allowed = true;
        access.hosts = Some(hosts);
        access
    }

    /// For the Engine's own page reader: any public host, reads only, no secrets or settings. It
    /// learns where a redirect leads instead of being taken there, so it can ask that website's
    /// robots.txt first; the next request is checked like any other.
    pub(crate) fn for_reader() -> Self {
        let mut access = Self::none();
        access.allowed = true;
        access.reader = true;
        access
    }

    /// For an API call the Engine makes itself: any public host, single reads, and one write or call
    /// with a key only when [`Self::authorize`] was given exactly that request
    pub(super) fn for_api() -> Self {
        let mut access = Self::none();
        access.allowed = true;
        access.api_only = true;
        access
    }

    fn host_allowed(&self, url: &Url) -> bool {
        let Some(hosts) = &self.hosts else { return true };
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        hosts.iter().any(|pattern| {
            let pattern = pattern.to_ascii_lowercase();
            match pattern.strip_prefix("*.") {
                Some(domain) => host.ends_with(&format!(".{domain}")),
                None => host == pattern,
            }
        })
    }

    fn new(names: Vec<String>, settings: HashMap<String, String>) -> Self {
        Self {
            allowed: false,
            off: None,
            hosts: None,
            names,
            settings,
            api_only: false,
            reader: false,
            approved_only: false,
            approved: None,
            private_values: Vec::new(),
            shown: None,
            requests: 0,
            started: Instant::now(),
        }
    }

    pub(super) fn authorize(&mut self, request: super::http::Approved) {
        self.approved_only = true;
        self.private_values = super::http::connection::private_values(&request.headers);
        self.private_values.extend(query_key::values(request.url.as_str(),request.private_query.as_deref()));
        self.approved = Some(Request { url: request.url.to_string(), method: Some(request.method),
            headers: request.headers, private_query: request.private_query, body: request.body, upload: request.upload, max_bytes: Some(request.max_bytes),
            timeout_ms: Some(request.timeout_ms) });
    }

    /// Always answers with JSON: `{status, final_url, content_type, body, truncated}` or `{code, error}`
    pub fn fetch(&mut self, raw: &[u8]) -> Value {
        let reply = self.try_fetch(raw).unwrap_or_else(|refused| json!({ "code": refused.code, "error": refused.message }));
        let mut reply = self.private_values.iter().fold(reply, |v,s| super::http::connection::filter(v,Some(s)));
        // The whole answer was searched for the key; only now is it cut to what was asked for
        if let (Some(limit), Some(body)) = (self.shown, reply["body"].as_str().map(str::to_owned)) {
            if body.len() > limit {
                reply["body"] = json!(&body[..body.floor_char_boundary(limit)]);
                reply["truncated"] = json!(true);
            }
        }
        reply
    }

    fn try_fetch(&mut self, raw: &[u8]) -> Result<Value, Refused> {
        if let Some(message) = &self.off {
            return refuse("permission_off", message.clone());
        }
        if !self.allowed {
            return refuse("no_permission", "This plugin does not have network access in its package.json");
        }
        let mut request: Request = serde_json::from_slice(raw)
            .or_else(|e| refuse("bad_request", format!("The request is not valid: {e}")))?;
        let approved = request.method.as_deref() == Some("APPROVED_HTTP");
        if !approved && (self.approved_only || (self.api_only &&
            !matches!(request.method.as_deref(), Some("GET_NO_REDIRECT" | "HEAD" | "OPTIONS")))) {
            return refuse("approval_required","HTTP operation needs an exact approval");
        }
        if self.reader && request.method.as_deref() != Some("GET_NO_REDIRECT") {
            return refuse("bad_request", "The page reader only reads");
        }
        if approved {
            let Some(grant) = self.approved.take() else { return refuse("approval_required","No matching HTTP approval"); };
            request = grant;
        }
        if self.requests >= MAX_REQUESTS {
            return refuse("limit", format!("A plugin call may make {MAX_REQUESTS} requests at most"));
        }
        let remaining = CALL_DEADLINE.saturating_sub(self.started.elapsed());
        if remaining.is_zero() {
            return refuse("limit", "This plugin call ran out of time");
        }
        self.requests += 1;

        let (mut url, trusted) = self.resolve_url(&request.url)?;
        let mut headers = self.resolve_headers(&request.headers, &url)?;
        // A distinct verb makes older hosts fail closed instead of ignoring a new flag.
        let single_hop = approved || matches!(request.method.as_deref(), Some("GET_NO_REDIRECT" | "HEAD" | "OPTIONS"));
        if single_hop && !approved && request.body.is_some() {
            return refuse("bad_request", "Single-hop reads do not accept a request body");
        }
        let mut method = match request.method.as_deref().unwrap_or("GET") {
            "GET" | "GET_NO_REDIRECT" => Method::GET,
            "HEAD" => Method::HEAD,
            "OPTIONS" => Method::OPTIONS,
            "POST" => Method::POST,
            "PUT" if approved => Method::PUT,
            "PATCH" if approved => Method::PATCH,
            "DELETE" if approved => Method::DELETE,
            other => return refuse("bad_request", format!("Method {other} is not supported")),
        };
        let mut body = request.upload.or_else(|| request.body.map(String::into_bytes));
        let mut limit = request.max_bytes.unwrap_or(MAX_BODY_BYTES).min(MAX_BODY_BYTES);
        if approved && !self.private_values.is_empty() {
            self.shown = Some(limit as usize);
            limit = MAX_BODY_BYTES;
        }
        let timeout = match request.timeout_ms {
            Some(0) => return refuse("bad_request", "timeout_ms must be positive"),
            Some(ms) => REQUEST_TIMEOUT.min(Duration::from_millis(ms)),
            None => REQUEST_TIMEOUT,
        }.min(remaining);
        let started = Instant::now();

        for _ in 0..=MAX_REDIRECTS {
            if !self.host_allowed(&url) {
                return refuse("no_permission", format!("{} is not in the automation's permissions.network", url.host_str().unwrap_or_default()));
            }
            let addresses = check_target(&url, trusted.as_ref())?;
            let left = timeout.saturating_sub(started.elapsed());
            if left.is_zero() { return refuse("network", "Request timed out"); }
            let _slot = super::net_slots::acquire(&url.origin().ascii_serialization(), left)
                .map_err(|message| Refused { code: "limit", message: message.into() })?;
            let left = timeout.saturating_sub(started.elapsed());
            if left.is_zero() { return refuse("network", "Request timed out waiting for origin capacity"); }
            let client = client(&url, &addresses, left)?;
            let mut outgoing = client.request(method.clone(), url.clone()).headers(headers.clone());
            if let Some(text) = &body {
                outgoing = outgoing.body(text.clone());
            }
            let response = outgoing.send().or_else(|e| refuse("network", e.without_url().to_string()))?;

            let status = response.status();
            let location = response.headers().get(LOCATION).and_then(|v| v.to_str().ok()).map(str::to_owned);
            if let (true, Some(location)) = (matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308), location) {
                if self.reader {
                    let next = url.join(&location).or_else(|e| refuse("network", format!("Bad redirect: {e}")))?;
                    return Ok(json!({ "status": status.as_u16(), "final_url": url.as_str(), "location": next.as_str() }));
                }
                if single_hop {
                    return refuse("redirect_blocked", "Redirect refused for a single-hop request");
                }
                let next = url.join(&location).or_else(|e| refuse("network", format!("Bad redirect: {e}")))?;
                if status.as_u16() == 303 || (matches!(status.as_u16(), 301 | 302) && method == Method::POST) {
                    method = Method::GET;
                    body = None;
                    for key in ["content-length", "content-type", "content-encoding", "transfer-encoding", "expect"] {
                        headers.remove(key);
                    }
                }
                if next.origin() != url.origin() {
                    if body.is_some() || method != Method::GET {
                        return refuse("redirect_blocked", "Cannot replay a write across origins");
                    }
                    headers.clear();
                }
                url = next;
                continue;
            }

            let content_type = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned();
            // Return only bounded cache and backoff metadata, never the whole header map.
            let metadata = |name: &str| {
                let mut values = response.headers().get_all(name).iter();
                let value = values.next()?.to_str().ok()?;
                (single_hop && values.next().is_none() && !value.is_empty() && value.len() <= 512
                    && !value.contains("{{")).then(|| value.to_owned())
            };
            let etag = metadata("etag");
            let modified = metadata("last-modified");
            let retry = metadata("retry-after");
            let allow = metadata("allow");
            let mut bytes = Vec::new();
            response
                .take(limit + 1)
                .read_to_end(&mut bytes)
                .or_else(|e| refuse("network", if request.private_query.is_some() {
                    "Could not read the credential-bearing response".to_owned()
                } else { e.to_string() }))?;
            let truncated = bytes.len() as u64 > limit;
            bytes.truncate(limit as usize);
            if single_hop && !truncated && std::str::from_utf8(&bytes).is_err() {
                return refuse("invalid_encoding", "Expected UTF-8 response");
            }
            let public_url = query_key::public_url(url,request.private_query.as_deref());
            let mut result = json!({
                "status": status.as_u16(),
                "final_url": public_url.as_str(),
                "content_type": content_type,
                "body": String::from_utf8_lossy(&bytes),
                "truncated": truncated,
            });
            if single_hop {
                if let Some(methods) = allow { result["allow"] = json!(methods); }
                if let Some(tag) = etag { result["etag"] = json!(tag); }
                if let Some(date) = modified { result["last_modified"] = json!(date); }
                if let Some(delay) = retry { result["retry_after"] = json!(delay); }
            }
            return Ok(result);
        }
        refuse("network", format!("More than {MAX_REDIRECTS} redirects"))
    }

    /// The URL to call, and the host and port the user chose, when `{{url:NAME}}` was used
    fn resolve_url(&self, raw: &str) -> Result<(Url, Option<(String, u16)>), Refused> {
        let Some(rest) = raw.strip_prefix("{{url:") else {
            let url = Url::parse(raw).or_else(|e| refuse("bad_request", format!("Bad URL: {e}")))?;
            return Ok((url, None));
        };
        let Some((name, path)) = rest.split_once("}}") else {
            return refuse("bad_request", "An unfinished {{url:NAME}}");
        };
        if !self.names.iter().any(|allowed| allowed == name) {
            return refuse("no_permission", format!("{name} is not in the plugin's env"));
        }
        let Some(base) = self.settings.get(name).filter(|value| !value.trim().is_empty()) else {
            return refuse("missing_setting", format!("{name} is not set"));
        };
        let url = Url::parse(&format!("{}{path}", base.trim().trim_end_matches('/')))
            .or_else(|e| refuse("bad_request", format!("{name} is not a valid URL: {e}")))?;
        let trusted = match (url.host_str(), url.port_or_known_default()) {
            (Some(host), Some(port)) => (host.to_owned(), port),
            _ => return refuse("bad_request", format!("{name} has no host")),
        };
        Ok((url, Some(trusted)))
    }

    fn resolve_headers(&self, wanted: &HashMap<String, String>, url: &Url) -> Result<HeaderMap, Refused> {
        let mut headers = HeaderMap::new();
        for (name, value) in wanted {
            // The Engine says who is calling, and a plugin does not choose where it connects
            if name.eq_ignore_ascii_case("user-agent") || name.eq_ignore_ascii_case("host") {
                continue;
            }
            let filled = self.fill_secrets(value, url)?;
            let name = HeaderName::from_bytes(name.as_bytes())
                .or_else(|_| refuse("bad_request", format!("Bad header name: {name}")))?;
            let mut value = HeaderValue::from_str(&filled)
                .or_else(|_| refuse("bad_request", format!("Bad value for header {name}")))?;
            value.set_sensitive(true);
            headers.insert(name, value);
        }
        Ok(headers)
    }

    /// A key goes to the request's host only if that host may be reached: any public host with
    /// `full` access, a listed one with `strict`. A redirect to another host drops the headers.
    fn fill_secrets(&self, text: &str, url: &Url) -> Result<String, Refused> {
        let mut filled = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("{{secret:") {
            filled.push_str(&rest[..start]);
            let after = &rest[start + "{{secret:".len()..];
            let Some((name, tail)) = after.split_once("}}") else {
                return refuse("bad_request", "An unfinished {{secret:NAME}}");
            };
            if !self.names.iter().any(|allowed| allowed == name) {
                return refuse("no_permission", format!("{name} is not in the plugin's env"));
            }
            if !self.host_allowed(url) {
                return refuse("no_permission", format!("{name} may not be sent to {}", url.host_str().unwrap_or_default()));
            }
            let Some(value) = self.settings.get(name).filter(|value| !value.trim().is_empty()) else {
                return refuse("missing_setting", format!("{name} is not set"));
            };
            filled.push_str(value.trim());
            rest = tail;
        }
        filled.push_str(rest);
        Ok(filled)
    }
}

/// Sets one of a plugin's values, or removes it when `value` is empty. Only the user's own command
/// calls this: a plugin has no way to write here.
pub fn save_setting(plugin_id: &str, name: &str, value: &str, config_dir: &Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write};
    std::fs::create_dir_all(config_dir)?;
    let path = config_dir.join("tool_settings.json");
    // Held from the read to the write, also against another process such as the command line
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(config_dir.join("tool_settings.lock"))?;
    lock.lock()?;
    let damaged = || Error::new(ErrorKind::InvalidData, format!("{} is damaged, so nothing was saved. Repair the file, or move it away to start a new one", path.display()));
    let mut all: serde_json::Map<String, Value> = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| damaged())?,
        Err(error) if error.kind() == ErrorKind::NotFound => Default::default(),
        Err(error) if error.kind() == ErrorKind::InvalidData => return Err(damaged()),
        Err(error) => return Err(error),
    };
    let section = all.entry(plugin_id).or_insert_with(|| json!({})).as_object_mut().ok_or_else(damaged)?;
    if value.is_empty() {
        section.remove(name);
    } else {
        section.insert(name.to_owned(), json!(value));
    }
    // A stop in the middle leaves the old file whole
    let new = config_dir.join("tool_settings.json.new");
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&new)?;
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    file.write_all(&serde_json::to_vec_pretty(&all)?)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&new, &path)
}

/// A value a tool asks the user for, named in its manifest's `env`. The value itself is never part
/// of it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct UserSetting {
    pub name: String,
    /// One sentence from the package: what the value is
    pub info: String,
    /// The tool cannot work without it
    pub required: bool,
    /// Typed hidden and never shown. Every value is treated as a key
    pub secret: bool,
    /// The user has saved it, or the system environment has it
    pub set: bool,
    /// The system environment has it, which comes before a saved value
    pub in_system: bool,
}

/// The values the tool in `dir` asks the user for, sorted by name: the names in its `env`. The
/// same rule holds for every tool type.
pub fn user_settings(_kind: &str, dir: &Path, config_dir: &Path) -> Vec<UserSetting> {
    let manifest = crate::tool_env::manifest_in(dir);
    let id = dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let saved = settings_set(&id, config_dir);
    crate::tool_env::declared(&manifest)
        .into_iter()
        .map(|setting| {
            let in_system = crate::tool_env::in_system(&setting.name);
            UserSetting {
                set: in_system || saved.contains(&setting.name),
                in_system,
                secret: true,
                required: setting.required,
                info: setting.info,
                name: setting.name,
            }
        })
        .collect()
}

/// Saves one value the tool in `dir` asks for (empty removes it). Err names the values it asks
/// for when `name` is not one of them.
pub fn save_user_setting(kind: &str, dir: &Path, name: &str, value: &str, config_dir: &Path) -> Result<(), String> {
    let declared = user_settings(kind, dir, config_dir);
    if !declared.iter().any(|setting| setting.name == name) {
        let names: Vec<&str> = declared.iter().map(|setting| setting.name.as_str()).collect();
        return Err(if names.is_empty() {
            "this tool asks for no settings".to_string()
        } else {
            format!("'{name}' is not one of this tool's settings: {}", names.join(", "))
        });
    }
    let id = dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    save_setting(&id, name, value.trim(), config_dir).map_err(|error| error.to_string())
}

/// The names of a plugin's values that are set. The values stay out of it
pub fn settings_set(plugin_id: &str, config_dir: &Path) -> Vec<String> {
    read_settings(plugin_id, config_dir).into_keys().collect()
}

pub(crate) fn read_settings(plugin_id: &str, config_dir: &Path) -> HashMap<String, String> {
    crate::tool_env::saved(plugin_id, config_dir)
}

/// The addresses to connect to, already checked. Connecting to these, not to a second lookup,
/// means a name cannot answer with a public address here and a local one afterwards.
fn check_target(url: &Url, trusted: Option<&(String, u16)>) -> Result<Vec<SocketAddr>, Refused> {
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        return refuse("blocked", "The URL has no host");
    };
    if !url.username().is_empty() || url.password().is_some() {
        return refuse("blocked", "A URL with a user name or password is not allowed");
    }
    let is_trusted = trusted.is_some_and(|(trusted_host, trusted_port)| trusted_host == host && *trusted_port == port);
    match url.scheme() {
        "https" => {}
        "http" if is_trusted => {}
        scheme => return refuse("blocked", format!("Only https is allowed, not {scheme}")),
    }
    let bare_host = host.trim_start_matches('[').trim_end_matches(']');
    let addresses: Vec<SocketAddr> = (bare_host, port)
        .to_socket_addrs()
        .or_else(|e| refuse("network", format!("Could not find {host}: {e}")))?
        .collect();
    if addresses.is_empty() {
        return refuse("network", format!("Could not find {host}"));
    }
    if !is_trusted && addresses.iter().any(|address| !is_public(address.ip())) {
        return refuse("blocked", format!("{host} is a local or private address"));
    }
    Ok(addresses)
}

fn client(url: &Url, addresses: &[SocketAddr], timeout: Duration) -> Result<Client, Refused> {
    let host = url.host_str().unwrap_or_default();
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .user_agent(format!("Cluaiz/{} (+https://cluaiz.com)", cluaiz_core::VERSION))
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(timeout)
        .resolve_to_addrs(host, addresses)
        .build()
        .or_else(|e| refuse("network", e.to_string()))
}

/// Is this an address on the public internet, not this machine, a private network or a reserved range?
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..32).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 192 && b == 0 && c == 2)
                || (a == 192 && b == 168)
                || (a == 198 && (b == 18 || b == 19))
                || (a == 198 && b == 51 && c == 100)
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let segments = v6.segments();
            let first = segments[0];
            // NAT64: many mobile networks answer every name this way, with the IPv4 address inside
            if first == 0x0064 && segments[1] == 0xff9b && segments[2..6] == [0, 0, 0, 0] {
                let [.., a, b, c, d] = v6.octets();
                return is_public(IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d)));
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80
                || first & 0xffc0 == 0xfec0
                // An IPv4 address in the old "compatible" form
                || segments[..6] == [0; 6]
                || first & 0xff00 == 0xff00
                || first == 0x0064
                || first == 0x2002
                || (first == 0x2001 && v6.segments()[1] == 0x0db8))
        }
    }
}

#[cfg(test)]
#[path = "test_net.rs"]
mod tests;
