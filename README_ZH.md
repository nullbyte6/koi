<div align="center">

<img src="assets/icon.svg" alt="Koi 标志" width="128">

# Koi

**一款运行在你自己电脑上的 Windows 桌面助手。**

Rust · Slint · Ollama · GPL v3

[English](README.md) · [Español](README_ES.md) · [Français](README_FR.md) · [日本語](README_JA.md) · 简体中文

</div>

> 本文为机器翻译，可能存在错误。如有疑问，请以[英文版](README.md)为准，欢迎指正。

Koi 能聊天、记事、说话、倾听，并在你的电脑上完成操作，使用由
[Ollama](https://ollama.com) 提供的本地模型。无需账号，无需 API 密钥。

## 开始使用

从[最新版本](https://github.com/nullbyte6/koi/releases/latest)下载 `koi.exe`，在
Windows 11 上运行即可。首次启动时，它会把 Ollama、你选择的模型和语音安装到你指定的
文件夹中。这些内容占用许多 GB；下载中断后，下次启动会继续。

在 NVIDIA RTX 或 AMD RX 9070 XT 显卡上，Koi 使用 CosyVoice 开口说话；在其他电脑上，则使用体积小得多、
在处理器上运行的 Kokoro。

## 功能

- **聊天：** 使用两个本地模型，小的负责对话，大的负责推理和使用工具；支持格式化回复、
  图表、附件、历史记录和记忆。
- **处理电脑上的事：** 文件、PowerShell、git、网页搜索、媒体控制、任务、提醒和例行事项。
  可以直接问“我上次做到哪了？”“是什么占满了我的磁盘？”或说“撤销刚才的操作”。
- **鱼的记忆：** 可选设置，让 Koi 记住在同一文件夹中进行过的其他对话。
- **语音：** 用实时模式交谈或听写，说“Koi”即可打断它。
- **个性化：** 你的锦鲤、你的命令、回复方式以及界面布局，支持英语、西班牙语、法语、日语
  和简体中文。
- **随手可用：** 迷你窗口、命令面板和通知区域图标。

## 权限

模型和语音都在本机运行。Koi 只在以下情况访问网络：安装所需内容、搜索、读取网页和显示
媒体，以及通过你允许它运行的命令。默认情况下，除读取之外的操作都会先征求许可。开启
**无需询问直接执行**后它会自行操作，但在查看屏幕之前，以及读取过外部内容后运行命令、打开
内容和读取网页之前，仍会询问。每次工具调用都会记录。

> [!NOTE]
> 命令现在可以在沙盒中运行：当 Koi 请求许可时点击**隔离运行**，该命令将没有网络，且只能
> 访问工作文件夹。以其他方式运行的命令没有沙盒隔离；读取工作文件夹（默认是你的用户文件夹）
> 中的文件从不询问。如果工作文件夹是你的用户文件夹或整个磁盘，隔离运行的命令无法访问你的
> 任何文件。

你的聊天、记忆和设置保存在 `%USERPROFILE%\.koi` 中，可在侧边栏的“危险区域”中清除。

## 键盘快捷键

| 按键 | 操作 |
| --- | --- |
| `Ctrl` + `Shift` + `K` | 在任何位置打开迷你窗口（可在设置中更改） |
| `Ctrl` + `Alt` + `K` | 询问任意应用中选中的文字 |
| `Ctrl` + `Alt` + `S` | 询问屏幕的一部分 |
| `Ctrl` + `K` | 命令面板 |
| `Ctrl` + `N` | 新聊天 |
| `Ctrl` + `H` | 历史记录 |
| `Ctrl` + `B` | 侧边栏，再按 `1` 到 `7` 进入各分区 |
| `Ctrl` + `1` 到 `9` | 你的命令 |
| `Ctrl` + `Shift` + `C` | 隐藏或显示对话 |
| `Ctrl` + `+` / `-` / `0` | 放大、缩小或重置缩放 |
| `F11` | 进入或退出全屏 |
| 按住 `Alt` | 移动和调整小组件大小 |

## 命令行

请在 `koi.exe` 所在的文件夹中运行，或将该文件夹加入 `PATH`：

```powershell
.\koi                          # 在主文件夹中打开 Koi
.\koi .                        # 在当前文件夹中打开
.\koi --ask "我还有什么没做完？"        # 发送一条消息，或你的某个 /命令
.\koi --new --ask "我还有什么没做完？"  # 开始新对话并在其中发送消息
.\koi --live                   # 打开实时模式进行对话
.\koi --background             # 启动但不打开窗口
.\koi --help                   # 显示选项
.\koi --version                # 显示版本
```

在选项前加上文件夹即可在其中工作，例如 `koi . --ask "有什么变化？"`。如果 Koi 已经打开，则由它接收请求；若请求的是另一个文件夹，Koi 在空闲时会在那里重新启动。权限规则照常生效。

## 从源代码构建

构建需要 [Rust](https://rustup.rs)、Visual Studio C++ Build Tools、
[CMake](https://cmake.org/download/) 和 [LLVM](https://releases.llvm.org)。安装了
[Python](https://www.python.org/downloads/) 3.10 或更高版本后，一个脚本即可安装缺少的
工具，然后构建并运行 Koi：

```powershell
python develop.py
```

`python release.py` 会把 Koi 安装到 `PATH`，之后用 `koi <文件夹>` 即可在该文件夹中打开。

## 更多

[参与贡献](CONTRIBUTING.md) · [行为准则](CODE_OF_CONDUCT.md) · [安全](SECURITY.md) ·
[更新日志](CHANGELOG.md) · [GPL v3 许可证](LICENSE)
