//! Pick a file, save a file, and play one sound outside of the reader.
use crate::{api::Api, audio::{Audio, Cmd}, win::Win};
use gpui::{Context, PathPromptOptions, Task};
use std::{path::{Path, PathBuf}, time::Duration};

#[derive(Default)]
pub struct Ear {
    audio: Option<Audio>,
    /// Name of the sound that loads or plays now.
    pub now: Option<String>,
    n: u64,
    clock: Option<Task<()>>,
}

pub fn file_name(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }

impl Win {
    /// Ask for a file to open. The self-check gives the answer in `pick`, because it cannot use the Windows dialog.
    pub fn open_file(&mut self, title: &str, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static) {
        if let Some(p) = self.pick.take() { return then(self, p, cx) }
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(title.to_string().into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(p))) = ask.await else { return };
            let Some(p) = p.into_iter().next() else { return };
            this.update(cx, |w, cx| then(w, p, cx)).ok();
        }).detach();
    }
    /// Ask where to save, then get the bytes and write them.
    pub fn save_file(&mut self, name: &str, cx: &mut Context<Self>, work: impl FnOnce(&Api, &Path) -> Result<(), String> + Send + 'static) {
        let (api, pick) = (self.api.clone(), self.pick.take());
        let home = std::env::var("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads")).unwrap_or_default();
        let ask = pick.is_none().then(|| cx.prompt_for_new_path(&home, Some(name)));
        cx.spawn(async move |this, cx| {
            let to = match (pick, ask) { (Some(p), _) => p, (_, Some(ask)) => { let Ok(Ok(Some(p))) = ask.await else { return }; p } _ => return };
            let name = to.display().to_string();
            let done = cx.background_executor().spawn(async move { work(&api, &to) }).await;
            this.update(cx, |w, cx| w.tell(match done { Ok(()) => format!("Saved: {name}"), Err(e) => format!("The file is not saved: {e}") }, cx)).ok();
        }).detach();
    }

    /// Play a sound of the server. The same name again stops it. The reader pauses.
    pub fn hear(&mut self, name: String, cx: &mut Context<Self>, work: impl FnOnce(&Api) -> Result<Vec<u8>, String> + Send + 'static) {
        let again = self.ear.now.as_ref() == Some(&name);
        self.hush(cx);
        if again { return }
        if self.read.as_ref().is_some_and(|r| r.playing) { self.toggle(cx) }
        self.ear.n += 1;
        let n = self.ear.n;
        self.ear.now = Some(name);
        self.call(cx, work, move |w, r, cx| {
            if w.ear.n != n || w.ear.now.is_none() { return }
            let path = std::env::temp_dir().join(format!("supertonic-window-{}.wav", std::process::id()));
            if let Err(e) = r.and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string())) { w.ear.now = None; return w.tell(format!("The sound cannot play: {e}"), cx) }
            w.ear.audio.get_or_insert_with(Audio::new).send(Cmd::Play { id: n, path: path.clone(), ramp: None, heard: 0. });
            w.ear.clock = Some(cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let go_on = this.update(cx, |w, cx| {
                    let st = w.ear.audio.as_ref().map(Audio::status).unwrap_or_default();
                    if st.id != n || !(st.ended || st.error.is_some()) { return true }
                    if let Some(e) = st.error { w.tell(e, cx) }
                    w.ear.now = None;
                    std::fs::remove_file(&path).ok();
                    cx.notify();
                    false
                });
                if !matches!(go_on, Ok(true)) { break }
            }));
        });
        cx.notify();
    }
    pub fn hush(&mut self, cx: &mut Context<Self>) {
        self.ear.clock = None;
        if self.ear.now.take().is_some() && let Some(a) = &self.ear.audio { a.send(Cmd::Stop) }
        cx.notify();
    }
}
