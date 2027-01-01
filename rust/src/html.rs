//! Copied web pages: HTML -> editor blocks. The rules follow `editorHTMLToMarkdown` in the old web page.
use crate::md::{Look, is_web, para, text_node};
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use serde_json::{Value, json};

pub fn to_nodes(html: &str) -> Vec<Value> {
    let dom = parse_document(RcDom::default(), Default::default()).one(html);
    if too_deep(&dom.document) { return vec![] }
    let mut b = Blocks::default();
    b.children(&dom.document, &Style::default());
    b.flush();
    b.out
}

/// This code calls itself for each level, and the stack is small. For a strange page the caller takes the plain text.
fn too_deep(root: &Handle) -> bool {
    let mut todo = vec![(root.clone(), 0)];
    while let Some((n, deep)) = todo.pop() {
        if deep > 150 { return true }
        todo.extend(n.children.borrow().iter().map(|c| (c.clone(), deep + 1)));
    }
    false
}

/// `nest` counts lists and quotes in each other. The editor cannot read back more than about 30.
const NEST: u8 = 12;

#[derive(Clone, Default)]
struct Style { look: Look, strike: bool, nest: u8 }

#[derive(Default)]
struct Blocks { out: Vec<Value>, line: Vec<Value> }

fn attr(n: &Handle, name: &str) -> String {
    let NodeData::Element { attrs, .. } = &n.data else { return String::new() };
    attrs.borrow().iter().find(|a| &*a.name.local == name).map(|a| a.value.to_string()).unwrap_or_default()
}
fn tag(n: &Handle) -> &str {
    match &n.data { NodeData::Element { name, .. } => &name.local, _ => "" }
}
/// The value of one inline CSS property.
fn css(n: &Handle, prop: &str) -> Option<String> {
    let s = attr(n, "style").to_lowercase();
    s.split(';').filter_map(|d| d.split_once(':')).find(|(k, _)| k.trim() == prop).map(|(_, v)| v.trim().to_string())
}
fn css_bold(n: &Handle) -> Option<bool> {
    let v = css(n, "font-weight")?;
    match v.as_str() { "bold" | "bolder" => Some(true), "normal" | "lighter" => Some(false), v => v.parse::<u32>().ok().map(|n| n >= 600) }
}
fn css_italic(n: &Handle) -> Option<bool> { css(n, "font-style").map(|v| v.starts_with("italic") || v.starts_with("oblique")) }

fn raw_text(n: &Handle, out: &mut String) {
    if let NodeData::Text { contents } = &n.data { out.push_str(&contents.borrow()) }
    if tag(n) == "br" { out.push('\n') }
    for c in n.children.borrow().iter() { raw_text(c, out) }
}
fn find<'a>(n: &Handle, names: &[&str], out: &mut Vec<Handle>) {
    for c in n.children.borrow().iter() {
        if names.contains(&tag(c)) { out.push(c.clone()) } else { find(c, names, out) }
    }
}

impl Blocks {
    /// The style of a tag on top of the style around it. An inline CSS value wins over the tag.
    fn style(n: &Handle, s: &Style) -> Style {
        let mut s = s.clone();
        match tag(n) {
            "b" | "strong" => s.look.bold = css_bold(n) != Some(false) || s.look.bold,
            "i" | "em" | "cite" | "dfn" if tag(n) == "i" || tag(n) == "em" => s.look.italic = css_italic(n) != Some(false) || s.look.italic,
            "code" | "kbd" | "samp" if tag(n) == "code" => s.look.code = true,
            "s" | "strike" | "del" => s.strike = true,
            "a" => { let h = attr(n, "href"); if is_web(&h) { s.look.href = Some(h) } }
            _ => {
                if css_bold(n) == Some(true) { s.look.bold = true }
                if css_italic(n) == Some(true) { s.look.italic = true }
            }
        }
        s
    }

    fn text(&mut self, t: &str, s: &Style) {
        let mut out = String::new();
        let mut gap = match self.line.last() { None => true, Some(l) => l["type"] == "hardBreak" || l["text"].as_str().is_some_and(|t| t.ends_with(' ')) };
        for c in t.chars() {
            let blank = matches!(c, ' ' | '\n' | '\r' | '\t' | '\u{a0}');
            if !(blank && gap) { out.push(if blank { ' ' } else { c }) }
            gap = blank;
        }
        if out.is_empty() { return }
        let node = text_node(&out, &s.look, s.strike);
        // Neighbours with the same marks become one text.
        if let Some(l) = self.line.last_mut() && l["type"] == "text" && l["marks"] == node["marks"] {
            l["text"] = json!(l["text"].as_str().unwrap().to_string() + &out);
        } else { self.line.push(node) }
    }

    fn take_line(&mut self) -> Vec<Value> {
        let mut line = std::mem::take(&mut self.line);
        while let Some(l) = line.last_mut() {
            let t = l["text"].as_str().unwrap_or("").trim_end().to_string();
            if !t.is_empty() { l["text"] = json!(t); break }
            line.pop();
        }
        line
    }
    fn flush(&mut self) {
        let line = self.take_line();
        if !line.is_empty() { self.out.push(para(line)) }
    }

    fn children(&mut self, n: &Handle, s: &Style) { for c in n.children.borrow().iter() { self.node(c, s) } }

    /// The blocks of one element on their own, for a list line or a quote.
    fn inner(n: &Handle, s: &Style) -> Vec<Value> {
        let mut b = Blocks::default();
        b.children(n, s);
        b.flush();
        b.out
    }
    /// The same, but all in one line, for a heading or a table cell.
    fn one_line(n: &Handle, s: &Style) -> Vec<Value> {
        let mut line: Vec<Value> = vec![];
        for b in Self::inner(n, s) { gather(&b, &mut line) }
        line
    }

    fn list(&mut self, kind: &str, items: Vec<Value>) {
        if !items.is_empty() { self.out.push(json!({"type": kind, "content": items})) }
    }

    fn node(&mut self, n: &Handle, s: &Style) {
        if let NodeData::Text { contents } = &n.data { return self.text(&contents.borrow(), s) }
        let mut name = tag(n).to_string();
        let mut deeper = s.clone();
        if matches!(name.as_str(), "ul" | "ol" | "blockquote") { if s.nest < NEST { deeper.nest += 1 } else { name = "div".into() } }
        let s = &deeper;
        match name.as_str() {
            "" => self.children(n, s),
            "script" | "style" | "iframe" | "object" | "embed" | "link" | "meta" | "title" | "head" | "noscript" | "template" => {}
            "br" => if !self.line.is_empty() { self.line.push(json!({"type": "hardBreak"})) },
            "hr" => { self.flush(); self.out.push(json!({"type": "horizontalRule"})) }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                let line = Self::one_line(n, &Style::default());
                if !line.is_empty() { self.out.push(json!({"type": "heading", "attrs": {"level": name[1..].parse::<u8>().unwrap()}, "content": line})) }
            }
            "ul" | "ol" => {
                self.flush();
                let mut items: Vec<Value> = vec![];
                for c in n.children.borrow().iter() {
                    let mut inner = if tag(c) == "ul" || tag(c) == "ol" { let mut b = Blocks::default(); b.node(c, s); b.out } else { Self::inner(c, &Self::style(c, s)) };
                    if inner.is_empty() { continue }
                    // A list directly in a list belongs to the line before it.
                    if tag(c) != "li" && let Some(last) = items.last_mut() { last["content"].as_array_mut().unwrap().append(&mut inner); continue }
                    if inner[0]["type"] != "paragraph" {
                        let first = if inner[0]["type"] == "heading" { para(inner.remove(0)["content"].as_array().cloned().unwrap_or_default()) } else { json!({"type": "paragraph"}) };
                        inner.insert(0, first);
                    }
                    items.push(json!({"type": "listItem", "content": inner}));
                }
                self.list(if name == "ul" { "bulletList" } else { "orderedList" }, items);
            }
            "blockquote" => {
                self.flush();
                let inner = Self::inner(n, s);
                if !inner.is_empty() { self.out.push(json!({"type": "blockquote", "content": inner})) }
            }
            "pre" => {
                self.flush();
                let mut t = String::new();
                raw_text(n, &mut t);
                let t = t.trim_matches('\n').replace('\r', "");
                if !t.trim().is_empty() { self.out.push(json!({"type": "codeBlock", "content": [{"type": "text", "text": t}]})) }
            }
            "table" => {
                self.flush();
                let (mut rows, mut items) = (vec![], vec![]);
                find(n, &["tr"], &mut rows);
                for r in rows {
                    let (mut cells, mut line) = (vec![], vec![]);
                    find(&r, &["td", "th"], &mut cells);
                    for c in cells {
                        let mut cell = Self::one_line(&c, s);
                        if cell.is_empty() { continue }
                        if !line.is_empty() { line.push(json!({"type": "text", "text": " "})) }
                        line.append(&mut cell);
                    }
                    if !line.is_empty() { items.push(json!({"type": "listItem", "content": [para(line)]})) }
                }
                self.list("bulletList", items);
            }
            "p" | "div" | "section" | "article" | "main" | "header" | "footer" | "aside" | "nav" | "figure" | "figcaption" | "li" | "dl" | "dt" | "dd"
            | "address" | "fieldset" | "form" | "details" | "summary" | "body" | "html" | "tr" | "td" | "th" => {
                self.flush();
                self.children(n, &Self::style(n, s));
                self.flush();
            }
            _ => self.children(n, &Self::style(n, s)),
        }
    }
}

/// All text of a block, in order. Blocks next to each other get a space between them.
fn gather(b: &Value, line: &mut Vec<Value>) {
    let kids = b["content"].as_array().cloned().unwrap_or_default();
    if kids.first().is_some_and(|k| k["type"] == "text") && !line.is_empty() { line.push(json!({"type": "text", "text": " "})) }
    for k in kids {
        match k["type"].as_str() {
            Some("text") => line.push(k),
            Some("hardBreak") => line.push(json!({"type": "text", "text": " "})),
            _ => gather(&k, line),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::md::from_doc;
    fn md(h: &str) -> String { from_doc(&json!({"content": to_nodes(h)})).0 }

    #[test]
    fn keeps_bold_lists_headings_quotes_links() {
        let h = "<html><body>\r\n<!--StartFragment--><h2>Správa <span>dňa</span></h2><p>Text s <b>tučným </b>a <i>šikmým</i>\n slovom, <a href=\"https://e.com/x\">odkaz</a>.</p>\
            <ul>\n<li>prvý <strong>bod</strong></li>\n<li><p>druhý</p><ul><li>vnorený</li></ul></li></ul><ol><li>raz</li></ol><blockquote><p>citát</p></blockquote>\
            <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table><script>x()</script><!--EndFragment--></body></html>";
        assert_eq!(md(h), "## Správa dňa\n\nText s **tučným** a *šikmým* slovom, [odkaz](https://e.com/x).\n\n- prvý **bod**\n\n- druhý\n\n  - vnorený\n\n- raz\n\n> citát\n\n- A B\n\n- 1 2");
    }
    #[test]
    fn css_weight_counts_and_docs_wrapper_is_not_bold() {
        assert_eq!(md("<b style=\"font-weight:normal\" id=docs><p><span style=\"font-weight:700\">tučné</span> nie</p><p style=\"font-style: italic\">x</p></b>"), "**tučné** nie\n\n*x*");
    }
    #[test]
    fn strange_nesting_does_not_break() {
        let deep = |a: &str, b: &str, n: usize| to_nodes(&format!("{}x{}", a.repeat(n), b.repeat(n)));
        assert!(deep("<div>", "</div>", 2000).is_empty());
        for (a, b) in [("<ul><li>", "</li></ul>"), ("<blockquote>", "</blockquote>")] {
            let j = json!(deep(a, b, 60)).to_string();
            assert!(j.contains("\"x\"") && serde_json::from_str::<Value>(&j).is_ok());
        }
    }

    #[test]
    fn code_and_breaks() {
        assert_eq!(md("<p>a<br>b <code>c_d</code></p><pre>x = 1\ny = 2</pre>"), "a\nb `c_d`\n\n`x = 1 y = 2`");
    }
}
