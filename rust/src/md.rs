//! The small Markdown of the app: `mdToEditorHTML`, `mdLite` and the editor serializer of the old web page.
use serde_json::{Value, json};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look { pub bold: bool, pub italic: bool, pub code: bool, pub href: Option<String> }

/// `raw` is the place of the text in the source string. The text itself is `&source[raw]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Run { pub raw: Range<usize>, pub look: Look }

/// Split one line into styled runs. `**b**`, `__b__`, `*i*`, `` `c` `` and `[text](url)`.
pub fn inline(s: &str) -> Vec<Run> {
    let mut out = vec![];
    walk(s, 0..s.len(), &Look::default(), &mut out);
    out
}

fn walk(s: &str, range: Range<usize>, look: &Look, out: &mut Vec<Run>) {
    let (mut i, mut plain) = (range.start, range.start);
    let end = range.end;
    while i < end {
        let rest = &s[i..end];
        let hit: Option<(Range<usize>, usize, Look)> = if rest.starts_with('`') {
            rest[1..].find('`').filter(|n| *n > 0).map(|n| (i + 1..i + 1 + n, i + n + 2, Look { code: true, ..look.clone() }))
        } else if let Some(mark) = ["**", "__"].into_iter().find(|m| rest.starts_with(m)) {
            rest[2..].find(mark).filter(|n| *n > 0).map(|mut n| {
                while rest[2 + n + 2..].starts_with(&mark[..1]) { n += 1 } // `***x***`: the outer pair closes last
                (i + 2..i + 2 + n, i + n + 4, Look { bold: true, ..look.clone() })
            })
        } else if rest.starts_with('*') {
            rest[1..].find('*').filter(|n| *n > 0 && !rest[1..1 + n].starts_with(' ') && !rest[1..1 + n].ends_with(' '))
                .map(|n| (i + 1..i + 1 + n, i + n + 2, Look { italic: true, ..look.clone() }))
        } else if rest.starts_with('[') {
            rest.find("](").filter(|n| *n > 1 && !rest[1..*n].contains(']')).and_then(|n| {
                let close = rest[n..].find(')')? + n;
                let url = &rest[n + 2..close];
                let web = url.starts_with("http://") || url.starts_with("https://");
                Some((i + 1..i + n, i + close + 1, Look { href: web.then(|| url.to_string()), ..look.clone() }))
            })
        } else { None };
        match hit {
            Some((inner, next, l)) => {
                if plain < i { out.push(Run { raw: plain..i, look: look.clone() }) }
                if l.code && !look.code { out.push(Run { raw: inner, look: l }) } else { walk(s, inner, &l, out) }
                (i, plain) = (next, next);
            }
            None => i += rest.chars().next().unwrap().len_utf8(),
        }
    }
    if plain < end { out.push(Run { raw: plain..end, look: look.clone() }) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Heading(u8), Item, Quote, Para }

/// The block mark at the start of a line, and where the text begins.
pub fn line_kind(line: &str) -> (Kind, usize) {
    let lead = line.len() - line.trim_start().len();
    let t = &line[lead..];
    let hashes = t.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&hashes) && t[hashes..].starts_with([' ', '\t']) {
        let body = t[hashes..].trim_start();
        return (Kind::Heading(hashes as u8), line.len() - body.len());
    }
    if t.starts_with(['-', '*', '+']) && t[1..].starts_with([' ', '\t']) {
        return (Kind::Item, line.len() - t[1..].trim_start().len());
    }
    if let Some(q) = t.strip_prefix('>') { return (Kind::Quote, line.len() - q.trim_start().len()) }
    (Kind::Para, 0)
}

fn text_nodes(s: &str) -> Vec<Value> {
    inline(s).into_iter().filter(|r| !r.raw.is_empty()).map(|r| text_node(&s[r.raw], &r.look, false)).collect()
}

pub fn text_node(t: &str, look: &Look, strike: bool) -> Value {
    let mut marks = vec![];
    if look.code { marks.push(json!({"type": "code"})) } else {
        if let Some(h) = &look.href { marks.push(json!({"type": "link", "attrs": {"href": h}})) }
        if look.bold { marks.push(json!({"type": "bold"})) }
        if look.italic { marks.push(json!({"type": "italic"})) }
        if strike { marks.push(json!({"type": "strike"})) }
    }
    if marks.is_empty() { json!({"type": "text", "text": t}) } else { json!({"type": "text", "text": t, "marks": marks}) }
}

pub fn para(content: Vec<Value>) -> Value { json!({"type": "paragraph", "content": content}) }

/// Plain text or Markdown -> editor blocks. Each line is a block, as in the page. Table lines become list lines.
pub fn to_nodes(md: &str) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let item = |out: &mut Vec<Value>, content: Vec<Value>, open: bool| {
        let li = json!({"type": "listItem", "content": [para(content)]});
        match out.last_mut() {
            Some(l) if open && l["type"] == "bulletList" => l["content"].as_array_mut().unwrap().push(li),
            _ => out.push(json!({"type": "bulletList", "content": [li]})),
        }
    };
    let mut in_list = false;
    for raw in md.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let line = raw.trim_end();
        let t = line.trim();
        if t.is_empty() { in_list = false; continue }
        if t.len() > 1 && t.starts_with('|') && t.ends_with('|') {
            let cells: Vec<&str> = t.split('|').map(str::trim).filter(|c| c.chars().any(|c| !matches!(c, '-' | ':'))).collect();
            if !cells.is_empty() { item(&mut out, text_nodes(&cells.join(" ")), in_list); in_list = true }
            continue;
        }
        let (kind, at) = line_kind(line);
        let body = text_nodes(&line[at..]);
        match kind {
            Kind::Item => item(&mut out, body, in_list),
            Kind::Heading(n) => out.push(json!({"type": "heading", "attrs": {"level": n}, "content": body})),
            Kind::Quote => out.push(json!({"type": "blockquote", "content": [para(body)]})),
            Kind::Para => out.push(para(body)),
        }
        in_list = kind == Kind::Item;
    }
    out
}

/// Each line is plain text, Markdown marks stay as they are (`setEditorMarkdown`).
pub fn plain_nodes(text: &str) -> Vec<Value> {
    let out: Vec<Value> = text.lines().filter(|l| !l.trim().is_empty()).map(|l| para(vec![json!({"type": "text", "text": l})])).collect();
    if out.is_empty() { vec![json!({"type": "paragraph"})] } else { out }
}

/// Editor document -> Markdown for the server. The flag says that fenced code was dropped.
pub fn from_doc(doc: &Value) -> (String, bool) {
    let mut out = String::new();
    blocks(&doc["content"], "", &mut out);
    let cut = strip_fences(&out);
    let had = cut != out;
    let lines: Vec<&str> = cut.split('\n').map(str::trim_end).collect();
    let mut s = lines.join("\n");
    while s.contains("\n\n\n") { s = s.replace("\n\n\n", "\n\n") }
    (s.trim().to_string(), had)
}

fn strip_fences(s: &str) -> String {
    let mut s = s.to_string();
    for f in ["```", "~~~"] {
        while let Some(a) = s.find(f) {
            let b = s[a + 3..].find(f).map_or(s.len(), |n| a + n + 6);
            s.replace_range(a..b, "");
        }
    }
    s
}

fn plain(node: &Value) -> String {
    match &node["content"] {
        Value::Array(a) => a.iter().map(plain).collect(),
        _ if node["type"] == "hardBreak" => " ".into(),
        _ => node["text"].as_str().unwrap_or("").to_string(),
    }
}

/// `prefix` goes before each line of a nested block.
fn blocks(list: &Value, prefix: &str, out: &mut String) {
    for b in list.as_array().into_iter().flatten() {
        match b["type"].as_str().unwrap_or("") {
            "heading" => push(out, prefix, &format!("{} {}", "#".repeat(b["attrs"]["level"].as_u64().unwrap_or(1) as usize), plain(b).trim())),
            "codeBlock" => {
                let t = plain(b).split_whitespace().collect::<Vec<_>>().join(" ").replace('`', "");
                if !t.is_empty() { push(out, prefix, &format!("`{t}`")) }
            }
            "horizontalRule" => {}
            "blockquote" => {
                let mut inner = String::new();
                blocks(&b["content"], "", &mut inner);
                let q: Vec<String> = inner.trim_end().split('\n').map(|l| format!("> {l}")).collect();
                push(out, prefix, &q.join("\n"));
            }
            "bulletList" | "orderedList" => for li in b["content"].as_array().into_iter().flatten() {
                let mut inner = String::new();
                blocks(&li["content"], "", &mut inner);
                push(out, prefix, &format!("- {}", inner.trim().replace('\n', "\n  ")));
            },
            _ => push(out, prefix, &inline_md(&b["content"])),
        }
    }
}

fn push(out: &mut String, prefix: &str, text: &str) {
    for l in text.split('\n') { out.push_str(prefix); out.push_str(l); out.push('\n') }
    out.push('\n');
}

fn inline_md(content: &Value) -> String {
    let mut out = String::new();
    let mut open: Vec<(String, String)> = vec![]; // (kind + href, closing text)
    for n in content.as_array().into_iter().flatten() {
        if n["type"] == "hardBreak" { close_to(&mut out, &mut open, 0); out.push('\n'); continue }
        let has = |k: &str| n["marks"].as_array().and_then(|m| m.iter().find(|m| m["type"] == k));
        let mut want: Vec<(String, &str, String)> = vec![];
        if has("code").is_some() { want.push(("code".into(), "`", "`".into())) } else {
            if let Some(h) = has("link").and_then(|m| m["attrs"]["href"].as_str()).filter(|h| is_web(h)) { want.push((format!("link {h}"), "[", format!("]({h})"))) }
            if has("bold").is_some() { want.push(("bold".into(), "**", "**".into())) }
            if has("italic").is_some() { want.push(("italic".into(), "*", "*".into())) }
        }
        let same = open.iter().zip(&want).take_while(|(a, b)| a.0 == b.0).count();
        close_to(&mut out, &mut open, same);
        let text = n["text"].as_str().unwrap_or("");
        let body = text.trim_start();
        // Blanks stay outside of the marks: `** a**` is not bold.
        if body.is_empty() { out.push_str(text); continue }
        out.push_str(&text[..text.len() - body.len()]);
        for (k, start, end) in want.drain(same..) { out.push_str(start); open.push((k, end)) }
        out.push_str(body);
    }
    close_to(&mut out, &mut open, 0);
    out
}

fn close_to(out: &mut String, open: &mut Vec<(String, String)>, keep: usize) {
    if open.len() <= keep { return }
    let blank = out[out.trim_end().len()..].to_string();
    out.truncate(out.len() - blank.len());
    while open.len() > keep { out.push_str(&open.pop().unwrap().1) }
    out.push_str(&blank);
}

pub fn is_web(h: &str) -> bool {
    let h = h.to_ascii_lowercase();
    h.starts_with("http://") || h.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn looks(s: &str) -> Vec<(String, bool, bool, bool)> { inline(s).into_iter().map(|r| (s[r.raw].to_string(), r.look.bold, r.look.italic, r.look.code)).collect() }

    #[test]
    fn inline_marks() {
        assert_eq!(looks("a **b** *c* `d*e*` [f](https://x.y)"), [
            ("a ".into(), false, false, false), ("b".into(), true, false, false), (" ".into(), false, false, false), ("c".into(), false, true, false),
            (" ".into(), false, false, false), ("d*e*".into(), false, false, true), (" ".into(), false, false, false), ("f".into(), false, false, false)]);
        assert_eq!(looks("***x***"), [("x".to_string(), true, true, false)]);
        assert_eq!(looks("2 * 3 * 4"), [("2 * 3 * 4".to_string(), false, false, false)]);
        assert_eq!(looks("**ľúbiť"), [("**ľúbiť".to_string(), false, false, false)]);
    }
    #[test]
    fn round_trip() {
        for md in ["# Nadpis", "a **b** c", "**a *b* c**", "**a** *b*", "- jeden\n\n- dva", "> citát", "x `y` z", "[t](https://x.y) k"] {
            assert_eq!(from_doc(&json!({"content": to_nodes(md)})).0, md);
        }
    }
    #[test]
    fn plain_text_paste() {
        let n = to_nodes("Jedna\r\nDva\n\n| a | b |\n|---|---|\n| 1 | 2 |");
        assert_eq!(from_doc(&json!({"content": n})).0, "Jedna\n\nDva\n\n- a b\n\n- 1 2");
    }
    #[test]
    fn fences_go_away() {
        let n = plain_nodes("pred\n```\nkod\n```\npo");
        assert_eq!(from_doc(&json!({"content": n})), ("pred\n\npo".to_string(), true));
    }
}
