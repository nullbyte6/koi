<div align="center">

<img src="assets/icon.svg" alt="Koi logo" width="128">

# Koi

**A desktop assistant for Windows that runs on your own computer.**

Rust · Slint · Ollama · GPL v3

English · [Español](README_ES.md) · [Français](README_FR.md) · [日本語](README_JA.md) · [简体中文](README_ZH.md)

</div>

Koi chats, remembers, speaks, listens and does things on your PC, with local models served by
[Ollama](https://ollama.com). No account, no API key.

## Getting started

Download `koi.exe` from the [latest release](https://github.com/nullbyte6/koi/releases/latest) and
run it on Windows 11. That is all: on its first start it installs Ollama, the models you
choose and the voice, in the folders you pick. It takes many gigabytes, and an interrupted
download continues on the next start.

Koi speaks aloud with CosyVoice on an NVIDIA RTX card or an AMD RX 9070 XT, and with the much
smaller Kokoro, on the processor, on any other computer.

## What it does

- **Chat** with two local models, a small one to talk and a larger one that reasons and uses
  tools, with formatted replies, charts, attachments, history and memory.
- **Work on your PC:** files, PowerShell, git, web search, media controls, events,
  tasks, reminders and routines. "Where did I leave off?", "What is filling my disk?" or "Undo that" all work.
- **Plan your days** in a calendar with events, tasks, reminders and routines.
- **Fish memory:** an optional setting that lets Koi remember the other chats had in the same
  folder.
- **Talk** in live mode or dictate, and interrupt it by saying "Koi".
- **Make it yours:** your koi, your commands, the way it replies and where everything sits, in
  English, Spanish, French, Japanese or Simplified Chinese (the last three are machine
  translations).
- **Keep it at hand:** a mini window, a command palette and an icon in the notification area.
- **Keep passwords** in Kura, a vault built into Koi that works without any model.

## Permissions

Models and voice run locally. Koi reaches the internet to install what it needs, to search, read
pages and show media, and through the commands you let it run. In **Ask** mode, it asks before
doing anything beyond reading. In **Automatic** mode it acts on its own, but still asks before
looking at the screen, or before running commands, opening things and reading web pages after
reading external content. Every tool call is logged.

> [!NOTE]
> Commands can now run sandboxed: press **Allow isolated** when Koi asks, and the command gets
> no network and reaches only the working folder. Commands run any other way are not sandboxed,
> and reading files in the working folder (your home folder by default) never asks. When that
> folder is your home or a whole drive, an isolated command reaches none of your files.

Your chats, memories and settings are in `%USERPROFILE%\.koi`, and the danger zone of the sidebar
erases them.

## Calendar

The Home section of the sidebar holds a calendar: the month, what happens on the chosen day, the
overdue tasks and those without a date. Press **Add** for an event, a task or a reminder, and press
an entry to edit or delete it.

Events have a start and an end, or last all day, with an optional place and an alert before they
start. They can repeat every so many days, weeks, months or years, until a date if you give one, and a single
repetition can be skipped. You can also ask Koi in the chat, as in "Dentist on Tuesday at 5".
Everything stays on your computer; it does not sync with other calendars.

## Kura

The lock button of the prompt box opens Kura, a password vault: search, add, generate and copy
passwords, import the CSV of a browser, unlock with Windows Hello and change the master password.

Everything it keeps is in one encrypted file, `%USERPROFILE%\.koi\db\vault.kura` (Argon2id and
XChaCha20-Poly1305). Without the master password it cannot be recovered, so back that file up. The
models cannot open it: while Kura is up the window is left out of screen captures, and while it is
up or a password is on the clipboard they cannot look at the screen, read the clipboard or run
commands. The danger zone of the sidebar does not erase the vault; the settings of Kura do.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl` + `Shift` + `K` | Mini window, from anywhere (can be changed in the settings) |
| `Ctrl` + `Alt` + `K` | Ask about the text selected in any app |
| `Ctrl` + `Alt` + `S` | Ask about a part of the screen |
| `Ctrl` + `K` | Command palette |
| `Ctrl` + `N` | New chat |
| `Ctrl` + `H` | History |
| `Ctrl` + `B` | Sidebar, then `1` to `7` for its sections |
| `Ctrl` + `1` to `9` | Your commands |
| `Ctrl` + `Shift` + `C` | Hide or show the conversation |
| `Ctrl` + `+` / `-` / `0` | Zoom in, out or reset |
| `F11` | Full screen, and back |
| `Alt`, held | Move and resize the widgets |

## Command line

Run these from the folder that holds `koi.exe`, or add it to your `PATH`:

```powershell
.\koi                                          # Open Koi working in your home folder
.\koi .                                        # Open it working in the current folder
.\koi --ask "What did I leave pending?"        # Send a message, or one of your /commands
.\koi --new --ask "What did I leave pending?"  # Start a new chat and send the message in it
.\koi --live                                   # Open the live mode to talk
.\koi --background                             # Start without opening the window
.\koi --help                                   # Show the options
.\koi --version                                # Show the version
```

Add a folder before the options to work in it, as in `koi . --ask "What changed?"`. If Koi is already open, it receives the request; when it asks for another folder, Koi restarts there unless it is busy. The permissions work as always.

## Building from source

The build needs [Rust](https://rustup.rs), the Visual Studio C++ Build Tools,
[CMake](https://cmake.org/download/) and [LLVM](https://releases.llvm.org). With
[Python](https://www.python.org/downloads/) 3.10 or later, one script installs what is missing,
then builds and runs Koi:

```powershell
python develop.py
```

`python release.py` installs it into `PATH`, so that `koi <folder>` opens it in that folder.

## More

[Contributing](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md) ·
[Changelog](CHANGELOG.md) · [GPL v3 license](LICENSE)
