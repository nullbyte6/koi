<div align="center">

<img src="assets/icon.svg" alt="Koi logo" width="128">

# Koi

**A desktop assistant for Windows that runs on your own computer.**

Rust · Slint · Ollama · GPL v3

</div>

Koi chats, remembers, speaks, listens and does things on your PC, with local models served by
[Ollama](https://ollama.com). No account, no API key.

[What you can ask](#what-you-can-ask) · [Features](#features) · [Permissions](#permissions) ·
[Getting started](#getting-started) · [Shortcuts](#keyboard-shortcuts)

## What you can ask

| You say | Koi does |
| --- | --- |
| "Where did I leave off?" | Reads your git changes, recent files, pending tasks and latest chats, and suggests what to go on with. |
| "What is filling my disk?" | Measures the free space and the largest folders. |
| "Read this page and sum it up: …" | Opens the link and reads its text. |
| "In notes.txt, change the date to Friday" | Edits only that part and shows the lines that changed. |
| "Remind me in 20 minutes to stretch" | Sends a Windows notification with buttons to snooze it. |
| "Every Friday at 17:00, remind me to send the report" | Creates a routine. |
| "Open the Koi folder" | Finds programs, folders and files by their name. |
| "Shut down the PC in half an hour" | Schedules it, and can cancel it. |
| "What is on my screen?" | Takes one picture, after asking you, and reads it. |
| "Plot sin(x - t) and let me move t" | Draws the chart with a slider that can animate it. |
| "Check this SQL query" | Runs it in a temporary database and shows the real result. |
| "Show me photos of koi ponds" | Puts photos and videos on screen. |
| "Undo that" | Reverts the last change to a file, memory, reminder, task or routine. |

## Features

### Chat

- **Two local models:** a small one chats, and a larger one reasons and uses the tools. Choose
  both in the settings, among your installed models that can use tools.
- **Readable replies:** formatted text, highlighted code, maths formulas, tables, flowcharts
  and charts drawn in place, with buttons to copy code and tables.
- **Attachments:** drop text files and pictures on the window, or paste them with `Ctrl + V`.
  Type `@` and part of a name to mention any file of the working folder.
- **Questions with buttons:** when there are a few ways to go on, pick one with a click.
- **Second tries:** edit your latest message, retry the reply, rate it or have it read aloud.
- **History:** every chat is kept and can be searched by what was said in it. A deleted chat
  can be brought back, and a full one can continue in a new chat.
- **Memory:** facts Koi keeps between chats, which you can edit.

### Your PC

- **Files:** lists, reads, searches, creates, edits and deletes them in the working folder, with
  a card of the lines that changed. Press the folder pill to work somewhere else.
- **PowerShell:** Koi runs commands for you, or write `>` in the command palette to run your own.
- **Git:** offers to commit and push your work with a message it writes; nothing runs until you
  press a button.
- **Web:** searches DuckDuckGo, reads public pages and shows photos and videos.
- **Player:** shows and controls what any app is playing on Windows.
- **Tasks, reminders and routines,** with Windows notifications.

### Voice

- **Live mode:** talk with Koi aloud, speak over it to cut it short and press `Esc` to leave.
- **Dictation** with a local Whisper model.
- **Say "Koi"** to interrupt it and start talking, once you turn it on in the settings.

### Make it yours

- **Your koi:** its shape, spots, size, speed, how it swims and what it says in its speech bubbles.
- **Your commands:** a message you send often, or a PowerShell command, under `/name`, in the
  command palette and on `Ctrl + 1` to `Ctrl + 9`.
- **Your replies:** personality, tone, length and your own instructions.
- **Your window:** accent color, water ripples, zoom, and widgets you can move and resize while
  holding `Alt`. The sidebar docks to any edge, and the theme and history buttons can leave it.
- **English or Spanish,** with high contrast and a narrator. The settings can be searched.

### Always at hand

A mini window over your other apps, a command palette for everything, and an icon in the
notification area. Closing the window leaves Koi running there, so the shortcut, reminders and
routines keep working; quit from the menu of the icon. **Start with Windows** has it there from
the moment you sign in, and `koi <folder>` opens it in that folder.

Routines only show a notification, and only while Koi is running. One missed while Koi was
closed notifies on the next start.

## Permissions

Models and voice run locally. Koi reaches the internet to search, read pages and show media,
and through the commands you let it run. In **Ask** mode, it asks before doing anything beyond
reading. In **Automatic** mode it acts on its own, but still asks before looking at the screen,
or before running commands, opening things and reading web pages after reading external
content. Every tool call is logged.

> [!WARNING]
> PowerShell commands are not sandboxed and cannot be undone, and reading files in the working
> folder (your home folder by default) never asks. Use Automatic mode with care.

Everything Koi keeps is in `%USERPROFILE%\.koi`, and the danger zone of the sidebar erases it.

## Getting started

### Using Koi

A built `koi.exe` needs Windows 11 and the
[Microsoft Visual C++ Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe). On its
first start it installs the rest, as described under [Voice](#voice-optional).

### Building it

You need Windows 11, [Ollama](https://ollama.com/download), [Rust](https://rustup.rs), the
Visual Studio C++ Build Tools, [CMake](https://cmake.org/download/) and
[LLVM](https://releases.llvm.org) (set `LIBCLANG_PATH` to the folder with `libclang`).

With [Python](https://www.python.org/downloads/) 3.10 or later, one script does all of the
following: it installs what is missing with winget, clones the repository if you run it on its
own, pulls the models, prepares the voice and runs Koi.

```powershell
python develop.py
```

Add `--install` to also install Koi, `--no-run` to only build it, and `--skip-voice` or `--voice`
to leave the voice out or to prepare it on another graphics card. To do it by hand:

```powershell
ollama pull qwen3.5:4b
ollama pull qwen3.5:9b
git clone https://github.com/nullbyte6/koi.git
cd koi
cargo run --release
```

To install it and open any folder with `koi .`, run `python release.py`.

### Voice (optional)

On its first start, Koi welcomes you and installs what is missing: Ollama, the models you choose
(`qwen3.5:4b` and `qwen3.5:9b` unless you pick others), the two speech models and the Python
environment of the voice. It asks where to put Ollama, its models and the voice, so that none of
them has to be on `C:`; what stays in `%USERPROFILE%\.koi` then links there. The speech models are Whisper `small` for listening (dictation and live mode) and
Fun-CosyVoice3-0.5B for speaking, about 5.9 GB together. You can skip the installation for now; while something
is missing, the next start offers it again and continues where it stopped. If you keep the
speaking model somewhere else, set `KOI_VOICE_MODEL` to its folder and it is not downloaded.

- **Listening** needs nothing else.
- **Speaking** also needs a Python 3.12 environment. Koi and `develop.py` prepare it on an AMD
  RX 9070 XT, or run these from the repository:

  ```powershell
  py -3.12 -m venv "$env:USERPROFILE\.koi\venv"
  ```

  ```powershell
  & "$env:USERPROFILE\.koi\venv\Scripts\python.exe" -m pip install -r voice\requirements.txt
  ```

  ```powershell
  Copy-Item -Recurse voice "$env:USERPROFILE\.koi"
  ```

  The last one lets an installed Koi find the voice. The pinned PyTorch build targets the AMD
  RX 9070 XT (ROCm); other cards need a different one.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl` + `Shift` + `K` | Mini window, from anywhere (can be changed in the settings) |
| `Ctrl` + `K` | Command palette |
| `Ctrl` + `N` | New chat |
| `Ctrl` + `H` | History |
| `Ctrl` + `B` | Sidebar |
| `Ctrl` + `B`, then `1` to `7` | Sections of the sidebar |
| `Ctrl` + `1` to `9` | Your commands |
| `Ctrl` + `Shift` + `C` | Hide or show the conversation |
| `Ctrl` + `+` / `-` / `0` | Zoom in, out or reset |
| `Alt`, held | Move and resize the widgets |

## More

[Contributing](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md) ·
[Changelog](CHANGELOG.md) · [GPL v3 license](LICENSE)
