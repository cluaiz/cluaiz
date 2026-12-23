//! What a web page says: its title, its text without the site's menus, header and footer, and two
//! signals of the page itself (`noindex`, `sign_in`). Only the structure of the HTML decides.
use super::error;
use scraper::{node::Element, Html, Selector};
use serde_json::Value;

/// Deepest nesting read. The HTML parser takes time by the square of it
const MAX_DEPTH: usize = 5_000;

pub fn is_html(answer: &Value) -> bool {
    let kind = answer["content_type"].as_str().unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(kind.as_str(), "text/html" | "application/xhtml+xml")
        || (kind.is_empty() && answer["body"].as_str().unwrap_or("").trim_start().starts_with('<'))
}

/// The page, unless its elements are nested so deep that parsing it would hold the Engine up
pub fn parse(html: &str) -> Result<Html, Value> {
    let mut depth = 0usize;
    for (at, _) in html.match_indices('<') {
        match html.as_bytes().get(at + 1) {
            Some(b'/') => depth = depth.saturating_sub(1),
            Some(c) if c.is_ascii_alphabetic() && !never_closed(&html[at + 1..]) => depth += 1,
            _ => {}
        }
        if depth > MAX_DEPTH {
            return Err(error("The page is nested too deeply to read"));
        }
    }
    Ok(Html::parse_document(html))
}

/// A tag that is often or always left open without nesting anything
fn never_closed(tag: &str) -> bool {
    let name: String = tag.chars().take_while(char::is_ascii_alphanumeric).take(8).collect::<String>().to_ascii_lowercase();
    matches!(name.as_str(), "area" | "base" | "br" | "circle" | "col" | "dd" | "dt" | "embed" | "hr" | "img" | "input" | "li" | "line" | "link" | "meta" | "option" | "p" | "path" | "polygon" | "rect" | "source" | "td" | "th" | "tr" | "track" | "use" | "wbr")
}

pub struct Details {
    pub title: String,
    pub description: String,
    /// The page asks search engines to leave it out
    pub noindex: bool,
    /// The page has a password field
    pub sign_in: bool,
}

pub fn details(doc: &Html) -> Details {
    let all = |css: &str| Selector::parse(css).map(|css| doc.select(&css).collect::<Vec<_>>()).unwrap_or_default();
    let line = |text: String| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let meta = |css: &str| all(css).first().and_then(|e| e.attr("content")).map(|text| line(text.into())).unwrap_or_default();
    let or = |text: String, other: &str| if text.is_empty() { meta(other) } else { text };
    // The first <title> of the page is its own; one inside a drawing comes later
    let title = all("title").first().map(|e| line(e.text().collect())).unwrap_or_default();
    let robots = all("meta[name][content]").into_iter().filter(|e| e.attr("name").is_some_and(|name| name.eq_ignore_ascii_case("robots")));
    let noindex = robots.filter_map(|e| e.attr("content")).flat_map(|rules| rules.split(',')).any(|rule| matches!(rule.trim().to_ascii_lowercase().as_str(), "noindex" | "none"));
    Details {
        title: or(title, "meta[property='og:title']"),
        description: or(meta("meta[name='description']"), "meta[property='og:description']"),
        noindex,
        sign_in: !all("input[type='password' i]").is_empty(),
    }
}

/// Not the page's own text: code, drawings and menus, and the header and footer of the site. Inside
/// an article or section they belong to it, as the HTML standard says
pub fn left_out(element: &Element, in_section: bool) -> bool {
    matches!(element.name(), "script" | "style" | "noscript" | "svg" | "nav" | "iframe" | "template" | "head")
        || matches!(element.attr("role"), Some("navigation" | "banner" | "contentinfo"))
        || (!in_section && matches!(element.name(), "header" | "footer"))
}
