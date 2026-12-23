//! What a web page says: its title, its text without the site's menus, header and footer, and two
//! signals of the page itself (`noindex`, `sign_in`). Only the structure of the HTML decides.
use super::error;
use html5ever::tendril::TendrilSink;
use scraper::{node::Element, Html, HtmlTreeSink, Selector};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Deepest nesting read. The HTML parser takes time by the square of it
const MAX_DEPTH: usize = 5_000;

pub fn is_html(answer: &Value) -> bool {
    let kind = answer["content_type"].as_str().unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(kind.as_str(), "text/html" | "application/xhtml+xml")
        || (kind.is_empty() && answer["body"].as_str().unwrap_or("").trim_start().starts_with('<'))
}

/// Most nodes read: a page can make the parser open the same elements again in every paragraph
const MAX_NODES: usize = 500_000;
/// Most work: for each tag the parser goes through the elements still open. A page at `MAX_DEPTH` whose
/// every element is opened and closed once needs a quarter of it
const MAX_WORK: usize = 100_000_000;
/// Longest time one page may take, for what the limits above do not see. Far more than a page within
/// them needs, so that a busy computer does not refuse it
const MAX_TIME: Duration = Duration::from_secs(10);
/// Bytes given to the parser between two looks at the limits
const PIECE: usize = 256;

/// The page, unless building its tree goes over a limit. The tree itself is measured: what its tags
/// look like in the text says little, since end tags that fit nothing are ignored. Takes up to
/// `MAX_TIME`, so it belongs on a blocking thread
pub fn parse(html: &str) -> Result<Html, Value> {
    let started = Instant::now();
    let mut parser = html5ever::parse_document(HtmlTreeSink::new(Html::new_document()), Default::default());
    let (mut rest, mut work) = (html, 0usize);
    while !rest.is_empty() {
        let end = (PIECE.min(rest.len())..).find(|at| rest.is_char_boundary(*at)).unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        parser.process(piece.into());
        rest = after;
        let page = parser.tokenizer.sink.sink.0.borrow();
        let mut nodes = page.tree.nodes();
        let many = nodes.len() > MAX_NODES;
        // The newest node is where the page goes on, so it is as deep as the elements still open
        let depth = nodes.next_back().map_or(0, |node| node.ancestors().take(MAX_DEPTH + 1).count());
        work += depth * piece.matches('<').count();
        if many || depth > MAX_DEPTH || work > MAX_WORK {
            return Err(error("The page is nested too deeply to read"));
        }
        if started.elapsed() > MAX_TIME {
            return Err(error("The page takes too long to read"));
        }
    }
    Ok(parser.finish())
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
