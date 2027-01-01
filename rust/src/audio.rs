//! Sound output with waveOut on its own thread, and the clock for the word mark.
use crate::stretch::{Ramp, stretch, unwarp};
use std::{path::PathBuf, sync::{Arc, Mutex, mpsc}, time::{Duration, Instant}};
use windows_sys::Win32::Media::{Audio::*, MMTIME, MMTIME_0, TIME_SAMPLES};

pub enum Cmd {
    /// `id` comes back in `Status`. `heard` is what this read has played before the clip.
    Play { id: u64, path: PathBuf, ramp: Option<Ramp>, heard: f64 },
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Default, Debug)]
pub struct Status {
    pub id: u64,
    /// Place in the clip as the server made it, in seconds. Word times use this clock.
    pub media: f64,
    /// Seconds of sound that came out for this clip.
    pub heard: f64,
    pub length: f64,
    pub ended: bool,
    pub error: Option<String>,
}

pub struct Audio {
    tx: mpsc::Sender<Cmd>,
    status: Arc<Mutex<Status>>,
}

impl Audio {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        std::thread::Builder::new().name("audio".into()).spawn(move || run(rx, shared)).expect("start the audio thread");
        Self { tx, status }
    }
    pub fn send(&self, cmd: Cmd) { let _ = self.tx.send(cmd); }
    pub fn status(&self) -> Status { self.status.lock().unwrap().clone() }
}

/// 16-bit mono samples and the sample rate of a WAV file.
pub fn read_wav(b: &[u8]) -> Result<(Vec<i16>, u32), String> {
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" { return Err("not a WAV file".into()) }
    let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let (mut at, mut fmt) = (12, None);
    while at + 8 <= b.len() {
        let size = u32_at(at + 4) as usize;
        let body = at + 8;
        match &b[at..at + 4] {
            b"fmt " if body + 16 <= b.len() => fmt = Some((u16_at(body + 2) as usize, u32_at(body + 4), u16_at(body + 14))),
            b"data" => {
                let (channels, rate, bits) = fmt.ok_or("WAV without a format")?;
                if bits != 16 || channels == 0 { return Err(format!("WAV with {bits} bits is not supported")) }
                let data = &b[body..body.saturating_add(size).min(b.len())];
                let all: Vec<i16> = data.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
                let mono = if channels == 1 { all } else {
                    all.chunks_exact(channels).map(|f| (f.iter().map(|v| *v as i32).sum::<i32>() / channels as i32) as i16).collect()
                };
                return Ok((mono, rate));
            }
            _ => {}
        }
        at = body.saturating_add(size + (size & 1));
    }
    Err("WAV without sound".into())
}

struct Playing { id: u64, rate: u32, samples: usize, input: usize, map: Vec<(f64, f64)>, pcm: Vec<i16>, head: Box<WAVEHDR> }

struct Device { h: HWAVEOUT, rate: u32 }

fn open(rate: u32) -> Result<Device, String> {
    let f = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
    let mut h: HWAVEOUT = std::ptr::null_mut();
    match unsafe { waveOutOpen(&mut h, WAVE_MAPPER, &f, 0, 0, CALLBACK_NULL) } {
        0 => Ok(Device { h, rate }),
        e => Err(format!("Windows cannot open the speaker (error {e}).")),
    }
}

const HEAD: u32 = size_of::<WAVEHDR>() as u32;

fn drop_clip(dev: &Option<Device>, cur: &mut Option<Playing>) {
    if let (Some(d), Some(mut p)) = (dev, cur.take()) {
        unsafe { waveOutReset(d.h); waveOutUnprepareHeader(d.h, &mut *p.head, HEAD); }
    }
}

fn start(dev: &mut Option<Device>, id: u64, path: PathBuf, ramp: Option<Ramp>, heard: f64) -> Result<Playing, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("The sound file is gone ({e})."))?;
    let (mut pcm, rate) = read_wav(&bytes)?;
    drop(bytes);
    let input = pcm.len();
    let mut map = vec![];
    if let Some(r) = ramp.filter(|r| r.rate(heard) < 1.) {
        let x: Vec<f32> = pcm.iter().map(|v| *v as f32 / 32768.).collect();
        let (y, m) = stretch(&x, rate, |t| r.rate(heard + t));
        pcm = y.iter().map(|v| (v * 32768.).clamp(-32768., 32767.) as i16).collect();
        map = m;
    }
    // The self-check runs with little sound, so it does not disturb.
    if let Some(v) = std::env::var("SUPERTONIC_VOLUME").ok().and_then(|v| v.parse::<f32>().ok()) { pcm.iter_mut().for_each(|s| *s = (*s as f32 * v) as i16) }
    // A speaker can go away (headphones out), so a failed write opens the device again once.
    for attempt in 0..2 {
        if dev.as_ref().is_none_or(|d| d.rate != rate) {
            if let Some(d) = dev.take() { unsafe { waveOutClose(d.h) }; }
            *dev = Some(open(rate)?);
        }
        let h = dev.as_ref().unwrap().h;
        let mut head: Box<WAVEHDR> = Box::new(unsafe { std::mem::zeroed() });
        head.lpData = pcm.as_mut_ptr().cast();
        head.dwBufferLength = (pcm.len() * 2) as u32;
        let e = unsafe {
            waveOutRestart(h);
            match waveOutPrepareHeader(h, &mut *head, HEAD) { 0 => waveOutWrite(h, &mut *head, HEAD), e => e }
        };
        if e == 0 { return Ok(Playing { id, rate, samples: pcm.len(), input, map, pcm, head }) }
        if let Some(d) = dev.take() { unsafe { waveOutReset(d.h); waveOutClose(d.h) }; }
        if attempt == 1 { return Err(format!("Windows cannot play the sound (error {e}).")) }
    }
    unreachable!()
}

fn position(d: &Device) -> Option<u32> {
    let mut t = MMTIME { wType: TIME_SAMPLES, u: MMTIME_0 { sample: 0 } };
    let ok = unsafe { waveOutGetPosition(d.h, &mut t, size_of::<MMTIME>() as u32) } == 0 && t.wType == TIME_SAMPLES;
    ok.then(|| unsafe { t.u.sample })
}

fn run(rx: mpsc::Receiver<Cmd>, shared: Arc<Mutex<Status>>) {
    let (mut dev, mut cur): (Option<Device>, Option<Playing>) = (None, None);
    let mut paused = false;
    // Where the sound was, and since when it is there.
    let mut still = (0, Instant::now());
    loop {
        // Look at the clock every 5 ms while a clip plays, else sleep until the next command.
        let cmd = if cur.is_some() && !paused {
            match rx.recv_timeout(Duration::from_millis(5)) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => break,
            }
        } else {
            match rx.recv() { Ok(c) => Some(c), Err(_) => break }
        };
        if cmd.is_some() { still.1 = Instant::now() }
        match cmd {
            Some(Cmd::Play { id, path, ramp, heard }) => {
                drop_clip(&dev, &mut cur);
                paused = false;
                let got = start(&mut dev, id, path, ramp, heard);
                let mut s = shared.lock().unwrap();
                *s = Status { id, ..Default::default() };
                match got {
                    Ok(p) => { s.length = p.samples as f64 / p.rate as f64; cur = Some(p) }
                    Err(e) => s.error = Some(e),
                }
            }
            Some(Cmd::Pause) => if let (Some(d), Some(_)) = (&dev, &cur) { unsafe { waveOutPause(d.h) }; paused = true },
            Some(Cmd::Resume) => if let Some(d) = &dev { unsafe { waveOutRestart(d.h) }; paused = false },
            Some(Cmd::Stop) => { drop_clip(&dev, &mut cur); paused = false }
            None => {}
        }
        let (Some(d), Some(p)) = (&dev, &cur) else { continue };
        debug_assert_eq!(p.pcm.len(), p.samples);
        let done = unsafe { std::ptr::read_volatile(std::ptr::addr_of!(p.head.dwFlags)) } & WHDR_DONE != 0;
        let at = if done { p.samples } else { position(d).unwrap_or(0).min(p.samples as u32) as usize };
        if at != still.0 || paused { still = (at, Instant::now()) }
        let dead = !done && still.1.elapsed() > Duration::from_secs(4);
        let mut s = shared.lock().unwrap();
        s.id = p.id;
        s.heard = at as f64 / p.rate as f64;
        s.media = if p.map.is_empty() { at as f64 } else { unwarp(&p.map, at as f64).min(p.input as f64) } / p.rate as f64;
        s.ended = done;
        if dead { s.error = Some("The speaker stopped. Press Play to try again.".into()) }
        drop(s);
        if done || dead { drop_clip(&dev, &mut cur) }
        if dead && let Some(d) = dev.take() { unsafe { waveOutClose(d.h) }; }
    }
    drop_clip(&dev, &mut cur);
    if let Some(d) = dev { unsafe { waveOutClose(d.h) }; }
}

/// All sentences in one WAV, with the pauses between them (`joinWav` in the old web page).
pub fn join_wavs(paths: &[(PathBuf, f64)], gap: f64) -> Result<Vec<u8>, String> {
    let (mut all, mut rate) = (Vec::<i16>::new(), 0);
    let mut pause = 0.;
    for (i, (path, after)) in paths.iter().enumerate() {
        let (pcm, r) = read_wav(&std::fs::read(path).map_err(|e| e.to_string())?)?;
        if i == 0 { rate = r }
        // Two engines can mix in one read. Bring a clip to the rate of the first one.
        let pcm = if r == rate { pcm } else {
            let n = (pcm.len() as u64 * rate as u64 / r as u64) as usize;
            (0..n).map(|k| {
                let p = k as f64 * r as f64 / rate as f64;
                let (a, b) = (pcm[p as usize] as f64, pcm[(p as usize + 1).min(pcm.len() - 1)] as f64);
                (a + (b - a) * p.fract()) as i16
            }).collect()
        };
        if i > 0 { all.resize(all.len() + (gap * pause * rate as f64).round() as usize, 0) }
        all.extend(pcm);
        pause = *after;
    }
    let size = all.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + size as usize);
    out.extend(b"RIFF"); out.extend((36 + size).to_le_bytes()); out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes()); out.extend(1u16.to_le_bytes()); out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes()); out.extend((rate * 2).to_le_bytes()); out.extend(2u16.to_le_bytes()); out.extend(16u16.to_le_bytes());
    out.extend(b"data"); out.extend(size.to_le_bytes());
    for v in all { out.extend(v.to_le_bytes()) }
    Ok(out)
}
