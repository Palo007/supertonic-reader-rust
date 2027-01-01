# Supertonic window in Rust (phases 1 to 3: six tabs, tray, hotkeys, reading card)

A native window (GPUI 0.3.0, gpdoc 0.4.0). The Python server does all text and speech work. This program only draws, plays and asks.

## Start

    target\release\supertonic-window.exe

The window looks for `app.py` in the folders above it. That folder gives the Python and the port:

| The folder has | Python | Port |
|---|---|---|
| `runtime\python.exe` (the installed program) | this one | 7860 |
| `.venv` (a clone) | this one | 7860 |
| `dev-server.bat` (a copy for work on the code) | the one in that file | 7861 |

When nobody listens on the port, the window starts the server without a console. That server stops with the window.
When another copy of the program has the port, the window says so and sends it nothing.
Its messages are in `%TEMP%\supertonic-window-server.log`. A server that you started yourself keeps running.

Another port: `--port 7862`, or the variable `SUPERTONIC_PORT`.

## Tabs and keys

Quick, Long text, Dictionary, Voices, History, Settings.

| Key | Work |
|---|---|
| Ctrl+Tab | the tab before this one; hold Ctrl and press Tab again for the next one |
| Ctrl+K | the box for settings, values and commands |
| Ctrl+, | Settings, with the search box active |
| Ctrl+Enter | speak (Quick) |
| Esc | closes a list, a question or the box; clears a search |

## Hotkeys, tray and card

The keys are the same as in the Python program. They come from Settings, group "Hotkeys". The start values:

| Key | Work |
|---|---|
| Ctrl+Alt+S | reads the marked text of any program; with nothing marked, the clipboard |
| Ctrl+Alt+P | pause and resume |
| Ctrl+Alt+X | stop |
| Ctrl+Alt+A | a summary, then the voice reads it; a second press ends it |

Only one program can have a key. While the Python program runs, the light says "Hotkeys: taken". This window tries again every 3 seconds.

- The icon near the clock: click opens the window, right click has Open and Quit. Three switches in Settings use it.
- A second start of the program only shows the window that is there (one for each port).
- The reading card shows a hotkey read. It never takes the focus. A click closes it, and the voice goes on.
- The Chrome extension talks to port 7860 only. So it works with the installed program and not with port 7861.

## Build

    python setup.py          once: makes shaders\ (no Windows SDK is necessary)
    cargo build --release
    cargo test

`shaders\` and `target\` are not in git. `.cargo/config.toml` tells GPUI where the shaders are.

## Files

| File | Work |
|---|---|
| `main.rs` | start, port, window options |
| `win.rs` | settings, voices, language, summary, lists |
| `player.rs` | one read: sentences, sound files, word times, buttons |
| `view.rs` | everything that is drawn |
| `doc.rs` | the text editor: paste, styles, toolbar commands |
| `md.rs`, `html.rs`, `clip.rs` | markdown, HTML from web pages, the Windows clipboard and the marked text |
| `words.rs` | which word is spoken at which time |
| `audio.rs`, `stretch.rs` | the speaker, and the slow start of a fast voice |
| `server.rs` | starts the server when it is not there |
| `api.rs` | the calls to the server |
| `frame.rs` | our own top bar, the round corners and the glass (switch "Glass window" in Settings) |
| `parts.rs` | buttons, lists, sliders, questions, text boxes: all tabs use them |
| `rows.rs` | one table with all settings: name, hint, kind, start value |
| `palette.rs` | the Ctrl+K box |
| `input.rs` | a text box of one line |
| `files.rs` | file dialogs, and the player for one short sound |
| `tabs/*.rs` | one file for each tab; `packs.rs` is the second half of Voices (downloads, custom voices) |
| `desk.rs` | tray icon, hotkeys, one copy only: a hidden window on its own thread |
| `keys.rs` | what a hotkey does: copy, language, summary, read |
| `card.rs` | the reading card |
| `chrome.rs` | the browser extension: news of a read, and texts that it sends |
| `check.rs` | self-check: `--check file` runs commands and prints JSON |

Sound files are on disk in `%TEMP%\supertonic-window-<number>`, not in memory. They go away when the window closes.
The theme, the filters and the folds are in `%LOCALAPPDATA%\Supertonic-Rust\window.json`. All other settings are on the server.

## Self-check

One command per line, for example `until online 10`, `text Hello.`, `speak`, `until end 60`, `state`, `shot C:/x.bmp`.
All commands are in `check.rs`. `CHECK_OUT=file` writes the answers to a file, `SUPERTONIC_VOLUME=0.03` makes the test quiet.

A test must not touch the settings of the owner: `python tools/test_server.py start` makes a copy on port 7862, and `stop` deletes it.
`SUPERTONIC_WINDOW_DIR=folder` gives the test window its own `window.json`.

The hotkeys are off in a self-check, so a test does not take the keys of the owner. `keys-on` takes the keys of the test server.

The list of all functions is `docs/parity-inventory.html`.

Left out on purpose: the side drawer with settings. Ctrl+K and the Settings tab do its work.

## Things to know

- AltGr is Ctrl+Alt in Windows. The editor had Ctrl+Alt shortcuts (AltGr+C is "&" on a Slovak keyboard), so `doc.rs` turns them off.
- gpdoc owns Enter and Ctrl+Enter. `win.rs` takes them first with `intercept_keystrokes`.
- The exact word times for the first sentence come about 2-3 s late. Until then the mark is a guess from the word lengths.
- The server reads at most 50000 characters at a time. The old window has the same limit.
- GPUI measures rows outside the view but does not draw them. Asking such a row for a letter position panics (see `follow` in `view.rs`).
- `inactive_frame_interval: None` keeps the word mark smooth when another window is in front.
