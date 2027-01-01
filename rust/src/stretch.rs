//! WSOLA time-stretch for the slow start of a read ("ramp"). A port of stretch.py:
//! the speed changes, the pitch stays.
const FRAME: usize = 1024;
const HOP: usize = FRAME / 2;
const SEARCH: usize = 192;

/// Speed goes from `threshold` to `target` in `seconds` of heard sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ramp {
    pub target: f64,
    pub threshold: f64,
    pub seconds: f64,
}

impl Ramp {
    /// Play rate after `heard` seconds. The clip is already made at `target` speed.
    pub fn rate(&self, heard: f64) -> f64 {
        let t = heard.max(0.) / self.seconds;
        if !(self.target > self.threshold) || !(self.seconds > 0.) || t >= 1. {
            return 1.;
        }
        let eased = 1. - (1. - t) * (1. - t);
        let rate = (self.threshold + (self.target - self.threshold) * eased) / self.target;
        if rate >= 0.999 { 1. } else { rate.max(0.25) }
    }
}

/// Returns the new sound and pairs `(input sample, output sample)` for the word clock.
/// `rate_at` gets seconds of output. From the first rate of 1 on, the rest is copied as it is.
pub fn stretch(src: &[f32], sr: u32, rate_at: impl Fn(f64) -> f64) -> (Vec<f32>, Vec<(f64, f64)>) {
    if rate_at(0.) >= 1. {
        return (src.to_vec(), vec![]);
    }
    let mut x = src.to_vec();
    x.resize(src.len() + FRAME + SEARCH + HOP * 4, 0.);
    let win: Vec<f32> = (0..FRAME)
        .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (FRAME - 1) as f64).cos()) as f32)
        .collect();
    let mut sumsq = Vec::with_capacity(x.len() + 1);
    sumsq.push(0f64);
    for v in &x {
        sumsq.push(sumsq.last().unwrap() + (*v as f64).powi(2));
    }
    let (mut out, mut norm, mut map) = (vec![0f32; FRAME], vec![0f32; FRAME], vec![]);
    let (mut ana, mut ideal, mut syn) = (0usize, 0f64, 0usize);
    let mut copied = false;
    while ana + FRAME + SEARCH < x.len() && ideal < src.len() as f64 {
        out.resize(syn + FRAME, 0.);
        norm.resize(syn + FRAME, 0.);
        map.push((ideal, syn as f64));
        for i in 0..FRAME {
            out[syn + i] += x[ana + i] * win[i];
            norm[syn + i] += win[i];
        }
        syn += HOP;
        let rate = rate_at(syn as f64 / sr as f64);
        if rate >= 1. {
            // Full speed: what follows this frame is the clip itself.
            let from = (ana + HOP).min(src.len());
            for v in &mut out[..syn] { *v = finite(*v) }
            divide(&mut out[..syn], &norm);
            out.truncate(syn);
            map.push((from as f64, syn as f64));
            out.extend_from_slice(&src[from..]);
            map.push((src.len() as f64, out.len() as f64));
            copied = true;
            break;
        }
        ideal += HOP as f64 * rate;
        let target = ideal.round() as usize;
        let (lo, hi) = (target.saturating_sub(SEARCH), (x.len() - FRAME).min(target + SEARCH));
        if hi <= lo || ana + HOP + FRAME > x.len() {
            ana = target;
            continue;
        }
        let want = &x[ana + HOP..ana + HOP + FRAME];
        let mut best = (f64::MIN, lo);
        for at in lo..=hi {
            let dot = dot(&x[at..at + FRAME], want) as f64;
            let energy = (sumsq[at + FRAME] - sumsq[at]).max(0.).sqrt() + 1e-9;
            if dot / energy > best.0 { best = (dot / energy, at) }
        }
        ana = best.1;
    }
    if !copied {
        divide(&mut out, &norm);
        // The clip ends where the input ended, not where the padding ended.
        let end = warp(&map, src.len() as f64, |p| p).min(out.len() as f64) as usize;
        out.truncate(end.max(syn.min(out.len())));
        map.push((src.len() as f64, out.len() as f64));
    }
    (out, map)
}

fn finite(v: f32) -> f32 { if v.is_finite() { v } else { 0. } }
fn divide(out: &mut [f32], norm: &[f32]) {
    for (o, n) in out.iter_mut().zip(norm) { if *n > 1e-6 { *o /= n } }
}
fn dot(a: &[f32], b: &[f32]) -> f32 {
    // Eight lanes, so the compiler can use SIMD.
    let mut s = [0f32; 8];
    for (a, b) in a.chunks_exact(8).zip(b.chunks_exact(8)) { for i in 0..8 { s[i] += a[i] * b[i] } }
    s.iter().sum()
}

/// Straight-line lookup in the pairs. `flip` swaps a pair for the other direction.
pub fn warp(map: &[(f64, f64)], v: f64, flip: impl Fn((f64, f64)) -> (f64, f64)) -> f64 {
    if map.is_empty() { return v }
    let i = map.partition_point(|p| flip(*p).0 <= v);
    if i == 0 { return flip(map[0]).1 }
    let a = flip(map[i - 1]);
    let Some(b) = map.get(i).map(|p| flip(*p)) else { return a.1 + (v - a.0) };
    a.1 + (b.1 - a.1) * (v - a.0) / (b.0 - a.0).max(1e-9)
}

/// Output sample -> input sample.
pub fn unwarp(map: &[(f64, f64)], v: f64) -> f64 { warp(map, v, |(a, b)| (b, a)) }

#[cfg(test)]
mod tests {
    use super::*;
    const SR: u32 = 44100;
    fn tone(secs: f64) -> Vec<f32> {
        (0..(secs * SR as f64) as usize).map(|i| (i as f64 * 220. * std::f64::consts::TAU / SR as f64).sin() as f32 * 0.5).collect()
    }
    fn crossings(x: &[f32]) -> f64 { x.windows(2).filter(|w| w[0] < 0. && w[1] >= 0.).count() as f64 / (x.len() as f64 / SR as f64) }

    #[test]
    fn ramp_follows_the_page() {
        let r = Ramp { target: 2.6, threshold: 1.3, seconds: 4. };
        assert_eq!(r.rate(0.), 0.5);
        assert!((r.rate(2.) - (1.3 + 1.3 * 0.75) / 2.6).abs() < 1e-9);
        assert_eq!(r.rate(4.), 1.);
        assert_eq!(Ramp { target: 1.2, ..r }.rate(0.), 1.);
    }
    #[test]
    fn half_speed_doubles_the_time_and_keeps_the_pitch() {
        let x = tone(1.);
        let (y, map) = stretch(&x, SR, |_| 0.5);
        assert!((y.len() as f64 / x.len() as f64 - 2.).abs() < 0.03, "{}", y.len() as f64 / x.len() as f64);
        assert!((crossings(&y) - 220.).abs() < 4., "{}", crossings(&y));
        assert!((unwarp(&map, y.len() as f64 / 2.) - x.len() as f64 / 2.).abs() < 600.);
    }
    #[test]
    fn the_rest_is_a_copy_after_the_ramp() {
        let x = tone(3.);
        let r = Ramp { target: 2., threshold: 1.3, seconds: 1. };
        let (y, map) = stretch(&x, SR, |t| r.rate(t));
        assert_eq!(y[y.len() - 20000..], x[x.len() - 20000..]);
        assert!((unwarp(&map, y.len() as f64) - x.len() as f64).abs() < 2.);
        assert!(y.iter().all(|v| v.abs() < 0.6));
        let jump = y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
        assert!(jump < 0.03, "click in the sound: {jump}");
    }
}
