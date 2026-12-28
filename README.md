<div align="center">

<img src="assets/icon.svg" alt="Koi logo" width="128">

# Koi

**A desktop assistant for Windows that runs on your own computer.**

Rust · Slint · Ollama · GPL v3

</div>

Koi chats, remembers, speaks, listens and does things on your PC, with local models served by
[Ollama](https://ollama.com). A koi swims around the window while it works.

## Features

- **Local models.** `qwen3.5:4b` holds the conversation and hands over to `qwen3.5:9b` for tools,
  web searches and requests with several steps.
- **Voice.** Voice notes and dictation with Whisper, spoken replies with Fun-CosyVoice3, and
  barge-in: say "Koi" to silence it and talk.
- **Files and commands.** Lists, reads, searches and writes files in the folder it was opened
  in, and runs PowerShell commands.
- **Attachments.** The `+` button adds up to 8 text files and pictures, from any folder, to a
  message. Press one of them to remove it. Only the first 24 KB of a text file are sent, and
  other formats, such as PDF, are not supported yet.
- **Where it is.** Below the prompt, Koi shows the folder it works in and, inside a git
  repository, the branch.
- **Context.** A ring shows how much of the model's context the chat takes. From 80%, Koi
  proposes a new chat or a fork, which keeps what was said and leaves behind the attached files
  and the results of tools.
- **Open anything.** Finds and opens programs, folders and files anywhere on the PC by name.
- **Screen.** Looks at your main screen when you ask it to.
- **Web.** Searches DuckDuckGo and shows photos and videos inside the window.
- **Memory and reminders.** Keeps facts about you between chats, and reminds you of things.
- **Your way.** English or Spanish, personality, tone, response length, accent color, high
  contrast, a narrator and interface zoom.

## Privacy and permissions

The models, the speech recognition and the voice run on your computer. Web searches, photos and
videos are the parts that reach the internet.

The application decides what a tool may do, not the model:

| Action | Ask mode | Automatic mode |
| --- | --- | --- |
| Read the working folder, memories and reminders | Runs | Runs |
| Write files, memories and reminders, open folders | Asks | Runs |
| Search the web and show web media | Asks | Runs |
| Run commands, open programs and files | Asks | Runs, but asks after reading external content, attachments included |
| Look at the screen | Asks | **Asks** |

Every tool call is recorded in an audit log, and file, memory and reminder changes can be undone.

> [!WARNING]
> The file tools stay inside the working folder, which is your whole home folder unless you open
> another one, and reading never asks. A PowerShell command is not sandboxed: it can reach
> anything your user can. Read commands before approving them, and use Automatic mode with
> care.

## Requirements

- Windows 11
- [Ollama](https://ollama.com/download)
- To build: the [Rust toolchain](https://rustup.rs) (edition 2024), the Visual Studio C++ Build
  Tools, [CMake](https://cmake.org/download/) and [LLVM](https://releases.llvm.org) (`libclang`,
  with `LIBCLANG_PATH` pointing to its folder)
- For videos: the WebView2 runtime, included in Windows 11

## Getting started

Download the models:

```powershell
ollama pull qwen3.5:4b
```

```powershell
ollama pull qwen3.5:9b
```

Build and run:

```powershell
git clone https://github.com/nullbyte6/koi.git
```

```powershell
cd koi
```

```powershell
cargo run --release
```

Koi starts Ollama by itself if it is not running.

### Open a folder from the terminal

Install the `koi` command:

```powershell
cargo install --path .
```

Then open Koi in the current folder:

```powershell
koi .
```

Without a folder, Koi opens in your home folder.

### Speech recognition (optional)

Voice notes, dictation and barge-in need the Whisper model
[`ggml-small.bin`](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin),
saved as `%USERPROFILE%\.koi\models\ggml-small.bin`.

### Spoken replies (optional)

> [!NOTE]
> The pinned PyTorch build in `voice/requirements.txt` targets the AMD Radeon RX 9070 XT through
> ROCm. Other graphics cards need a different `torch` and `torchaudio`.

1. Create a Python 3.12 environment in `%USERPROFILE%\.koi\venv`:

   ```powershell
   py -3.12 -m venv "$env:USERPROFILE\.koi\venv"
   ```

2. Install the dependencies:

   ```powershell
   & "$env:USERPROFILE\.koi\venv\Scripts\python.exe" -m pip install -r voice\requirements.txt
   ```

3. Put the Fun-CosyVoice3-0.5B model in `%USERPROFILE%\.koi\models\Fun-CosyVoice3-0.5B`, or set
   `KOI_VOICE_MODEL` to its folder.

Koi starts the voice server with the application and leaves it running after it closes. An
installed Koi looks for it in `%USERPROFILE%\.koi\voice`.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl` + `N` | New chat |
| `Ctrl` + `H` | Open or close the History |
| `Ctrl` + `K` | Command palette |
| `Ctrl` + `B` | Expand or collapse the sidebar |
| `Ctrl` + `B`, then `1` to `5` | Open a sidebar section |
| `Ctrl` + `Shift` + `C` | Hide or show the conversation |
| `Ctrl` + `+` / `-` / `0` | Zoom in, out or reset |

## Where Koi keeps things

| Path | Content |
| --- | --- |
| `%USERPROFILE%\.koi\json` | Settings (`config.json`) and found programs and folders (`apps.json`) |
| `%USERPROFILE%\.koi\db` | Chats, memories and reminders |
| `%USERPROFILE%\.koi\log` | Audit and voice server logs |
| `%USERPROFILE%\.koi\backups` | Copies of files made before overwriting them |
| `%USERPROFILE%\.koi\models` | Speech models |

## Project layout

| Folder | Content |
| --- | --- |
| `src/` | Application and core library |
| `ui/` | Slint interface |
| `translations/` | Interface translations |
| `voice/` | Python voice server |
| `assets/` | Icon and fonts |

To help, read [CONTRIBUTING.md](CONTRIBUTING.md). Changes are listed in
[CHANGELOG.md](CHANGELOG.md).

## License

Koi is released under the [GNU General Public License v3.0](LICENSE). The bundled font and voice
components keep their own licenses, in `assets/fonts/` and `voice/licenses/`.
