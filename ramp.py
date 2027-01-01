"""Ease into fast speech: the first seconds of a read start slower.

Why this exists
---------------
A listener who normally runs at 2x still needs a moment at the *start* of
each read before the words land. That is speaking-rate normalisation, and it
is fast — Dupoux & Green (1997) found listeners adapt to speech compressed to
45% of its length within about ten sentences from cold, and later work put
most of the gain inside the very first block of exposure. A reader who is
already habituated to 2x is not learning the rate, only re-entering it, so
the need is seconds, not sentences.

So the ramp is short and front-loaded: it opens at `threshold` and reaches the
target speed after `seconds` of *audio heard*, on an ease-out curve. Ease-out,
not linear, because the listener's catch-up is fastest at the start too —
half way through the ramp you are already three quarters of the way to full
speed, so only the opening is clearly slow and the rest is nearly the speed
you asked for. A rate that keeps changing is itself a disturbance; this shape
spends as little time as possible changing.

The clock is **audio seconds already heard**, not wall-clock. Synthesis runs
ahead of the ear, so wall-clock would have the ramp finish before the first
sentence was even spoken.

One curve, two ways to ride it
------------------------------
The window has the same curve in Rust.

| Lane | How it rides the ramp |
|---|---|
| the window | baked into the samples by `rust/src/stretch.rs` (WSOLA) |
| `jobs.py` | never — a job is a file to keep, and a baked-in ramp cannot be turned off later |

The window does **not** ask the server for a slower clip: the speed could then
only change at a sentence boundary, a jump you can hear. The server still does it
for anyone who sends `ramp_position`. The 0.05 default step is for that: the audio
cache keys on speed, so 1.7314x would miss the entry the same read made last time.

"""

from __future__ import annotations

#: The audio cache keys on speed, and the Speed slider steps by 0.05. Quantise
#: the ramp to the same step so reading the same text twice HITS the cache
#: instead of synthesizing a near-identical clip at 1.7314x.
RAMP_STEP = 0.05

#: Guard rails shared by the settings model and the tests.
RAMP_THRESHOLD_MIN, RAMP_THRESHOLD_MAX = 1.0, 3.0
RAMP_SECONDS_MIN, RAMP_SECONDS_MAX = 1.0, 30.0

#: Defaults. 1.3x is where the user first notices the need to catch up, and
#: 8 seconds is roughly two to three sentences — the re-entry window above,
#: not the ten-sentence cold-adaptation window, which would be far too long
#: to sit through on every single read.
RAMP_THRESHOLD_DEFAULT = 1.3
RAMP_SECONDS_DEFAULT = 8.0


def speed_at(target: float, elapsed: float,
             threshold: float = RAMP_THRESHOLD_DEFAULT,
             seconds: float = RAMP_SECONDS_DEFAULT,
             step: float = RAMP_STEP) -> float:
    """The speed to synthesize with after `elapsed` seconds of audio heard.

    Returns `target` unchanged whenever the ramp has nothing to do: the target
    is at or below `threshold`, the ramp length is zero, or the ramp is over.
    Never returns a speed outside `[threshold, target]`, so a ramp can only
    ever make the opening *slower* than asked — never faster, and never slower
    than the threshold the user set.

    `step` quantises the answer. A lane that makes audio wants the default,
    because the audio cache keys on speed. The browser passes 0: it rides the
    ramp on `playbackRate`, where nothing is cached and a continuous curve
    costs nothing.
    """
    target = float(target)
    threshold = float(threshold)
    seconds = float(seconds)

    if target <= threshold or seconds <= 0.0:
        return target

    t = max(0.0, float(elapsed)) / seconds
    if t >= 1.0:
        return target

    # Ease-out quadratic: fast early, flat late. t=0.5 is already 0.75 of the
    # way to target, so the listener spends most of the ramp near full speed.
    eased = 1.0 - (1.0 - t) ** 2
    speed = threshold + (target - threshold) * eased

    # Quantise, then clamp into the band. `step <= 0` means "do not quantise".
    if step > 0:
        speed = int(speed / step) * step
        if speed < threshold:
            speed = threshold
    return round(min(speed, target), 6)
