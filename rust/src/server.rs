//! Starts the Python server when nobody listens on the port. It stops with the window.
use std::{fs::File, net::{SocketAddr, TcpStream}, os::windows::{io::AsRawHandle, process::CommandExt}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{Mutex, atomic::{AtomicBool, Ordering::SeqCst}}, time::Duration};
use windows_sys::Win32::System::{JobObjects::*, Threading::CREATE_NO_WINDOW};

/// The folder with `app.py`, and how its server starts.
pub struct Home {
    root: PathBuf,
    /// The Chrome extension knows only 7860. The folder with `dev-server.bat` has 7861, so it can work beside the real one.
    pub port: u16,
    /// None: `dev-server.bat` knows the Python.
    python: Option<PathBuf>,
}

/// The server that this window started.
static CHILD: Mutex<Option<Child>> = Mutex::new(None);
/// The server on the port answered, and it is from our folder.
static OURS: AtomicBool = AtomicBool::new(false);

/// The server answered: is it from our folder? When our own one ended before the question, the user started this one.
pub fn set_ours(yes: bool, ended: bool) {
    if yes && ended { *CHILD.lock().unwrap() = None }
    OURS.store(yes, SeqCst)
}
/// None: this window started no server. Some(false): it ended.
pub fn alive() -> Option<bool> { CHILD.lock().unwrap().as_mut().map(|c| matches!(c.try_wait(), Ok(None))) }
/// May we send something? When our server ended, another copy of the app can have the port a moment later.
pub fn ours() -> bool { OURS.load(SeqCst) && alive() != Some(false) }

pub fn home() -> Option<Home> { std::env::current_exe().ok()?.ancestors().find_map(home_in) }
fn home_in(dir: &Path) -> Option<Home> {
    if !dir.join("app.py").is_file() { return None }
    let root = dir.to_path_buf();
    if dir.join("dev-server.bat").is_file() { return Some(Home { root, port: 7861, python: None }) }
    // The installed program has its own Python. A clone of the project has a .venv.
    let (own, venv) = (dir.join(r"runtime\python.exe"), dir.join(r".venv\Scripts\python.exe"));
    Some(Home { root, port: 7860, python: Some(if own.is_file() { own } else { venv }) })
}

pub fn log_file() -> PathBuf { std::env::temp_dir().join("supertonic-window-server.log") }

/// The server on our port is from another folder, for example the old app. Its settings are not ours.
pub fn foreign(port: u16, root: &str) -> bool { home().is_some_and(|h| (h.python.is_some() || h.port == port) && !same(&h.root, Path::new(root))) }
fn same(a: &Path, b: &Path) -> bool { matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b) }

/// None: a server is there already, or this port is not ours to serve.
pub fn start(port: u16) -> Option<Result<(), String>> {
    if TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(300)).is_ok() { return None }
    let Some(h) = home() else { return Some(Err("The file app.py is not in a folder above this program.".into())) };
    (h.python.is_some() || port == h.port).then(|| run(&h, port).map(|c| *CHILD.lock().unwrap() = Some(c)))
}

fn run(h: &Home, port: u16) -> Result<Child, String> {
    let log = File::create(log_file()).map_err(|e| e.to_string())?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let mut c = match &h.python {
        Some(p) if !p.is_file() => return Err(format!("Python is missing: {}", p.display())),
        Some(p) => { let mut c = Command::new(p); c.arg("app.py"); c }
        None => { let mut c = Command::new("cmd"); c.arg("/c").arg(h.root.join("dev-server.bat")); c }
    };
    c.current_dir(&h.root).env("SUPERTONIC_PORT", port.to_string()).env("PYTHONIOENCODING", "utf-8:replace");
    // The window has the hotkeys, the Ctrl+Tab and the reading card itself.
    for k in ["SUPERTONIC_NO_CLIPBOARD", "SUPERTONIC_HOTKEYS_EXTERNAL", "SUPERTONIC_NO_TABHOOK", "SUPERTONIC_NO_OVERLAY"] { c.env(k, "1"); }
    // The installed program brings the files that find the ends of sentences.
    let nltk = h.root.join("nltk_data");
    if nltk.is_dir() { c.env("NLTK_DATA", nltk); }
    let child = c.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stdout(log).stderr(err).spawn().map_err(|e| e.to_string())?;
    // All programs of a job end when its last handle closes. Windows closes ours when this program ends, also after a crash.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, size_of_val(&info) as u32);
        AssignProcessToJobObject(job, child.as_raw_handle() as _);
    }
    Ok(child)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_server_of_each_kind_of_folder() {
        let d = std::env::temp_dir().join(format!("supertonic-home-{}", std::process::id()));
        let put = |f: &str| { let f = d.join(f); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, "").unwrap() };
        put("readme");
        assert!(home_in(&d).is_none());
        put("app.py");
        let h = home_in(&d).unwrap();
        assert_eq!((h.port, h.python), (7860, Some(d.join(r".venv\Scripts\python.exe"))));
        put("runtime/python.exe");
        assert_eq!(home_in(&d).unwrap().python, Some(d.join(r"runtime\python.exe")));
        put("dev-server.bat");
        let h = home_in(&d).unwrap();
        assert_eq!((h.port, h.python), (7861, None));
        assert!(same(&d, &d.join("runtime").join("..")) && !same(&d, &d.join("runtime")) && !same(&d, Path::new("")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
