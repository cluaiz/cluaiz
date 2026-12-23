use super::page::{details, parse};
use super::text::of as text;

fn markdown(html: &str) -> String {
    text(&parse(html).unwrap(), true)
}

#[test]
fn menus_headers_and_footers_of_the_site_are_left_out_and_those_of_an_article_kept() {
    let page = "<html><head><title>T</title></head><body><header><a href=/>Logo</a></header>\
        <nav><ul><li>Home</li></ul></nav><div role=navigation>Crumbs</div><script>var a;</script>\
        <main><article><header><h1>Refunds</h1></header><p>First <b>bold</b>, then\n more.</p><footer>Checked in May</footer></article></main>\
        <footer><div>Legal</div></footer></body></html>";
    assert_eq!(markdown(page), "# Refunds\n\nFirst bold, then more.\n\nChecked in May");
    assert_eq!(text(&parse(page).unwrap(), false), "Refunds\nFirst bold, then more.\nChecked in May");
}

#[test]
fn text_outside_paragraphs_lists_code_and_tables_are_kept() {
    let page = "<div>Loose text<div>in boxes</div></div><ol><li>One<ul><li><p>Inner</p><p>more</p></li></ul></li><li>Two</li></ol>\
        <pre><code>let a = 1;<br>  let b;\n</code></pre>\
        <table><thead><tr><th>Plan</th><th>Price</th></tr></thead><tr><td><p>Pro</p> a|b</td><td>9</td></tr></table>\
        <table><tr><td><h2>Laid out</h2><p>by a table</p></td></tr></table>";
    let expected = "Loose text\n\nin boxes\n\n1. One\n  - Inner\n    more\n2. Two\n\n```\nlet a = 1;\n  let b;\n```\n\n\
        | Plan | Price |\n| --- | --- |\n| Pro a\\|b | 9 |\n\n## Laid out\n\nby a table";
    assert_eq!(markdown(page), expected);
}

#[test]
fn a_page_says_itself_that_it_is_not_to_be_listed_or_asks_to_sign_in() {
    let seen = |html: &str| { let about = details(&parse(html).unwrap()); (about.noindex, about.sign_in) };
    assert_eq!(seen("<meta name=Robots content='nofollow, NoIndex'><form><input type=PASSWORD></form>"), (true, true));
    assert_eq!(seen("<meta name=robots content=none>"), (true, false));
    // The words alone, in a text or another field, mean nothing
    assert_eq!(seen("<meta name=description content='noindex'><p>noindex, sign in, password</p><input type=text name=password>"), (false, false));
}

#[test]
fn a_page_nested_without_end_is_refused_and_a_deep_one_does_not_overflow() {
    assert!(parse(&"<div>".repeat(400_000)).is_err());
    let deep = format!("{}deep{}", "<div>".repeat(4_900), "</div>".repeat(4_900));
    assert_eq!(markdown(&deep), "deep");
    let long = "<ul><li>a<li>b<br><img src=x></ul><p>c".repeat(20_000);
    assert_eq!(text(&parse(&long).unwrap(), false).lines().count(), 60_000);
}
