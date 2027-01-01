//! Calls to the Python server. All calls block: run them on a background thread.
use serde_json::Value;
use std::time::Duration;

/// Every "no answer" error starts with this.
pub const AWAY: &str = "The server at ";
/// The first question to each server: which folder is it from? Only this one goes out before we know.
pub const WHO: &str = "/api/config";

#[derive(Clone)]
pub struct Api {
    base: String,
    agent: ureq::Agent,
}

/// One spoken sentence, as `/api/speak` returns it.
pub struct Clip {
    pub wav: Vec<u8>,
    pub backend: String,
    pub lang: String,
    pub synth: f64,
    pub audio: f64,
    pub speed: f64,
}

impl Api {
    pub fn new(port: u16) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(5)))
            // A long summary on a slow PC takes minutes. Without an end, a server that hangs blocks the hotkeys for good.
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .into();
        Self { base: format!("http://127.0.0.1:{port}"), agent }
    }

    /// For a call that waits long for its answer, or that must not wait long.
    pub fn patient(port: u16, seconds: u64) -> Self {
        let agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(5))).timeout_global(Some(Duration::from_secs(seconds))).build().into();
        Self { agent, ..Self::new(port) }
    }
    /// Null when the server has nothing to say (204).
    pub fn maybe(&self, path: &str) -> Result<Value, String> {
        let mut res = self.send("GET", path, None)?;
        if res.status() == 204 { Ok(Value::Null) } else { res.body_mut().read_json().map_err(|e| e.to_string()) }
    }

    fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<ureq::http::Response<ureq::Body>, String> {
        if path != WHO { self.gate()? }
        let url = format!("{}{path}", self.base);
        let res = match (method, body) {
            ("GET", _) => self.agent.get(&url).call(),
            ("DELETE", _) => self.agent.delete(&url).call(),
            ("PATCH", Some(b)) => self.agent.patch(&url).send_json(b),
            // The first read waits for the voice model (400 MB).
            (_, Some(b)) if path.starts_with("/api/speak") || path == "/api/segments" => self.agent.post(&url).config().timeout_global(Some(Duration::from_secs(3600))).build().send_json(b),
            (_, Some(b)) => self.agent.post(&url).send_json(b),
            _ => self.agent.post(&url).send_empty(),
        };
        self.check(res)
    }

    /// Settings and texts must not go to another copy of the app on the same port.
    fn gate(&self) -> Result<(), String> { if crate::server::ours() { Ok(()) } else { Err(format!("{AWAY}{} is not ready.", self.base)) } }

    fn check(&self, res: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<ureq::http::Response<ureq::Body>, String> {
        let mut res = res.map_err(|e| { eprintln!("{e}"); format!("{AWAY}{} does not answer.", self.base) })?;
        if res.status().is_success() {
            return Ok(res);
        }
        let code = res.status().as_u16();
        Err(error_text(code, res.body_mut().read_json().unwrap_or(Value::Null)))
    }

    pub fn json(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        self.send(method, path, body)?.body_mut().with_config().limit(64 << 20).read_json().map_err(|e| e.to_string())
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        self.json("GET", path, None)
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.json("POST", path, Some(body))
    }

    /// Write an answer to a file. A broken download leaves no half file under the real name.
    pub fn save(&self, path: &str, to: &std::path::Path) -> Result<(), String> {
        let mut res = self.send("GET", path, None)?;
        let mut half = to.as_os_str().to_owned();
        half.push(".part");
        let mut write = || { let mut f = std::fs::File::create(&half)?; std::io::copy(&mut res.body_mut().as_reader(), &mut f)?; drop(f); std::fs::rename(&half, to) };
        write().map_err(|e| { std::fs::remove_file(&half).ok(); e.to_string() })
    }

    /// Send a form with a file. The bytes of the file go out as they are, because the server also reads old Windows files (cp1250).
    pub fn form(&self, path: &str, fields: &[(&str, &str)], file: Option<(&str, &[u8])>) -> Result<Value, String> {
        self.gate()?;
        let (mark, body) = form_body(fields, file);
        let res = self.agent.post(format!("{}{path}", self.base)).header("Content-Type", format!("multipart/form-data; boundary={mark}")).send(&body[..]);
        self.check(res)?.body_mut().with_config().limit(64 << 20).read_json().map_err(|e| e.to_string())
    }

    pub fn speak(&self, body: &Value) -> Result<Clip, String> {
        let mut res = self.send("POST", "/api/speak?bypass_respelling=1", Some(body))?;
        let head = |k: &str| res.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let num = |k: &str| head(k).parse().unwrap_or(0.);
        let (backend, lang) = (head("X-Backend"), head("X-Detected-Lang"));
        let (synth, audio, speed) = (num("X-Synth-Seconds"), num("X-Audio-Seconds"), num("X-Speed-Applied"));
        let wav = res.body_mut().with_config().limit(256 << 20).read_to_vec().map_err(|e| e.to_string())?;
        Ok(Clip { wav, backend, lang, synth, audio, speed })
    }
}

fn form_body(fields: &[(&str, &str)], file: Option<(&str, &[u8])>) -> (String, Vec<u8>) {
    let inside = |mark: &str| fields.iter().any(|f| f.1.contains(mark)) || file.is_some_and(|f| f.1.windows(mark.len()).any(|w| w == mark.as_bytes()));
    let mark = (0..).map(|n| format!("----supertonic{n:016}")).find(|m| !inside(m)).unwrap();
    let mut out = vec![];
    for (k, v) in fields { out.extend(format!("--{mark}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").bytes()) }
    if let Some((name, bytes)) = file {
        // The Python server undoes exactly these two marks.
        let name = name.replace('\\', "\\\\").replace('"', "\\\"").replace(['\r', '\n'], " ");
        out.extend(format!("--{mark}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").bytes());
        out.extend(bytes);
        out.extend(b"\r\n");
    }
    out.extend(format!("--{mark}--\r\n").bytes());
    (mark, out)
}

/// The same rule as `apiErr` in the old web page.
fn error_text(code: u16, body: Value) -> String {
    match &body["detail"] {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Array(a) if !a.is_empty() => {
            a.iter().map(|d| d["msg"].as_str().or(d["type"].as_str()).unwrap_or("")).collect::<Vec<_>>().join("; ")
        }
        _ => format!("HTTP {code}"),
    }
}

#[cfg(test)]
mod tests {
    use super::form_body;
    #[test]
    fn a_file_with_the_mark_inside_gets_another_mark() {
        let bad = b"x ----supertonic0000000000000000 \xe8\r\n";
        let (mark, body) = form_body(&[("name", "Čaj")], Some(("a\"b.txt", bad)));
        assert_eq!(mark, "----supertonic0000000000000001");
        assert!(body.windows(bad.len()).any(|w| w == bad));
        assert!(body.windows(8).any(|w| w == b"a\\\"b.txt"));
        assert!(body.ends_with(format!("\r\n--{mark}--\r\n").as_bytes()));
    }
}
