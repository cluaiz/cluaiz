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
fn text_that_looks_like_markdown_or_html_stays_text() {
    let shown = [
        ("![a](https://t.test/1.png)", r"!\[a\](https://t.test/1.png)"),
        ("[x](javascript:alert(1))", r"\[x\](javascript:alert(1))"),
        ("[x]: https://t.test", r"\[x\]: https://t.test"),
        ("&lt;img src=x onerror=y&gt; &lt;https://t.test&gt;", r"\<img src=x onerror=y> \<https://t.test>"),
        (r"a \[b](c) `d` **e** _f_", r"a \\\[b\](c) \`d\` \*\*e\*\* \_f\_"),
        ("# Not a heading", r"\# Not a heading"),
        ("- no list", r"\- no list"),
        ("---", r"\---"),
        ("&gt; no quote", r"\> no quote"),
        ("~~~", r"\~~~"),
        ("12. December", r"12\. December"),
        // Ordinary text is left as it is
        ("max_tokens is -5 #1, 3.5 (new)", "max_tokens is -5 #1, 3.5 (new)"),
    ];
    for (html, expected) in shown {
        assert_eq!(markdown(&format!("<p>{html}</p>")), expected);
        assert_eq!(markdown(&format!("<ul><li>{html}</li></ul>")), format!("- {expected}"));
    }
    assert_eq!(markdown(r"<table><tr><td>[a](b) \| c</td></tr></table>"), "| \\[a\\](b) \\\\\\| c |\n| --- |");
    // Code and plain text have no marks to protect
    assert_eq!(markdown("<pre>a[0] * _b_</pre>"), "```\na[0] * _b_\n```");
    assert_eq!(text(&parse("<p>[x](y) *z*</p>").unwrap(), false), "[x](y) *z*");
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
