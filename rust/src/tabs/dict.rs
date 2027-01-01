//! Dictionary: words that the voice says wrong, and how to write them for the voice.
use crate::{files::file_name, parts::*, win::{Win, lang_name}};
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::cmp::Ordering;
use windows_sys::Win32::Globalization::{CompareStringEx, LINGUISTIC_IGNORECASE, SORT_DIGITSASNUMBERS};

pub struct Dict {
    enabled: bool,
    pub entries: Vec<Value>,
    pub loaded: bool,
    pub error: Option<String>,
    /// Tick "Case" of the new word.
    case: bool,
    /// The row that is open for a change, as `key`.
    edit: Option<Value>,
}
impl Default for Dict { fn default() -> Self { Self { enabled: true, entries: vec![], loaded: false, error: None, case: false, edit: None } } }
impl Dict { pub fn on(&self) -> bool { self.enabled } }

/// What makes a row different from all others. The server gives new ids at each save, so an id is no good for this.
fn key(e: &Value) -> Value { json!([e["word"], e["case_sensitive"], e["lang"]]) }
/// Order of words as a reader of the language expects it: c, č, d.
fn compare(a: &str, b: &str, lang: &str) -> Ordering {
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (a, b, lang) = (w(a), w(b), w(lang));
    let r = unsafe { CompareStringEx(lang.as_ptr(), LINGUISTIC_IGNORECASE | SORT_DIGITSASNUMBERS, a.as_ptr(), -1, b.as_ptr(), -1, std::ptr::null(), std::ptr::null(), 0) };
    r.cmp(&2)
}

/// One change of the word list at a time. Each one reads the list first and then replaces it.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Win {
    fn dict_take(&mut self, r: Result<Value, String>, cx: &mut Context<Self>) -> bool {
        let ok = r.is_ok();
        match r {
            Ok(mut v) => {
                self.dict.enabled = v["enabled"].as_bool().unwrap_or(true);
                if let Value::Array(a) = v["entries"].take() { self.dict.entries = a }
                (self.dict.loaded, self.dict.error) = (true, None);
            }
            Err(e) => self.dict.error = Some(e),
        }
        cx.notify();
        ok
    }
    pub fn dict_load(&mut self, cx: &mut Context<Self>) {
        self.call(cx, |api| api.get("/api/pronunciation").map_err(|e| format!("The word list cannot be loaded: {e} Your saved words are safe.")), |w, r, cx| { w.dict_take(r, cx); });
    }
    /// The server replaces the whole list at each save. So take its newest list first, change it, then send it back. No list, no save.
    fn dict_change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Value) -> Result<(), String> + Send + 'static, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        let had = self.dict.entries.len();
        self.call(cx, move |api| {
            let _one = ONE.lock();
            let mut all = api.get("/api/pronunciation").map_err(|e| format!("Not saved: {e} Your saved words are safe."))?;
            if !all["entries"].is_array() { return Err("Not saved: the server sent no word list.".into()) }
            // A damaged or locked file looks like an empty list. A save would then really empty it.
            if had > 0 && all["entries"].as_array().is_some_and(Vec::is_empty) { return Err("Not saved: the server sent an empty list, but there were words before. Look at pronunciation.json. Your words are also in pronunciation.bak.json.".into()) }
            change(&mut all)?;
            api.post("/api/pronunciation", &json!({"enabled": all["enabled"], "entries": all["entries"]})).map_err(|e| format!("Not saved: {e}"))
        }, |w, r, cx| if w.dict_take(r, cx) { then(w, cx) } else if w.tabs.now != super::Tab::Dict { w.tell(w.dict.error.clone().unwrap_or_default(), cx) });
    }
    fn dict_set(&mut self, row: Value, new: Value, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        let old = key(&row);
        self.dict_change(cx, move |all| {
            let e = all["entries"].as_array_mut().unwrap().iter_mut().find(|e| key(e) == old).ok_or("Not saved: this word is no longer in the list.")?;
            for (k, v) in new.as_object().unwrap() { e[k] = v.clone() }
            Ok(())
        }, then);
    }
    pub fn dict_on(&mut self, on: bool, cx: &mut Context<Self>) { self.dict_change(cx, move |all| { all["enabled"] = json!(on); Ok(()) }, |_, _| {}) }
    pub fn dict_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (word, say) = (self.field_text("dAddWord", cx).trim().to_string(), self.field_text("dAddRepl", cx).trim().to_string());
        let (lang, case) = (self.row_value("dLang"), self.dict.case);
        // The server has the same rule: "č" for all cases and "Č" for the capital only are two words.
        let same = |e: &Value| { let w = e["word"].as_str().unwrap_or(""); e["case_sensitive"].as_bool().unwrap_or(false) == case && if case { w == word } else { w.to_lowercase() == word.to_lowercase() } };
        let error = if word.is_empty() { Some("Type the word that sounds wrong.".to_string()) } else if say.is_empty() { Some("Type how the voice must say it.".into()) }
            else if self.dict.entries.iter().any(|e| e["lang"] == lang.as_str() && same(e)) { Some(format!("“{word}” is already in the list of this language.")) } else { None };
        if error.is_some() { self.dict.error = error; return cx.notify() }
        let first = self.field("dAddWord", "", false, window, cx).read(cx).focus.clone();
        window.focus(&first, cx);
        let new = json!({"id": "", "word": word, "replacement": say, "case_sensitive": case, "lang": lang, "enabled": true});
        self.dict_change(cx, move |all| { all["entries"].as_array_mut().unwrap().push(new); Ok(()) }, move |w, cx| {
            w.field_set("dAddWord", "", cx);
            w.field_set("dAddRepl", "", cx);
            w.dict.case = false;
            w.tell(format!("“{word}” is added."), cx);
        });
    }
    fn dict_edit(&mut self, row: &Value, window: &mut Window, cx: &mut Context<Self>) {
        for (id, k) in [("dEditWord", "word"), ("dEditRepl", "replacement")] { let f = self.field(id, "", false, window, cx); f.update(cx, |f, cx| f.set(row[k].as_str().unwrap_or(""), cx)) }
        self.dict.edit = Some(key(row));
        let f = self.field("dEditRepl", "", false, window, cx);
        f.update(cx, |f, cx| f.select_all(cx));
        window.focus(&f.read(cx).focus.clone(), cx);
        cx.notify();
    }
    pub fn dict_keep(&mut self, cx: &mut Context<Self>) {
        let Some(k) = self.dict.edit.clone() else { return };
        let Some(row) = self.dict.entries.iter().find(|e| key(e) == k).cloned() else { self.dict.edit = None; return cx.notify() };
        let (word, say) = (self.field_text("dEditWord", cx).trim().to_string(), self.field_text("dEditRepl", cx).trim().to_string());
        if word.is_empty() || say.is_empty() { self.dict.error = Some("Both boxes need a text.".into()); return cx.notify() }
        self.dict_set(row, json!({"word": word, "replacement": say}), cx, |w, cx| { w.dict.edit = None; cx.notify() });
    }
    pub fn dict_leave(&mut self, cx: &mut Context<Self>) { self.dict.edit = None; self.dict.error = None; cx.notify() }

    /// The rows of the shown language, in the chosen order. "added" = the order of the saved list.
    pub fn dict_rows(&self) -> Vec<Value> {
        let lang = self.row_value("dLang");
        let mut rows: Vec<Value> = self.dict.entries.iter().filter(|e| e["lang"] == lang.as_str()).cloned().collect();
        let (by, down) = self.dict_sort();
        if by != "added" { rows.sort_by(|a, b| compare(a[by].as_str().unwrap_or(""), b[by].as_str().unwrap_or(""), &lang)) }
        if down { rows.reverse() }
        rows
    }
    fn dict_sort(&self) -> (&str, bool) { let s = &self.local.get("dictSort"); (s.and_then(|s| s["by"].as_str()).unwrap_or("word"), s.is_some_and(|s| s["down"] == true)) }

    fn dict_import(&mut self, cx: &mut Context<Self>) {
        self.open_file("Import", cx, |w, path, cx| {
            let (before, lang, name) = (w.dict.entries.len(), w.row_value("dLang"), file_name(&path));
            let file = name.clone();
            w.call(cx, move |api| {
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                let _one = ONE.lock();
                api.form("/api/pronunciation/import", &[("lang", &lang)], Some((&file, &bytes)))
            }, move |w, r, cx| {
                let n = r.as_ref().ok().and_then(|v| v["imported"].as_u64()).unwrap_or(0);
                if w.dict_take(r.map_err(|e| format!("Import failed: {e}")), cx) {
                    let new = w.dict.entries.len().saturating_sub(before) as u64;
                    w.tell(format!("{n} rows from {name}: {new} new, {} changed.", n.saturating_sub(new)), cx);
                }
            });
        });
    }
    fn dict_export(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        let lang = self.row_value("dLang");
        self.save_file(&format!("pronunciation-{lang}.{kind}"), cx, move |api, to| api.save(&format!("/api/pronunciation/export?format={kind}&lang={lang}"), to));
    }

    // ---- the page -------------------------------------------------------------------------

    pub fn dict_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let (lang, on, live) = (self.row_value("dLang"), self.dict.enabled, self.dict.loaded);
        let rows = self.dict_rows();
        let others = self.dict.entries.len() - rows.len();
        let word = self.text_box("dAddWord", "Word, for example atd.", false, window, cx);
        let say = self.text_box("dAddRepl", "Say it as, for example a tak ďalej", false, window, cx);
        let top = card(t).flex().flex_col().gap(px(10.))
            .child(check(t, "dictOn", "Fix pronunciation before speaking", on, live).on_click(cx.listener(move |w, _, _, cx| if live { w.dict_on(!w.dict.enabled, cx) })))
            .child(small(t, "The voice does not take instructions, so a wrong word is written in a different way. This works in Quick, in Long text and for the hotkey."))
            .when(live && !on, |d| d.child(div().px(px(10.)).py(px(7.)).rounded(px(8.)).border_1().border_color(t.warn_line).bg(t.warn_bg).text_color(t.warn_fg).child("This is off. The voice reads the text exactly as it is written.")))
            .child(div().flex().items_end().gap(px(12.)).child(self.select("dLang", "Words for", true, Some(200.), true, window, cx))
                .child(small(t, format!("Each word belongs to one language.{}", if others == 0 { String::new() } else { format!(" {others} more {} saved for other languages.", if others == 1 { "word is" } else { "words are" }) })).pb(px(8.))))
            .child(div().flex().items_center().gap(px(8.)).child(word.flex_1()).child(say.flex_1())
                .child(check(t, "dAddCase", "Case", self.dict.case, live).on_click(cx.listener(|w, _, _, cx| { w.dict.case = !w.dict.case; cx.notify() })))
                .child({ let b = button(t, "dAdd", "Add", Look::Main, live); if live { b.on_click(cx.listener(|w, _, window, cx| w.dict_add(window, cx))) } else { b } }))
            .child(small(t, "Whole words only. The longest match wins. Use Case when Č and č must be different."))
            .children(self.dict.error.clone().map(|e| div().text_color(t.error).child(e)))
            .when(!live, |d| d.child(div().flex().child(button(t, "dictLoad", "Load the list again", Look::Plain, true).on_click(cx.listener(|w, _, _, cx| w.dict_load(cx))))));
        let (by, down) = self.dict_sort();
        let head = |id: &'static str, name: &'static str, cx: &mut Context<Self>| {
            let me = by == id;
            tip(button(t, id, format!("{name}{}", if !me { "" } else if down { " ▼" } else { " ▲" }), if me { Look::On } else { Look::Small }, true), t, format!("Sort by {name}")).on_click(cx.listener(move |w, _, _, cx| {
                // The same column again turns the order. "Added" starts with the newest.
                let down = if w.dict_sort().0 == id { !w.dict_sort().1 } else { id == "added" };
                w.keep_local("dictSort", json!({"by": id, "down": down}), cx);
            }))
        };
        let mut table = card(t).flex().flex_col().gap(px(4.));
        table = if rows.is_empty() { table.child(div().text_color(t.muted).child(if live { format!("No {} words yet. Add one above.", self.dict_lang(&lang)) } else { "The word list is not loaded.".into() })) }
            else { table.child(div().flex().items_center().gap(px(10.)).pb(px(6.)).child(div().w(px(230.)).child(div().flex().child(head("word", "Word", cx)))).child(div().flex_1().child(div().flex().child(head("replacement", "Say it as", cx)))).child(head("added", "Added", cx))) };
        for (n, row) in rows.into_iter().enumerate() {
            let line = div().flex().items_center().gap(px(10.)).py(px(4.)).border_t_1().border_color(t.line);
            if self.dict.edit.as_ref() == Some(&key(&row)) {
                let (a, b) = (self.text_box("dEditWord", "Word", false, window, cx), self.text_box("dEditRepl", "Say it as", false, window, cx));
                table = table.child(line.child(a.w(px(230.))).child(b.flex_1()).child(button(t, "dKeep", "Save", Look::Main, true).on_click(cx.listener(|w, _, _, cx| w.dict_keep(cx)))).child(button(t, "dLeave", "Cancel", Look::Plain, true).on_click(cx.listener(|w, _, _, cx| w.dict_leave(cx)))));
                continue;
            }
            let s = |k: &str| row[k].as_str().unwrap_or("").to_string();
            let (word, say) = (s("word"), s("replacement"));
            let sound = format!("dict {}", key(&row));
            let flag = |id: &'static str, k: &'static str, name: &'static str, cx: &mut Context<Self>| { let (row, now) = (row.clone(), row[k] == true); check(t, (id, n), name, now, true).on_click(cx.listener(move |w, _, _, cx| w.dict_set(row.clone(), json!({k: !now}), cx, |_, _| {}))) };
            let act = |id: &'static str, name: String| button(t, (id, n), name, Look::Small, true);
            let (r1, r2, r3) = (row.clone(), row.clone(), row.clone());
            let (now, name) = (self.ear.now.as_ref() == Some(&sound), word.clone());
            table = table.child(line.when(row["enabled"] != true, |d| d.opacity(0.55))
                .child(div().w(px(230.)).flex_none().font_weight(FontWeight::SEMIBOLD).child(word)).child(div().flex_1().min_w_0().child(say.clone()))
                .child(flag("dict-on", "enabled", "On", cx)).child(flag("dict-case", "case_sensitive", "Case", cx))
                .child(act("dict-hear", if now { "■ Stop".into() } else { "▶ Listen".into() }).on_click(cx.listener(move |w, _, _, cx| {
                    let body = json!({"text": say, "lang": r1["lang"], "voice": w.voice, "total_steps": w.num("total_steps", 8.) as i64, "speed": w.speed});
                    w.hear(sound.clone(), cx, move |api| api.speak(&body).map(|c| c.wav));
                })))
                .child(act("dict-edit", "Edit".into()).on_click(cx.listener(move |w, _, window, cx| w.dict_edit(&r2, window, cx))))
                .child(act("dict-del", "×".into()).aria_label("Delete").text_color(t.error).on_click(cx.listener(move |w, _, window, cx| {
                    let k = key(&r3);
                    w.ask(format!("Delete “{name}”?"), "", "Delete", None, window, cx, move |w, _, _, cx| w.dict_change(cx, move |all| { all["entries"].as_array_mut().unwrap().retain(|e| key(e) != k); Ok(()) }, |_, _| {}));
                }))));
        }
        let files = div().flex().gap(px(8.))
            .child(button(t, "dImport", "Import CSV or JSON…", Look::Plain, live).on_click(cx.listener(|w, _, _, cx| w.dict_import(cx))))
            .child(button(t, "dExpCsv", "Export CSV…", Look::Plain, live).on_click(cx.listener(|w, _, _, cx| w.dict_export("csv", cx))))
            .child(button(t, "dExpJson", "Export JSON…", Look::Plain, live).on_click(cx.listener(|w, _, _, cx| w.dict_export("json", cx))));
        self.page("dict", div().child(div().flex().flex_col().gap(px(10.)).child(top).child(table).child(files)), cx)
    }
    fn dict_lang(&self, code: &str) -> String {
        self.cfg["languages"].as_array().into_iter().flatten().find(|l| l["code"] == code).and_then(|l| l["name"].as_str()).map_or_else(|| lang_name(code).to_string(), String::from)
    }
}

#[cfg(test)]
mod tests {
    use super::compare;
    #[test]
    fn slovak_order() {
        let mut w = ["čaj", "dom", "cap", "Cukor", "slovo 10", "slovo 9", "chata", "hora"];
        w.sort_by(|a, b| compare(a, b, "sk"));
        assert_eq!(w, ["cap", "Cukor", "čaj", "dom", "hora", "chata", "slovo 9", "slovo 10"]);
    }
}
