//! The text of a page, block by block, as Markdown or as plain lines.
use super::{page::left_out, writer::Writer};
use scraper::Html;

/// A table nested deeper than this is read as plain blocks
const MAX_NESTED_TABLES: usize = 8;

fn is_section(name: &str) -> bool {
    matches!(name, "article" | "aside" | "main" | "section")
}

/// The page's own text: Markdown with `marks`, else one block per line
pub fn of(doc: &Html, marks: bool) -> String {
    let mut writer = Writer::new(marks);
    let root = doc.tree.root();
    let (mut node, mut sections, mut tables) = (root, 0usize, Vec::<bool>::new());
    // A loop, not a recursive function: a page may be nested deeper than a thread's stack
    loop {
        let mut inside = true;
        if let Some(text) = node.value().as_text() {
            writer.line.push_str(text);
        } else if let Some(element) = node.value().as_element() {
            let name = element.name();
            if left_out(element, sections > 0) {
                inside = false;
            } else if name == "pre" {
                inside = false;
                writer.code(&node.descendants().filter_map(|n| match n.value().as_element() {
                    Some(element) => (element.name() == "br").then_some("\n"),
                    None => n.value().as_text().map(|text| &**text),
                }).collect::<String>());
            } else {
                sections += usize::from(is_section(name));
                match name {
                    "table" => {
                        writer.end();
                        // A table with blocks in it lays the page out; only one of plain cells is a table
                        let layout = tables.len() >= MAX_NESTED_TABLES || node.descendants().skip(1).filter_map(|n| n.value().as_element()).any(|e| matches!(e.name(), "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "ul" | "ol" | "form"));
                        tables.push(!layout);
                        writer.rows = 0;
                    }
                    "tr" if tables.last() == Some(&true) => { writer.end(); writer.row = Some(Vec::new()); }
                    "td" | "th" if writer.row.is_some() => {}
                    _ => writer.open(name),
                }
            }
        }
        if let Some(child) = node.first_child().filter(|_| inside) {
            node = child;
            continue;
        }
        let mut entered = inside;
        loop {
            if let Some(element) = node.value().as_element().filter(|_| entered) {
                let name = element.name();
                sections -= usize::from(is_section(name));
                match name {
                    "table" => { writer.end(); tables.pop(); }
                    "tr" if writer.row.is_some() => writer.end_row(),
                    "td" | "th" if writer.row.is_some() => writer.cell(),
                    _ => writer.close(name),
                }
            }
            if node == root {
                writer.end();
                return writer.out;
            }
            if let Some(next) = node.next_sibling() {
                node = next;
                break;
            }
            let Some(parent) = node.parent() else { writer.end(); return writer.out };
            node = parent;
            entered = true;
        }
    }
}
