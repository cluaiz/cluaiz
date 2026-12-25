//! How well a declared language tag fits a requested one. The parts of both tags are compared as they
//! are written: a script a tag does not name stays unknown, because the parser holds no table of
//! usual scripts, and a list kept here would be right for some languages only.
use crate::handlers::audio::language::{identifier, Identifier};
/// In the order of preference
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Coverage {
    /// The same language, script, region and variants
    Exact,
    /// The declared tag is more general: `en` for `en-US`
    PrimaryOnly,
    /// The declared tag names a region or variant the request leaves open: `en-US` for `en`
    Narrower,
    /// Another region or variant of the language: `en-GB` for `en-AU`
    OtherVariety,
    /// Nothing is declared, or only the declared tag names a script: `zh-Hans` for `zh`
    Unknown,
    Unsupported,
}
/// The declared tag that is used for a request, in its own spelling. `None` when nothing fits, or
/// when tags of several scripts fit equally.
pub struct Found<'a> {
    pub coverage: Coverage,
    pub tag: Option<&'a str>,
}
/// A declared tag that is no language tag is passed over. `None` when all of them are, or the requested
/// one is.
pub fn best<'a>(requested: &str, declared: &[&'a str]) -> Option<Found<'a>> {
    let wanted = identifier(requested)?;
    let mut fits = Vec::new();
    let mut read = 0;
    for tag in declared {
        let Some(has) = identifier(tag) else { continue };
        read += 1;
        // Of tags that fit equally well, one that names the requested script or region is closer
        let missing = (has.id.script != wanted.id.script, has.id.region != wanted.id.region);
        let fit = compare(&wanted, &has);
        fits.extend(fit.map(|coverage| ((coverage, missing), *tag, has.id.script)));
    }
    if read == 0 && !declared.is_empty() {
        return None;
    }
    let Some(&((coverage, _), tag, script)) = fits.iter().min_by_key(|(rank, ..)| *rank) else {
        let none = if declared.is_empty() { Coverage::Unknown } else { Coverage::Unsupported };
        return Some(Found { coverage: none, tag: None });
    };
    let one_script = fits.iter().all(|(.., other)| *other == script);
    let tag = (coverage != Coverage::Unknown || one_script).then_some(tag);
    Some(Found { coverage, tag })
}
fn compare(wanted: &Identifier, has: &Identifier) -> Option<Coverage> {
    let (a, b) = (&wanted.id, &has.id);
    let same = a.language == b.language;
    if !same && wanted.within != Some(b.language) {
        return None;
    }
    if a.script.is_some() && b.script.is_some() && a.script != b.script {
        return None;
    }
    if a.script.is_none() && b.script.is_some() {
        return Some(Coverage::Unknown);
    }
    let region = part(a.region.is_some(), b.region.is_some(), a.region == b.region);
    let variants = part(!a.variants.is_empty(), !b.variants.is_empty(), a.variants == b.variants);
    let general = !same || a.script != b.script;
    let whole = if general { Coverage::PrimaryOnly } else { Coverage::Exact };
    Some(whole.max(region).max(variants))
}
fn part(wanted: bool, has: bool, equal: bool) -> Coverage {
    match (wanted, has) {
        _ if equal => Coverage::Exact,
        (true, false) => Coverage::PrimaryOnly,
        (false, _) => Coverage::Narrower,
        (true, true) => Coverage::OtherVariety,
    }
}
