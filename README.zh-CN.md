<img src="assets/icon.png" alt="" width="64" align="right">

# 验收看板 · Signoff Board

[English](README.md) · **简体中文**

[![下载最新版](https://img.shields.io/badge/下载-最新版-1d634d)](https://github.com/wjqburning/signoff-board/releases/latest)
[![主分支构建状态](https://github.com/wjqburning/signoff-board/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/wjqburning/signoff-board/actions/workflows/ci.yml)

验收看板是一款面向个人开发者的本地任务管理工具。你可以自己推进任务，也可以交给编程 Agent，按验收条件逐条检查结果。桌面应用和 Codex 侧栏共用本机的 SQLite 数据库，任务、缺陷和验收记录在两端都能查看。

[快速开始](#快速开始) · [连接 Agent](#连接-agent) · [使用指南](docs/guide.zh-CN.md) · [备份与升级](docs/data.zh-CN.md) · [更新日志](CHANGELOG.zh-CN.md) · [功能清单](TODO.zh-CN.md)

![工作台示例，展示演示项目、计划任务和待验收任务](docs/images/dashboard.zh-CN.png)

| 想做什么 | 从哪里开始 |
| --- | --- |
| 自己完成任务 | 新建一张**待规划**卡片，选择**自己开始**，做完后选择**标记完成**。 |
| 交给 Agent | 填写验收条件，选择**设为待领取**。Agent 提交后，逐条核对证据。 |
| 跟踪缺陷 | 确认问题后转为任务。修复完成后，验证通过再关闭缺陷。 |
| 安排本周工作 | 用计划执行日期安排哪天做，用截止日期记录最晚哪天完成。 |

## 快速开始

> **已有看板？** 启动新版桌面应用或 MCP 服务前，请先[备份数据](docs/data.zh-CN.md#升级已有看板)。任一端首次启动时都可能升级数据库。

在[同一个发布页面](https://github.com/wjqburning/signoff-board/releases/latest)下载对应系统的安装包和 `SHA256SUMS`，**先校验，再安装**。

| 平台 | 文件名后缀 | 安装方式 |
| --- | --- | --- |
| macOS，Apple Silicon | `macos-arm64.dmg` | 将 Signoff Board 拖到「应用程序」 |
| macOS，Intel | `macos-x64.dmg` | 将 Signoff Board 拖到「应用程序」 |
| Windows，x64 | `windows-x64.exe` | 运行安装向导 |
| Debian 或 Ubuntu，x64 | `linux-x64.deb` | 用 APT 安装 |
| Fedora，x64 | `linux-x64.rpm` | 用 DNF 安装 |
| Linux，x64 | `linux-x64.AppImage` | 添加可执行权限后直接运行 |

### 校验下载文件

在下载目录中运行对应命令，将 `FILE` 换成安装包的完整文件名。找到 `SHA256SUMS` 中同名文件那一行，逐位核对校验值，忽略大小写。若找不到文件名或校验值不同，请停止安装。校验值一致可以确认文件完整，但无法证明发布者身份。

| 系统 | 命令 |
| --- | --- |
| macOS | `shasum -a 256 ./FILE` |
| Windows PowerShell | `(Get-FileHash -Algorithm SHA256 .\FILE).Hash` |
| Linux | `sha256sum ./FILE` |

### 首次启动

- **macOS** 应用使用临时签名，未经 Apple 公证。首次打开时，如果系统提示无法验证开发者，请先确认来源可信且校验通过，再按 [Apple 的说明](https://support.apple.com/zh-cn/102445)前往「系统设置 → 隐私与安全性 → 仍要打开」。若提示包含恶意软件或文件已损坏，请停止操作。
- **Windows** 安装包未签名，系统可能警告或阻止运行。运行安装向导前请核对来源和校验值，保持 [SmartScreen](https://learn.microsoft.com/zh-cn/windows/apps/package-and-deploy/smartscreen-reputation) 开启并遵守设备策略。
- **Linux** 安装包未签名。将示例文件名换成实际文件名，运行 `sudo apt install ./FILE.deb` 或 `sudo dnf install ./FILE.rpm`。使用 AppImage 时，先运行 `chmod +x ./FILE.AppImage`，再运行 `./FILE.AppImage`。请保留系统的签名检查。

首次启动会打开**工作台**。选择**新建任务**，输入标题就能保存。桌面应用可以单独使用，无需配置 Agent。目前系统通知和仓库快捷入口仅支持 macOS。

### 从源码构建

从源码构建时，请安装稳定版 Rust、Node.js 24、npm 11.19.0，并按平台准备好 [Tauri 所需的依赖](https://v2.tauri.app/start/prerequisites/)。Linux 还需安装 OpenSSL 开发头文件，以支持 GitHub 内容预览。

在仓库根目录运行以下命令。

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo run --locked --bin signoff-board
```

## 打包桌面应用

运行 `npm --prefix frontend ci` 后，在目标平台上执行 `npm --prefix frontend run bundle`，一次构建界面、桌面应用和 `signoff-mcp`。调试版使用 `npm --prefix frontend run bundle -- --debug`。

macOS 默认在本机签名。打包完成后，用以下命令打开应用。

```sh
open "dist/Signoff Board.app"
```

打包脚本在 Windows 上生成 NSIS 安装程序，在 Linux 上生成 DEB、RPM 和 AppImage。Linux 构建依赖见 [CI 环境配置](.github/actions/setup/action.yml)。产物采用构建机器的处理器架构，保存在 `target/<rust-target>/release/bundle/`。

### 发布版本

推送分支或提交拉取请求时，CI 在 macOS、Windows 和 Ubuntu 上构建界面，运行 Rust 检查、测试和 MCP 冒烟测试。需要试打包时，在 **Actions → CI → Run workflow** 选择分支。试打包会验证安装包，产物保留一天，不会发布。

只有推送 `vX.Y.Z` 格式的标签才会触发发布。标签必须与 `Cargo.toml` 中的应用版本一致。升级版本时，请先将版本变更和更新后的 `Cargo.lock` 一起提交，再给通过测试的提交打标签。

例如，发布 `0.1.0` 版时，在对应的提交上执行以下命令。

```sh
git tag v0.1.0
git push origin refs/tags/v0.1.0
```

CI 会并行测试和打包，安装两个 DMG、Windows 安装包和 DEB，并在 Ubuntu 上解包 RPM 和 AppImage。每个包都会启动桌面应用，检查界面能否刷新临时看板，并验证内置 MCP 服务。所有检查通过且标签仍指向本次测试的提交后，CI 会生成并校验 `SHA256SUMS`，连同六个安装包和发布说明一起发布。若上传失败，请在重试前检查是否有未发布的草稿。

## 连接 Agent

在桌面端打开**设置 → Agent 管理**，选择默认客户端，点击**预览 MCP 配置**。核对内置服务路径和配置位置，再点击**配置 MCP**。重启客户端后，可以让它列出看板里的项目。已使用 Codex 插件时，更新原插件指向的服务即可，无需重复注册。

[任务交接指南](docs/guide.zh-CN.md#交给-agent)介绍了 Codex、Claude Code、Cursor、Gemini CLI、Antigravity 和其他 stdio MCP 客户端的用法。桌面端与 MCP 服务要同步升级，升级前请先[备份现有数据](docs/data.zh-CN.md)。

### 连接 Codex

以下方式**选一种**即可。Windows 使用安装目录下 `signoff-mcp.exe` 的完整路径。DEB 和 RPM 使用 `/usr/bin/signoff-mcp`。AppImage 用户可以通过 `--appimage-extract` 解包，注册 `squashfs-root/usr/bin/signoff-mcp` 的绝对路径，并保留解包目录。

如果通过 DMG 安装，请注册「应用程序」中自带的 MCP 服务。

```sh
codex mcp add signoff-board -- "/Applications/Signoff Board.app/Contents/MacOS/signoff-mcp"
```

如果在本机打包了 macOS 应用，请使用 `dist/` 下的版本。

```sh
codex mcp add signoff-board -- "$PWD/dist/Signoff Board.app/Contents/MacOS/signoff-mcp"
```

开发时也可以先按[快速开始](#快速开始)构建共享界面，再单独构建并注册 MCP 服务。Windows 上请将最后一个参数替换为 `target/debug/signoff-mcp.exe` 的绝对路径。

```sh
cargo build --locked --no-default-features --features mcp --bin signoff-mcp
codex mcp add signoff-board -- "$PWD/target/debug/signoff-mcp"
```

重启 Codex 后，可以让它打开验收看板，或在侧栏选择**验收看板**。MCP 服务运行期间可以关闭桌面窗口。

## 文档

- [使用指南](docs/guide.zh-CN.md)介绍日常计划、项目、任务、缺陷和附件。
- [Agent 协作流程](docs/guide.zh-CN.md#agent-协作流程)介绍领取、进度更新、提交证据和人工验收。
- [通过 MCP 管理看板](docs/guide.zh-CN.md#通过-mcp-管理看板)介绍编辑、日程、搜索、附件和人工确认。
- [本地数据与升级](docs/data.zh-CN.md)列出数据库路径、备份与恢复步骤、草稿规则和迁移说明。
- [功能清单与验收记录](TODO.zh-CN.md)列出已完成功能和待人工验证的项目。

## 开发

桌面端和 Codex 侧栏共用 `frontend/src/` 下的 React 和 TypeScript 界面。Vite 先生成 `frontend/dist/board.html`，Rust 再将其嵌入程序。两端都通过 `assets/board-shell.html` 加载界面。`src/` 下的 Rust 库负责任务流程和数据库操作，桌面端与 MCP 的入口位于 `src/bin/`。

### 开发时刷新共享界面

在终端运行 `npm --prefix frontend run watch`。修改 `frontend/src/` 下的文件后，Vite 会自动重新构建。注册 MCP 服务时，用绝对路径指定生成的 HTML 文件。以下示例使用本地打包的 macOS 应用。

```sh
codex mcp add signoff-board \
  --env "SIGNOFF_BOARD_UI_SOURCE=$PWD/frontend/dist/board.html" \
  -- "$PWD/dist/Signoff Board.app/Contents/MacOS/signoff-mcp"
```

重启 Codex 以加载配置。再从仓库根目录启动桌面应用，指定同一份 HTML 文件。

```sh
SIGNOFF_BOARD_UI_SOURCE="$PWD/frontend/dist/board.html" cargo run --locked --bin signoff-board
```

Vite 构建完成后，在桌面端或侧栏点击**刷新**即可加载新界面。未设置该变量时，两端默认使用程序内嵌的界面。修改 Rust 代码或 `assets/board-shell.html` 后，需重新构建并重启相应的桌面进程或 MCP 会话。

## 验证

安装 Python 3 后，在仓库根目录运行以下命令。MCP 冒烟测试会自行启动服务，使用临时数据库。

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --bin signoff-mcp
python3 scripts/smoke_mcp.py target/debug/signoff-mcp
```

## 许可证

[MIT](LICENSE)
