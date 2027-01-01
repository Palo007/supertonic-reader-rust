# Supertonic Reader (Rust)

**Hear any text in a natural voice. On your own PC. Free. Offline.**

Select text in any program. Press `Ctrl`+`Alt`+`S`. You hear it in about a second.

No account. No subscription. With the local voices your text never leaves your computer.

This is the second Supertonic. The window is a native Windows program now, written in
Rust ([GPUI](https://crates.io/crates/gpui)). The speech work is still done by a small
Python server that the window starts and stops for you.

![version 0.9.0](https://img.shields.io/badge/version-0.9.0-blue) Windows 10 and 11, 64 bit.

## What it does

- **One key reads anything.** Select text in a web page, an e-mail or a PDF and press `Ctrl`+`Alt`+`S`.
- **It starts at once.** It reads sentence by sentence, so a long text does not make you wait.
- **You see the word you hear.** In the window, on a small reading card, and with the
  browser extension on the web page itself.
- **Slovak that sounds right.** Soft consonants, long vowels and hard words are fixed
  by a built-in Slovak dictionary.
- **Two languages in one text.** It finds the language of each sentence and changes the voice.
- **Short versions.** `Ctrl`+`Alt`+`A` makes a summary and reads it. It works offline.
  Google Gemini, OpenRouter and NVIDIA are optional, with your own key.
- **Whole books become one MP3.** Drop a `.txt` file into **Long text**.
- **You decide how words sound**, in the **Dictionary** tab.
- **Many voices, 31 languages.** Supertonic, Kokoro and Piper run on your PC.
  Google Cloud and Gemini voices are optional, with your own key.

## Install

1. Download `SupertonicRustSetup-0.9.0.exe` from the [Releases](../../releases) page.
2. Start it. It needs no administrator.
   Windows can show "Windows protected your PC", because the file has no paid signature.
   Click **More info**, then **Run anyway**. You can compare the sha256 on the release page first.
3. Press **Speak** once. The Supertonic voice model (about 400 MB) downloads one time.

It installs into `%LOCALAPPDATA%\Programs\Supertonic-Rust`, beside an older Supertonic.
Your settings, your word list and your history stay in that folder when you uninstall.

### You used the older Supertonic?

Both programs use the same hotkeys and the same port (7860), so only one can run.

1. Close the old program (right click its icon near the clock, **Quit**).
2. Close this one too, in the same way.
3. Open the Start menu, **Copy settings from an old Supertonic**, and give the old folder.

It copies settings, hotkeys, API keys, voices, word list, history and long texts.
The old folder is only read.

## Keys

| Key | Work |
|---|---|
| `Ctrl`+`Alt`+`S` | read the selected text of any program; with nothing selected, the clipboard |
| `Ctrl`+`Alt`+`P` | pause and resume |
| `Ctrl`+`Alt`+`X` | stop |
| `Ctrl`+`Alt`+`A` | make a summary and read it |
| `Ctrl`+`Enter` | speak (in the window) |
| `Ctrl`+`K` | find any setting, value or command |
| `Ctrl`+`Tab` | change the tab |

You can change the four hotkeys in **Settings**. The program must run: its icon is near the clock.

## Browser extension

The folder `extension` lights up the spoken word on the web page (Chrome, Edge, Brave).
Open `chrome://extensions`, turn on **Developer mode**, click **Load unpacked** and choose
the folder `extension` in the installation folder.

## What is downloaded, and where your data is

| Part | In the installer? | Later |
|---|---|---|
| Window, Python, all packages | yes | |
| Supertonic model, about 400 MB | no | by itself, with the first **Speak** |
| Kokoro model (325 MB), Piper voices (about 63 MB each) | no | **Voices** tab |
| ffmpeg, 73 MB, for speeds above 1.5x | no | a box in the setup, or the Start menu |

- Models: `%USERPROFILE%\.cache\supertonic3`
- Settings, API keys, word list, history: in the installation folder, as plain files. Do not share them.
- The server listens on `127.0.0.1` only. Other computers cannot reach it.
- Text leaves your PC only when you choose a cloud voice or a cloud summary.

## Build it yourself

You need:

- Python 3.13 from python.org, with *tcl/tk*;
- Rust with the GNU toolchain: `rustup default stable-x86_64-pc-windows-gnu`;
- a GNU linker in `PATH`, for example [w64devkit](https://github.com/skeeto/w64devkit).
  When the linker says `cannot find -lgcc_eh`, put an empty `libgcc_eh.a`
  (`ar rc libgcc_eh.a`) in a folder and set `RUSTFLAGS=-L native=<that folder>`;
- Inno Setup 6, for the setup file: `winget install -e --id JRSoftware.InnoSetup`.

Get the source with `git clone` (the build asks git which files belong to the program).
Then, in the project folder:

```powershell
powershell -ExecutionPolicy Bypass -File installer\setup-build-env.ps1
python rust\setup.py
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

The result is `build\SupertonicRustSetup-<version>.exe`. The version comes from `rust\Cargo.toml`.

To run it from source, without a setup file:

```powershell
cd rust
cargo run --release
```

The window finds `app.py` and `.venv` in the folder above it and starts the server.

## How it is made

| Folder or file | Work |
|---|---|
| `rust/` | the window: tabs, player, hotkeys, tray, reading card. See [rust/README.md](rust/README.md) |
| `app.py`, `engines/` | the server: voices, languages, history, long texts |
| `summarize*.py` | summaries |
| `slovak.py`, `normalize.py`, `respelling.py` | how words, numbers and dates are said |
| `extension/` | the browser extension |
| `installer/` | makes the setup file |
| `docs/` | background. [docs/python-program.md](docs/python-program.md) has the long guide with the API |

`static/` is the older web window. The server still shows it at <http://127.0.0.1:7860>.

## Licence

The source is Apache-2.0. The setup file as a whole is GPL-3.0, because it contains
espeak-ng and phonemizer. See [NOTICE](NOTICE).
