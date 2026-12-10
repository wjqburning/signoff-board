# Signoff Board

A native macOS task board with MCP, agent verification, and human sign-off.

Create a card with acceptance criteria. Codex claims it, records progress, and checks each criterion. Passing all checks sends the card to **Human Review**. You can approve it or return it with feedback for another run. Both boards show the same task history and evidence.

## Run on macOS

Install a current stable Rust toolchain and Apple's Command Line Tools. On macOS, GPUI uses Metal and builds with runtime shaders enabled.

```sh
cargo run --locked --bin signoff-board
```

To build a local, ad-hoc signed app bundle, run:

```sh
./scripts/bundle-macos.sh
open "dist/Signoff Board.app"
```

Use `./scripts/bundle-macos.sh --debug` for a faster development bundle.

## Connect Codex

From the repo root, build and register the local stdio server:

```sh
cargo build --locked --no-default-features --features mcp --bin signoff-mcp
codex mcp add signoff-board -- "$PWD/target/debug/signoff-mcp"
```

If you use the bundle, you can register its helper instead:

```sh
codex mcp add signoff-board -- "$PWD/dist/Signoff Board.app/Contents/MacOS/signoff-mcp"
```

Restart or reopen your local Codex chat so it loads the tools. Ask Codex to open Signoff Board or use the **Signoff Board** entry in a desktop client that supports MCP App sidebar entrypoints. The native window can be closed while the MCP server is running.

Both views read the local SQLite file at `~/Library/Application Support/Signoff Board/board.sqlite3`. Set `SIGNOFF_BOARD_DB` to the same absolute path for both processes to use a separate data file.

### Agent workflow

1. List the **Ready** lane and use `get_task` to read the task and any return feedback.
2. Generate a UUID v4 and call `claim_task`. Keep the UUID as your claim ID. One Agent wins a concurrent claim.
3. Use `update_progress` with a new request UUID for each update. Reuse that UUID only to retry the same write.
4. Use `record_verification` to write a pass or fail with evidence for every numbered acceptance criterion. Add relevant test, branch, commit, or artifact references. Failed checks keep the task in progress. All checks passing sends it to **Human Review**.
5. A human approves or returns the specific verification shown on the board. Returning reopens the task for a new claim and retains the feedback and prior evidence.

The desktop uses GPUI. The Codex MCP App uses a self-contained HTML interface and the host's MCP Apps bridge. Its create and review tools are marked UI-only in the MCP tool catalog. This is a workflow control in supporting hosts. Treat clients and local processes with direct access to the service or database as trusted.

## Validate

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --bin signoff-mcp
python3 scripts/smoke_mcp.py target/debug/signoff-mcp
```

## License

[MIT](LICENSE).
