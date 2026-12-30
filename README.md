<div align="center">

<img src="assets/icon.svg" alt="Koi logo" width="128">

# Koi

**A desktop assistant for Windows that runs on your own computer.**

Rust · Slint · Ollama · GPL v3

</div>

Koi chats, remembers, speaks, listens and does things on your PC, with local models served by
[Ollama](https://ollama.com).

## Features

- **Local models** for conversation and tools, chosen in the settings among those installed.
- **Readable replies:** formatted text, and code highlighted in boxes with a button to copy it, maths formulas,
  flowcharts and charts drawn in place, with sliders that move and animate functions.
- **Attachments:** drop files and pictures on the window, or paste them with `Ctrl + V`.
- **Voice:** dictation, a live mode to talk with Koi aloud and a button that reads a reply aloud. Say "Koi" to interrupt it and start talking.
- **Your koi:** choose its shape, spots, size, speed and how it swims.
- **Speech bubbles:** the koi says what it is up to, and your own phrases while it rests.
- **Your commands:** a message you send often, or a PowerShell command, under `/name`, in the
  command palette and on `Ctrl + 1` to `Ctrl + 9`.
- **Git:** offers to commit and push your work with a message it writes; nothing runs until you
  press a button.
- **Questions with buttons:** when there are a few ways to go on, pick one with a click.
- **Your PC:** works with files, runs PowerShell, opens programs and looks at your screen.
  Press the pill of the folder to work in another one.
- **Disk space:** shows how full a disk is and which folders take the most.
  Write `>` in the command palette to run a command yourself.
- **Web:** searches DuckDuckGo, reads pages and shows photos and videos.
- **Player:** shows and controls what any app is playing on Windows; hold `Alt` to move it.
- **History:** every chat is kept, and can be searched by what was said in it.
- **Memory and reminders** that last between chats; reminders arrive as Windows notifications.
- **Routines:** Koi notifies you of something at the time and days you choose.
- **Always at hand:** a mini window over your other apps, and a command palette for everything.
- **Your way:** English or Spanish, your own instructions, personality, accent color and accessibility options.

## Running in the background

Closing the window leaves Koi in the notification area, where the mini window shortcut,
reminders and routines keep working. Click its icon to open it again, or quit from its menu.
Turn on **Start with Windows** in the settings to have it there from the moment you sign in,
without opening its window. Starting Koi again shows the one already running; `koi <folder>` with another folder replaces
it, unless it is busy.

Routines only show a notification, and only while Koi is running. One missed while Koi was
closed notifies on the next start.

## Permissions

Models and voice run locally; only web searches and media reach the internet. In **Ask** mode,
Koi asks before doing anything beyond reading. In **Automatic** mode it acts on its own, but
still asks before looking at the screen, or before running commands, opening things and reading
web pages after reading external content. Every tool call is logged.

> [!WARNING]
> PowerShell commands are not sandboxed, and reading files in the working folder (your home
> folder by default) never asks. Use Automatic mode with care.

## Getting started

You need Windows 11, [Ollama](https://ollama.com/download), [Rust](https://rustup.rs), the
Visual Studio C++ Build Tools, [CMake](https://cmake.org/download/) and
[LLVM](https://releases.llvm.org) (set `LIBCLANG_PATH` to the folder with `libclang`).

```powershell
ollama pull qwen3.5:4b
ollama pull qwen3.5:9b
git clone https://github.com/nullbyte6/koi.git
cd koi
cargo run --release
```

To open any folder with `koi .`, run `cargo install --path .`.

### Voice (optional)

- **Spoken replies:** put Fun-CosyVoice3-0.5B in
  `%USERPROFILE%\.koi\models\Fun-CosyVoice3-0.5B`, then run:

  ```powershell
  py -3.12 -m venv "$env:USERPROFILE\.koi\venv"
  & "$env:USERPROFILE\.koi\venv\Scripts\python.exe" -m pip install -r voice\requirements.txt
  ```

  The pinned PyTorch build targets the AMD RX 9070 XT (ROCm); other cards need a different one.

## Keyboard shortcuts

`Ctrl` + `Shift` + `K` mini window, from anywhere · `Ctrl` + `K` command palette ·
`Ctrl` + `N` new chat · `Ctrl` + `H` history · `Ctrl` + `B` sidebar · `Ctrl` + `B`, `6` routines

## More

[Contributing](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md) ·
[Changelog](CHANGELOG.md) · [GPL v3 license](LICENSE)
