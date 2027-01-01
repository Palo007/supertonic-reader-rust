//! The text box: a gpdoc editor with our styles, the paste of web pages and the toolbar commands.
use crate::{clip, html, md};
use gpdoc::{DocumentSource, EditorConfig, EditorView, PluginViewExt, ViewBehavior, ViewPlugin};
use gpdoc_plugin::prelude::*;
use gpdoc_plugin_link::{link_activation, link_format};
use gpui::{App, ClipboardItem, Context, Entity, Window, div, prelude::*, px, rgba};
use serde_json::{Value, json};

/// Put blocks at the cursor, over the selection, the way a browser pastes.
#[derive(Clone)]
struct Insert(Vec<Value>);
impl Command for Insert { const NAME: &'static str = "insertBlocks"; }
/// Put blocks in place of the whole text. Undo brings the old text back.
#[derive(Clone)]
struct Replace(Vec<Value>);
impl Command for Replace { const NAME: &'static str = "replaceBlocks"; }

fn insert(ctx: CommandContext<'_>, cmd: Insert) -> CommandResult {
    let (doc, schema) = (ctx.document(), ctx.schema());
    let slice = Slice::max_open(schema, Fragment::from_json(schema, &Value::Array(cmd.0))?, false);
    let at = ctx.selection().bounds(doc);
    let Some(step) = Step::fit_replace(schema, doc.root(), at.start.0, at.end.0, &slice)? else { return Ok(None) };
    let (after, map) = step.preview(doc)?;
    let end = map.map(at.end, gpdoc_plugin::core::Affinity::After).position;
    let mut tx = ctx.transaction();
    tx.push(step);
    if let Some(caret) = after.nearest_text(end) { tx.select(Selection::caret(caret)) }
    Ok(Some(tx))
}

fn replace(ctx: CommandContext<'_>, cmd: Replace) -> CommandResult {
    let nodes = cmd.0.iter().map(|n| ctx.schema().node_from_json(n)).collect::<Result<Vec<_>, _>>()?;
    let mut tx = ctx.transaction();
    tx.push(Edit::ReplaceNodes { range: DocPos(0)..DocPos(ctx.document().size()), nodes });
    tx.select(Selection::caret(DocPos(1)));
    Ok(Some(tx))
}

/// Blocks on the clipboard: the formatted flavour first, then plain text.
pub fn clipboard_blocks(plain: Option<String>) -> Vec<Value> {
    let rich = clip::read_html(clip::QUICK).map(|h| html::to_nodes(&h)).unwrap_or_default();
    if rich.is_empty() { md::to_nodes(&plain.unwrap_or_default()) } else { rich }
}

struct Paste;
impl ViewBehavior for Paste {
    fn paste(&self, view: &mut EditorView, item: &ClipboardItem, window: &mut Window, cx: &mut Context<EditorView>) -> bool {
        let nodes = clipboard_blocks(item.text());
        if nodes.is_empty() { return false }
        // Undo must bring back a pasted-over selection, so this is one command.
        match view.run(Insert(nodes), window, cx) {
            Ok(_) => true,
            Err(e) => { eprintln!("paste with format failed, plain paste instead: {e}"); false }
        }
    }
}

const HEAD_SIZES: [f32; 6] = [25., 21., 18.5, 17., 16., 16.];

fn views() -> [ViewPlugin; 3] {
    use gpdoc_plugin::core::TextLength;
    [
        ViewPlugin::new("webPaste", || Paste),
        ViewPlugin::named("headingFormat").node_format("heading", |attrs, f| {
            let n = attrs.get("level").and_then(Value::as_u64).unwrap_or(1).clamp(1, 6) as usize;
            f.bold = true;
            f.font_size = Some(TextLength::Pixels(HEAD_SIZES[n - 1]));
            f.line_height = Some(TextLength::Em(1.35));
        }),
        ViewPlugin::named("codeLook").mark_format("code", |_, f| {
            f.font_family = Some("Consolas".into());
            f.background = Some([0x87, 0x95, 0xa3, 0x2e]);
        }),
    ]
}

fn heading_view() -> ViewPlugin { gpdoc_plugin_heading::heading_block(|b, _, _| div().pt(px(6.)).pb(px(2.)).child(b.content)) }
fn quote_view() -> ViewPlugin { gpdoc_plugin_blockquote::quote_block(|b, _, _| div().my(px(4.)).pl(px(12.)).border_l_3().border_color(rgba(0x8795a3aa)).opacity(0.85).child(b.content)) }
fn code_view() -> ViewPlugin { gpdoc_plugin_code_block::code_block_body(|b, _, _| div().my(px(4.)).px(px(10.)).py(px(6.)).rounded(px(6.)).bg(rgba(0x8795a32e)).font_family("Consolas").child(b.content)) }
fn item_view() -> ViewPlugin {
    gpdoc_plugin_list_item::list_item_body(|row, _, _| {
        div().flex().items_start().pl(px(6.)).child(div().flex_none().w(px(20.)).child(row.marker)).child(div().flex_1().min_w_0().child(row.content))
    })
}
fn link_views() -> [ViewPlugin; 2] { [link_format(), link_activation()] }

pub fn config() -> EditorConfig {
    let own: Plugin = Plugin::new("ownCommands", |p| {
        p.command::<Insert>(insert);
        p.command::<Replace>(replace);
    });
    // AltGr is Ctrl+Alt in Windows. On a Slovak keyboard AltGr+C is "&" and AltGr+1..6 are "~ˇ^˘°˛",
    // so the Ctrl+Alt shortcuts of the editor must go. The buttons do the same.
    let paragraph = gpdoc_plugin_paragraph::paragraph().extend(|p| p.shortcuts().set().disable());
    let code_block = gpdoc_plugin_code_block::code_block().extend(|p| p.shortcuts().toggle().disable());
    let heading = gpdoc_plugin_heading::heading().extend(|p| for l in gpdoc_plugin_heading::Level::ALL { p.shortcuts().toggle(l).disable() });
    EditorConfig::builder()
        .plugin(paragraph).plugin(gpdoc_plugin_bold::bold()).plugin(gpdoc_plugin_italic::italic())
        .plugin(gpdoc_plugin_strike::strike()).plugin(gpdoc_plugin_inline_code::inline_code())
        .plugin(gpdoc_plugin_link::link(Default::default()).with_view(link_views))
        .plugin(heading.with_view(heading_view)).plugin(gpdoc_plugin_list_item::list_item().with_view(item_view))
        .plugin(gpdoc_plugin_bullet_list::bullet_list()).plugin(gpdoc_plugin_ordered_list::ordered_list())
        .plugin(gpdoc_plugin_list_keymap::list_keymap()).plugin(gpdoc_plugin_hard_break::hard_break())
        .plugin(gpdoc_plugin_blockquote::blockquote().with_view(quote_view)).plugin(code_block.with_view(code_view))
        .plugin(gpdoc_plugin_horizontal_rule::horizontal_rule())
        .plugin(own.with_view(views))
        .build().expect("set up the editor")
}

struct PlainPaste;
impl ViewBehavior for PlainPaste {
    fn paste(&self, view: &mut EditorView, item: &ClipboardItem, window: &mut Window, cx: &mut Context<EditorView>) -> bool {
        let Some(text) = item.text().filter(|t| !t.is_empty()) else { return false };
        match view.run(Insert(line_nodes(&text)), window, cx) { Ok(_) => true, Err(e) => { eprintln!("plain paste failed: {e}"); false } }
    }
}
fn line_nodes(text: &str) -> Vec<Value> {
    let out: Vec<Value> = text.split('\n').map(|l| l.trim_end_matches('\r')).map(|l| if l.is_empty() { json!({"type": "paragraph"}) } else { md::para(vec![json!({"type": "text", "text": l})]) }).collect();
    if out.is_empty() { vec![json!({"type": "paragraph"})] } else { out }
}
/// A box of many lines without any formatting. Each line is a paragraph.
pub fn open_plain(text: &str, cx: &mut App) -> Entity<EditorView> {
    let own: Plugin = Plugin::new("ownCommands", |p| { p.command::<Insert>(insert); });
    let paragraph = gpdoc_plugin_paragraph::paragraph().extend(|p| p.shortcuts().set().disable());
    let config = EditorConfig::builder().plugin(paragraph).plugin(own.with_view(|| [ViewPlugin::new("plainPaste", || PlainPaste)])).build().expect("set up the text box");
    let doc = json!({"type": "doc", "content": line_nodes(text)}).to_string();
    config.open(DocumentSource::Json(&doc), cx).expect("open the text box")
}
pub fn plain_text(view: &EditorView) -> String {
    let lines: Vec<String> = json_of(view)["content"].as_array().into_iter().flatten().map(|p| p["content"].as_array().into_iter().flatten().filter_map(|n| n["text"].as_str()).collect()).collect();
    lines.join("\n")
}

pub fn open(text: &str, cx: &mut App) -> Entity<EditorView> {
    let doc = json!({"type": "doc", "content": md::plain_nodes(text)}).to_string();
    config().open(DocumentSource::Json(&doc), cx).expect("open the editor")
}

/// The text for the server, and if fenced code was dropped.
pub fn markdown(view: &EditorView) -> (String, bool) {
    md::from_doc(&json_of(view))
}
pub fn json_of(view: &EditorView) -> Value {
    view.editor().document().to_json().ok().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or(Value::Null)
}
pub fn is_empty(view: &EditorView) -> bool {
    let doc = json_of(view);
    let c = doc["content"].as_array();
    c.is_none_or(|c| c.len() < 2 && c.first().is_none_or(|b| b["type"] == "paragraph" && b["content"].as_array().is_none_or(Vec::is_empty)))
}

pub fn insert_nodes(view: &mut EditorView, nodes: Vec<Value>, window: &mut Window, cx: &mut Context<EditorView>) {
    if let Err(e) = view.run(Insert(nodes), window, cx) { eprintln!("insert failed: {e}") }
}
pub fn set_text(view: &mut EditorView, text: &str, window: &mut Window, cx: &mut Context<EditorView>) {
    if let Err(e) = view.run(Replace(md::plain_nodes(text)), window, cx) { eprintln!("set text failed: {e}") }
}

/// What is on at the cursor. The toolbar lights these buttons.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Active { pub bold: bool, pub italic: bool, pub code: bool, pub link: Option<String>, pub list: bool, pub quote: bool, pub heading: u8 }

pub fn active(view: &EditorView) -> Active {
    let e = view.editor();
    let on = |k: &str| e.mark_active(k).unwrap_or(false);
    let mut a = Active { bold: on("bold"), italic: on("italic"), code: on("code"), ..Default::default() };
    let from = e.selection().bounds(e.document()).start;
    if let Ok(at) = e.document().resolve(from) {
        for d in 1..=at.depth() {
            let n = at.node(d);
            match n.kind.as_str() {
                "heading" => a.heading = n.attrs.get("level").and_then(Value::as_u64).unwrap_or(1) as u8,
                "bulletList" | "orderedList" => a.list = true,
                "blockquote" => a.quote = true,
                _ => {}
            }
        }
    }
    if on("link") {
        a.link = e.selection().inline_nodes(e.document()).find_map(|(_, n)| n.marks.iter().find(|m| m.kind == "link").and_then(|m| m.attrs.get("href")).and_then(|v| v.as_str().map(String::from))).or(Some(String::new()));
    }
    a
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool { Bold, Italic, Heading, List, Quote, Code }

pub fn tool(view: &mut EditorView, t: Tool, window: &mut Window, cx: &mut Context<EditorView>) {
    use gpdoc_plugin_heading::Level;
    let done = match t {
        Tool::Bold => view.run(gpdoc_plugin_bold::Toggle, window, cx),
        Tool::Italic => view.run(gpdoc_plugin_italic::Toggle, window, cx),
        Tool::Code => view.run(gpdoc_plugin_inline_code::Toggle, window, cx),
        Tool::List => view.run(gpdoc_plugin_bullet_list::Toggle, window, cx),
        Tool::Quote => view.run(gpdoc_plugin_blockquote::Toggle, window, cx),
        // h1 -> h2 -> h3 -> normal text, as in the page.
        Tool::Heading => match active(view).heading {
            0 => view.run(gpdoc_plugin_heading::Set(Level::H1), window, cx),
            1 => view.run(gpdoc_plugin_heading::Set(Level::H2), window, cx),
            2 => view.run(gpdoc_plugin_heading::Set(Level::H3), window, cx),
            n => view.run(gpdoc_plugin_heading::Toggle(Level::try_from(n).unwrap_or(Level::H3)), window, cx),
        },
    };
    if let Err(e) = done { eprintln!("{t:?} failed: {e}") }
}

/// An empty address removes the link.
pub fn set_link(view: &mut EditorView, url: &str, window: &mut Window, cx: &mut Context<EditorView>) {
    let caret = { let e = view.editor(); let r = e.selection().bounds(e.document()); r.start == r.end };
    let done = if url.is_empty() {
        view.run(gpdoc_plugin_link::Unset, window, cx)
    } else if caret && active(view).link.is_none() {
        // Nothing is selected: the address itself becomes the text.
        return insert_nodes(view, vec![md::para(vec![md::text_node(url, &md::Look { href: Some(url.into()), ..Default::default() }, false)])], window, cx);
    } else {
        view.run(gpdoc_plugin_link::Set(gpdoc_plugin_link::LinkAttrs::new(url)), window, cx)
    };
    if let Err(e) = done { eprintln!("link failed: {e}") }
}
