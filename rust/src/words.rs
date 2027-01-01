//! Which word is spoken now, and how sentences flow on the page. Rules from the old web page.
use crate::md::{self, Kind, Look};
use serde_json::Value;
use std::{collections::HashMap, ops::Range};

/// One spoken word: `start..end` in seconds of the clip. Rows with the same `group` light up together.
#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub w: String, pub start: f64, pub end: f64, pub group: Option<String> }

pub fn rows(v: &Value) -> Vec<Row> {
    v.as_array().into_iter().flatten().filter_map(|r| Some(Row {
        w: r["w"].as_str().unwrap_or("").into(),
        start: r["start"].as_f64()?, end: r["end"].as_f64()?,
        group: (!r["g"].is_null()).then(|| r["g"].to_string()),
    })).collect()
}

/// Letters, digits and `_`, the same as `[\p{L}\p{N}_]+`.
pub fn split(s: &str) -> Vec<Range<usize>> {
    let (mut out, mut from) = (vec![], None);
    for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
        match (c.is_alphanumeric() || c == '_', from) {
            (true, None) => from = Some(i),
            (false, Some(a)) => { out.push(a..i); from = None }
            _ => {}
        }
    }
    out
}

/// A guess from word length, for when exact times are off (`wordEstimateRows`).
pub fn estimate(text: &str, length: f64) -> Vec<Row> {
    let words = split(text);
    if words.is_empty() || length <= 0. { return vec![] }
    // The page weighs each display word alone, so a word never ends with a comma here.
    let share = |r: &Range<usize>| text[r.clone()].chars().count() as f64 + 1.;
    let total: f64 = words.iter().map(share).sum();
    let (mut run, mut prev, last) = (0., 0., words.len() - 1);
    words.iter().enumerate().map(|(k, r)| {
        run += share(r);
        let end = if k == last { length } else { length * (0.02 + 0.93 * run / total) };
        let row = Row { w: text[r.clone()].into(), start: prev, end, group: None };
        prev = end;
        row
    }).collect()
}

/// Row -> display words. None when the two lists do not fit (`segWordMap`).
pub fn map(rows: &[Row], text: &str) -> Option<Vec<Vec<usize>>> {
    let low = |s: &str| split(s).into_iter().map(|r| s[r].to_lowercase()).collect::<Vec<_>>();
    let shown = low(text);
    let mut next = 0;
    rows.iter().map(|r| {
        let sub = low(&r.w);
        if sub.is_empty() { return Some(vec![]) }
        let at = (next..=next + 3).find(|i| shown.get(*i) == Some(&sub[0]))?;
        next = at + sub.len();
        (next <= shown.len()).then(|| (at..next).collect())
    }).collect()
}

/// The words to mark at `t` seconds. Between two words the last mark stays; it goes 0.15 s after the end.
pub fn marked(rows: &[Row], map: Option<&Vec<Vec<usize>>>, words: usize, t: f64, before: &[usize]) -> Vec<usize> {
    let Some(k) = rows.iter().position(|r| t >= r.start && t < r.end) else {
        return if rows.last().is_none_or(|r| t >= r.end + 0.15) { vec![] } else { before.to_vec() };
    };
    let mut out: Vec<usize> = map.map(|m| {
        (0..rows.len()).filter(|j| *j == k || (rows[k].group.is_some() && rows[*j].group == rows[k].group)).flat_map(|j| m[j].clone()).collect()
    }).unwrap_or_default();
    if out.is_empty() && words > 0 { out.push(k.min(words - 1)) }
    out
}

/// One paragraph, heading, list line or quote in the reader.
#[derive(Clone, Debug)]
pub struct Block { pub kind: Kind, pub text: String, pub segs: Vec<Seg>, pub looks: Vec<(Range<usize>, Look)> }
/// One sentence in a block. `words[k]` is None when the word is not visible, such as a part of a link.
#[derive(Clone, Debug)]
pub struct Seg { pub i: usize, pub range: Range<usize>, pub words: Vec<Option<Range<usize>>> }

/// `renderSegs`: which sentence starts a new block, and which one flows on in the same block.
pub fn flow(display: &[String], pauses: &[f64], tags: &HashMap<usize, String>) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    for (i, t) in display.iter().enumerate() {
        let first = t.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        let mut kind = md::line_kind(first).0;
        let numbered = first.trim_start().split_once([' ', '\t']).is_some_and(|(n, _)| {
            let d = n.trim_end_matches(['.', ')']);
            d.len() + 1 == n.len() && (1..=2).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit())
        });
        if numbered { kind = Kind::Item }
        let near = i > 0 && pauses.get(i - 1).copied().unwrap_or(1.) < 2.5;
        let join = near && match (kind, out.last().map(|b| b.kind)) {
            (Kind::Para, Some(_)) => true,
            (Kind::Quote, Some(Kind::Quote)) => true,
            _ => false,
        };
        if !join { out.push(Block { kind, text: String::new(), segs: vec![], looks: vec![] }) }
        let b = out.last_mut().unwrap();
        if join { b.text.push(' ') } else if kind == Kind::Item && !numbered { b.text.push_str("•  ") }
        let from = b.text.len();
        let words = split(t);
        let mut places: Vec<Option<Range<usize>>> = vec![None; words.len()];
        let mut base = 0; // start of the line in `t`
        for (n, line) in t.split('\n').enumerate() {
            if n > 0 { b.text.push('\n') }
            let body = md::line_kind(line).1;
            for r in md::inline(&line[body..]) {
                let raw = base + body + r.raw.start..base + body + r.raw.end;
                let at = b.text.len();
                b.text.push_str(&t[raw.clone()]);
                let first = words.partition_point(|w| w.start < raw.start);
                for (k, w) in words.iter().enumerate().skip(first).take_while(|(_, w)| w.end <= raw.end) {
                    places[k] = Some(at + w.start - raw.start..at + w.end - raw.start);
                }
                if r.look != Look::default() { b.looks.push((at..b.text.len(), r.look)) }
            }
            base += line.len() + 1;
        }
        b.segs.push(Seg { i, range: from..b.text.len(), words: places });
        if let Some(tag) = tags.get(&i) { b.text.push_str(&format!(" {tag}")) }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn marks_slovak_words_and_groups() {
        let r = rows(&json!([{"w": "Mám", "start": 0.0, "end": 0.3}, {"w": "dvadsať", "start": 0.3, "end": 0.6, "g": 1}, {"w": "5", "start": 0.6, "end": 0.9, "g": 1}, {"w": "eur.", "start": 1.0, "end": 1.4}]));
        let text = "Mám dvadsať 5 eur.";
        let m = map(&r, text);
        assert_eq!(m, Some(vec![vec![0], vec![1], vec![2], vec![3]]));
        assert_eq!(marked(&r, m.as_ref(), 4, 0.1, &[]), [0]);
        assert_eq!(marked(&r, m.as_ref(), 4, 0.7, &[]), [1, 2]);
        assert_eq!(marked(&r, m.as_ref(), 4, 0.95, &[1, 2]), [1, 2]); // a gap keeps the mark
        assert_eq!(marked(&r, m.as_ref(), 4, 1.54, &[3]), [3]);
        assert!(marked(&r, m.as_ref(), 4, 1.56, &[3]).is_empty());
        assert_eq!(map(&r, "celkom iný text tu je"), None);
        assert_eq!(marked(&r, None, 2, 1.1, &[]), [1]);
    }
    #[test]
    fn estimate_covers_the_clip() {
        let e = estimate("Ahoj, krásny svet", 2.);
        assert_eq!((e.len(), e[0].start, e[2].end), (3, 0., 2.));
        assert!(e[1].end - e[1].start > e[0].end - e[0].start);
    }
    #[test]
    fn sentences_flow_into_blocks() {
        let d: Vec<String> = ["# Nadpis", "Prvá **tučná** veta.", "Druhá [veta](https://a.b).", "- bod", "Nový odsek."].map(String::from).to_vec();
        let b = flow(&d, &[3., 1., 3., 3., 1.], &HashMap::new());
        assert_eq!(b.iter().map(|b| (b.kind, b.text.as_str())).collect::<Vec<_>>(), [
            (Kind::Heading(1), "Nadpis"), (Kind::Para, "Prvá tučná veta. Druhá veta."), (Kind::Item, "•  bod"), (Kind::Para, "Nový odsek.")]);
        let words = |b: &Block, s: usize| b.segs[s].words.iter().map(|w| w.clone().map(|r| b.text[r].to_string())).collect::<Vec<_>>();
        assert_eq!(words(&b[1], 0), [Some("Prvá".into()), Some("tučná".into()), Some("veta".into())]);
        assert_eq!(words(&b[1], 1), [Some("Druhá".into()), Some("veta".into()), None, None, None]);
    }
}
