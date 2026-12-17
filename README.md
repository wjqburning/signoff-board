<img src="assets/icon.png" alt="" width="64" align="right">

# Signoff Board · 验收看板

**English** · [简体中文](README.zh-CN.md)

[![Download the latest release](https://img.shields.io/badge/Download-Latest%20release-1d634d)](https://github.com/wjqburning/signoff-board/releases/latest)
[![CI on main](https://github.com/wjqburning/signoff-board/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/wjqburning/signoff-board/actions/workflows/ci.yml)

Signoff Board is a local workspace for individual developers to collaborate with AI agents and review their work. You decide the goal, scope and acceptance criteria. Agents claim tasks over MCP, choose how to work and submit evidence. Approve or return the result on the board or in a conversation card. You can also manage tasks yourself. The desktop app and connected MCP clients share a local SQLite board.

**[Markdown first](docs/design.md#markdown-first).** Agents can use a sentence for a quick update, a checklist for steps or a table for test evidence. The board tracks ownership, state and review decisions separately. A completed checklist leaves the final decision to you.

[Quick start](#quick-start) · [Connect an agent](#connect-an-agent) · [User guide](docs/guide.md) · [Backups and upgrades](docs/data.md) · [Changelog](CHANGELOG.md) · [Roadmap](TODO.md)

> **[v0.3.0](https://github.com/wjqburning/signoff-board/releases/tag/v0.3.0)** adds a prompt library, a watchlist for issues and code reviews, Markdown comparisons and incremental agent handoffs. See the [changelog](CHANGELOG.md) and [upgrade steps](docs/data.md#upgrade-an-existing-board). Still on v0.2.0? Use the [v0.2.0 guide](https://github.com/wjqburning/signoff-board/blob/v0.2.0/docs/guide.md).

![Dashboard with sample projects, planned work and tasks awaiting review](docs/images/dashboard.png)

| What you want to do | Where to start |
| --- | --- |
| Work on a task yourself | Create a **Planning** card, choose **Start myself**, then **Mark complete**. |
| Delegate to an agent | Confirm the agent’s proposed plan in your MCP client or set criteria and choose **Mark ready** yourself. Review the evidence after submission. |
| Track a bug | Confirm the report, convert it to a task and verify the fix before closing the defect. |
| Plan your week | Set a planned date for the work and a separate due date for the deadline. |
| Review work in chat | Ask for the [review queue](docs/guide.md#view-cards-in-a-conversation), open a submission and check the evidence before approving or returning it. |

## Quick start

> **Upgrading an existing board?** [Back up your data](docs/data.md#upgrade-an-existing-board)
> before starting a newer desktop app or MCP server. Either process can upgrade the database.

Download the installer for your system and `SHA256SUMS` from the [same release](https://github.com/wjqburning/signoff-board/releases/latest). Check the file **before** installing.

| Platform | File suffix | Installation |
| --- | --- | --- |
| macOS, Apple Silicon | `macos-arm64.dmg` | Drag Signoff Board to Applications. |
| macOS, Intel | `macos-x64.dmg` | Drag Signoff Board to Applications. |
| Windows, x64 | `windows-x64.exe` | Run the setup wizard. |
| Debian or Ubuntu, x64 | `linux-x64.deb` | Install with APT. |
| Fedora, x64 | `linux-x64.rpm` | Install with DNF. |
| Linux, x64 | `linux-x64.AppImage` | Make the file executable and run it. |

### Verify the download

In your downloads folder, replace `FILE` with the installer filename. Compare the full result with the line for that filename in `SHA256SUMS`, ignoring letter case. Stop if the values differ or the file is missing from the list. A match confirms file integrity but cannot identify the publisher.

| System | Command |
| --- | --- |
| macOS | `shasum -a 256 ./FILE` |
| Windows PowerShell | `(Get-FileHash -Algorithm SHA256 .\FILE).Hash` |
| Linux | `sha256sum ./FILE` |

### First launch

- **macOS** uses an ad hoc signature without Apple notarization. If macOS cannot verify the developer, try opening the app once. Only if you trust the source and verified the file, follow [Apple’s instructions](https://support.apple.com/102445) under **System Settings → Privacy & Security → Open Anyway**. Stop if macOS reports malware or damage.
- **Windows** may warn about the unsigned installer or block it. Check the source and checksum before running setup. Keep [SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) enabled and respect device policy.
- **Linux** packages are unsigned. Use `sudo apt install ./FILE.deb` or `sudo dnf install ./FILE.rpm` with the actual filename. For AppImage, run `chmod +x ./FILE.AppImage`, then `./FILE.AppImage`. Keep your system’s signature checks enabled.

The first launch opens **Dashboard**. Choose **New task** and enter a title.
You can start using the desktop app without configuring an agent.
System notifications and repository shortcuts are currently macOS-only.

### Build from source

To build from source, install stable Rust, Node.js 24, npm 11.19.0 and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).
On Linux, also install the OpenSSL development headers for GitHub previews.
Run these commands from the repository root. **Choose a database before launch.** The default opens your local board. To try a separate board, first run `export SIGNOFF_BOARD_DB="$HOME/signoff-dev/board.sqlite3"` in the launching shell or `$env:SIGNOFF_BOARD_DB = "$HOME\signoff-dev\board.sqlite3"` in PowerShell. Set the same absolute path for the helper in the MCP client configuration.

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo run --locked --bin signoff-board
```

## Package the desktop app

After `npm --prefix frontend ci`, run `npm --prefix frontend run bundle` on
the target platform. This builds the UI, desktop app and `signoff-mcp` helper.
For a debug build, use `npm --prefix frontend run bundle -- --debug`.

On macOS the script signs the app locally by default. Run this command to open it.

```sh
open "dist/Signoff Board.app"
```

The macOS `bundle` command produces an app bundle. To create a local DMG, run `bash scripts/package-dmg.sh vX.Y.Z` with the matching app version. The script creates and verifies the image in `dist/`.

The packaging script produces an NSIS installer on Windows and DEB, RPM and
AppImage packages on Linux. See the [CI setup](.github/actions/setup/action.yml)
for the Linux build dependencies.
Bundles use the host architecture and appear under `target/<rust-target>/<release-or-debug>/bundle/`.

### Publish a release

Branch pushes and pull requests run the UI build, Rust checks, tests and MCP
smoke test on macOS, Windows and Ubuntu. Ubuntu also runs the UI and MCP card tests in Chrome. To build and verify the installers
without publishing, select **Actions → CI → Run workflow** on a branch.
These test artifacts are retained for one day.

Only a pushed `vX.Y.Z` tag triggers a release.
The tag must match the app version from `Cargo.toml`. Commit any version change
with its updated `Cargo.lock` before tagging the tested commit.

Choose an unused version and check for an existing tag locally and on the remote. Replace `X.Y.Z` with the actual version before running the release commands.

```sh
git tag vX.Y.Z
git push origin refs/tags/vX.Y.Z
```

CI runs the tests and package builds in parallel. It installs the DMGs, Windows setup and DEB, and extracts the RPM and AppImage on Ubuntu. For each package it checks that the desktop UI refreshes a temporary board and the bundled MCP helper works. After all checks pass and the tag still points to the tested commit, CI generates and verifies `SHA256SUMS`, then publishes it with the six installers and release notes.
If an upload fails, check for an unpublished draft before retrying.

## Connect an agent

**v0.1.0** users can [connect Codex manually](#connect-codex) or register the bundled executable by absolute path in another stdio MCP client.

**v0.2.0 and later** include **Settings → Agent management** in the desktop app. Choose a default client and select **Preview MCP setup**. Check the helper path and destination before choosing **Configure MCP**. Restart the client and ask it to list your projects. If you already use the Codex plugin, update its helper in place and skip registration.

The [handoff guide](docs/guide.md#hand-off-a-task) covers Codex, Claude Code, Cursor, Gemini CLI, Antigravity and other stdio MCP clients. Use a matching desktop and helper version. [Back up existing boards before upgrading](docs/data.md#upgrade-an-existing-board).

### Connect Codex

Register **one** MCP server. On Windows, pass the full path to `signoff-mcp.exe`
in the installation directory. DEB and RPM installations use `/usr/bin/signoff-mcp`.
For an AppImage, extract it with `--appimage-extract` and register the absolute
path to `squashfs-root/usr/bin/signoff-mcp`. Keep the extracted directory in place.

If you installed the DMG, use the bundled helper.

```sh
codex mcp add signoff-board -- "/Applications/Signoff Board.app/Contents/MacOS/signoff-mcp"
```

For a locally packaged macOS app, use the copy under `dist/`.

```sh
codex mcp add signoff-board -- "$PWD/dist/Signoff Board.app/Contents/MacOS/signoff-mcp"
```

For development, build the shared UI as in [Quick start](#quick-start), then
build and register the standalone helper. On Windows, supply the absolute path
to `target/debug/signoff-mcp.exe`.

```sh
cargo build --locked --no-default-features --features mcp --bin signoff-mcp
codex mcp add signoff-board -- "$PWD/target/debug/signoff-mcp"
```

Restart Codex and ask it to list projects. Compare them with the desktop board. Clients that support MCP Apps can also open the full board.
The desktop window can be closed while the MCP server is running.

## Documentation

- [Product and architecture design](docs/design.md) covers navigation, the review queue and agent handoffs. See the [agent collaboration workflow](docs/design.md#simpler-agent-collaboration) and [Markdown implementation choices](docs/design.md#markdown-implementation-choices).
- [Using the board](docs/guide.md) covers [current responsibilities](docs/guide.md#current-responsibilities), daily planning, projects, tasks, defects and attachments.
- [Agent workflow](docs/guide.md#agent-workflow) explains claims, progress, verification and human review.
- [Manage the board through MCP](docs/guide.md#manage-the-board-through-mcp) lists editing, planning, search, attachment and confirmation tools.
- [Local data](docs/data.md) lists database paths, backup and restore steps, local drafts and migrations.
- [Roadmap and test notes](TODO.md) covers priorities, implemented features and remaining manual checks.

## Development

The desktop and Codex sidebar share a React and TypeScript UI in `frontend/src/`.
Vite builds `frontend/dist/board.html` and the on-demand offline renderer `mermaid.min.js`. Rust embeds both. The hosts load the UI
through `assets/board-shell.html`. The Rust library in `src/` implements the
workflow and database operations. The desktop and MCP entry points live in `src/bin/`.

### Refresh the shared board during development

Start `npm --prefix frontend run watch` in a terminal to rebuild the frontend
when files under `frontend/src/` change. Register the helper with the absolute
path to the generated HTML. This example uses the local macOS app bundle.

```sh
codex mcp add signoff-board \
  --env "SIGNOFF_BOARD_UI_SOURCE=$PWD/frontend/dist/board.html" \
  -- "$PWD/dist/Signoff Board.app/Contents/MacOS/signoff-mcp"
```

Restart Codex once to load the helper and its configuration. For the desktop app,
set the same source path when launching it from the repo root.

```sh
SIGNOFF_BOARD_UI_SOURCE="$PWD/frontend/dist/board.html" cargo run --locked --bin signoff-board
```

Once the watcher rebuilds, click **Refresh** in either view. Both views use the
bundled interface by default. Changes to Rust or `assets/board-shell.html`
require a rebuild and a new desktop process or MCP session.

## Validate

Run the following from the repository root with Python 3 available.
The MCP smoke test starts its own server using a temporary database.

```sh
npm --prefix frontend ci
npm --prefix frontend run build
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --bin signoff-mcp
python3 scripts/smoke_mcp.py target/debug/signoff-mcp
```

Use Node.js 24 and Google Chrome for the frontend checks. The command below runs all
`scripts/test_*.cjs` suites, then exercises the supplied MCP executable in a simulated card host
with a temporary database. The executable path is relative to `frontend/`.

```sh
npm --prefix frontend test -- ../target/debug/signoff-mcp
```

Omit the executable to run just the frontend suites. [Verify real clients separately](TODO.md#verification-requirements).

## License

[MIT](LICENSE).
