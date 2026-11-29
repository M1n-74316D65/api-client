# API Client

A native, cross-platform HTTP API client built with Rust and [GPUI Kit](https://gpui-kit.com/).

## Architecture

The project is organized as an acyclic 7-crate Cargo workspace:

- `crates/api-core` — Pure Rust domain types, HTTP transport (`reqwest` 0.13 with `rustls`), two-way URL ↔ parameter parsing, `.env` profile interpolation, cURL import/export, collection storage, and `git2` integration.
- `crates/api-theme` — Centralized design tokens, cool-slate 3-tier surface palette, locked cobalt accent, HTTP method colors, and `rem` UI zoom (`11..=22 px`).
- `crates/api-request` — Isolated per-tab `RequestSession` entity with `tree-sitter` JSON/XML/GraphQL code editors, two-way URL/Params sync, Key/Value suggestion popups, Auth & Body editors, `DataTable` headers/cookies/sent views, image preview, and unified `Diff` against previous responses.
- `crates/api-workspace` — Collection sidebar powered by `Tree` (`TreeState`/`TreeItem`), live filtering, inline rename, History replay, and debounced `notify` filesystem watching.
- `crates/api-git` — Git sidebar (`Accordion`, branch switcher `DropdownMenu`, confirmation-guarded Discard, commit form) and non-modal `Sheet` diff viewer.
- `crates/api-command` — Command Palette (`Cmd/Ctrl + K`), Import cURL validation dialog, and Settings sheet (`General`, `HTTP Client`, `Editor`).
- `crates/api-client` — Desktop shell binary unifying multi-tab `TabBar` workflows, environment switching, keyboard shortcuts, macOS native menus, and `AppServices` persistence.

## Features

- **Multi-Tab Workspace**: Open multiple independent request sessions in parallel with dirty indicators, per-tab state/history, and confirmation guards on unsaved close.
- **Command Palette (`Cmd/Ctrl + K`)**: Jump to any collection request, switch `.env` environment profiles, or trigger app commands cleanly from one fuzzy modal.
- **Environment Profiles**: Discover `.env` and `.env.<name>` files automatically inside your collection folder, switch profiles from the TitleBar or palette, and receive warnings for unresolved `{{VAR}}` placeholders.
- **Native Desktop UI & Zoom**: GPU-accelerated rendering on `gpui-kit` 0.11, adaptive Light/Dark/System themes, Horizontal/Vertical split layouts (`Cmd/Ctrl + \`), and responsive `rem` UI zoom (`Cmd/Ctrl + =`, `Cmd/Ctrl + -`, `Cmd/Ctrl + 0`).
- **Syntax Highlighting & Folding**: `tree-sitter` + `syntect` editors for JSON, XML, HTML, GraphQL, and plain text with code folding, soft wrap toggle, and `Cmd/Ctrl + Shift + F` pretty-printing.
- **Rich Auth & Body Modes**: `None`, `Bearer`, `Basic`, and `API Key` auth plus `None`, `JSON`, `XML`, `Text`, `Form URL-Encoded`, `Multipart` (text fields + file picker), `GraphQL` (query + JSON variables), and `Binary` file bodies.
- **Response Inspector**: Status/latency/size summary, Pretty/Raw/Image Preview/Headers/Cookies/Sent/Diff views, and non-blocking async JSON formatting.
- **cURL Import & Export**: Paste or import `curl` commands (`Cmd/Ctrl + I`) with live error feedback, or export resolved requests via **Copy as cURL** (`Cmd/Ctrl + Shift + C`).
- **Built-in Git Integration**: Stage/unstage/discard changes, switch branches, inspect unified file diffs in a slide-over sheet, and commit without leaving the workspace.

## Keyboard Shortcuts

| Action | macOS | Windows / Linux |
| --- | --- | --- |
| Command palette | `Cmd + K` | `Ctrl + K` |
| Settings | `Cmd + ,` | `Ctrl + ,` |
| Send request | `Cmd + Enter` | `Ctrl + Enter` |
| Cancel request | `Escape` | `Escape` |
| New tab | `Cmd + N` / `Cmd + T` | `Ctrl + N` / `Ctrl + T` |
| Close tab | `Cmd + W` | `Ctrl + W` |
| Switch tab `1..9` | `Cmd + 1..9` | `Ctrl + 1..9` |
| Save request | `Cmd + S` | `Ctrl + S` |
| Open folder | `Cmd + O` | `Ctrl + O` |
| Import cURL | `Cmd + I` | `Ctrl + I` |
| Focus URL bar | `Cmd + L` | `Ctrl + L` |
| Toggle sidebar | `Cmd + B` | `Ctrl + B` |
| Toggle split layout | `Cmd + \` | `Ctrl + \` |
| Format JSON body | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| Copy as cURL | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| Toggle theme | `Cmd + Shift + T` | `Ctrl + Shift + T` |
| Zoom in / out / reset | `Cmd + =` / `-` / `0` | `Ctrl + =` / `-` / `0` |

## Building and Testing

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release -p api-client
# Optional high-throughput UI text/layout optimization:
cargo check -p api-client --features gpui-fast
```

## Dependencies

| Library | Version | Purpose |
| --- | --- | --- |
| [gpui-kit](https://crates.io/crates/gpui-kit) | 0.11 | Desktop UI framework, `tree-sitter` / `syntect` editors, components, and test harness |
| [reqwest](https://crates.io/crates/reqwest) | 0.13 (`rustls`) | Async HTTP client with gzip/brotli/deflate/zstd, cookies, multipart, and proxy support |
| [git2](https://crates.io/crates/git2) | 0.21 (`default-features = false`) | Git status, staging, diffing, branch checkout, and commits |
| [notify](https://crates.io/crates/notify) | 8 | Debounced workspace file watcher |
| [similar](https://crates.io/crates/similar) | 2.7 | Unified line-level response diffing |
| [serde](https://crates.io/crates/serde) / [serde_json](https://crates.io/crates/serde_json) | 1.0 | Request persistence, settings, and JSON formatting |
| [rfd](https://crates.io/crates/rfd) | 0.18 | Native open/save file and folder dialogs |
| [dirs](https://crates.io/crates/dirs) | 7.0 | Cross-platform configuration and data directory resolution |
