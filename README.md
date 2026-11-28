# API Client

A native, cross-platform HTTP API client built with Rust and [GPUI Kit](https://gpui-kit.com/).

## Features

- **Native Desktop UI**: Built on `gpui-kit` 0.11 with GPU-accelerated rendering, adaptive light/dark themes, and toggleable horizontal or vertical split layout (`Cmd/Ctrl + \`).
- **Syntax-Highlighted Editors**: Code editor (`syntect`) with line numbers, auto-closing brackets, smart indent, and `Cmd/Ctrl + F` search for both request and response bodies.
- **Full HTTP Method & Auth Support**: `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, and `OPTIONS` via `reqwest`, plus a dedicated **Auth** tab (`None`, `Bearer`, `Basic`, `API Key`) with masked secret inputs.
- **Request Composer**:
  - Enable/disable query parameters and headers per row with live URL parameter assembly.
  - Inline JSON formatting (`Cmd/Ctrl + Shift + F`), request duplication, and **Copy as cURL** (`Cmd/Ctrl + Shift + C`).
  - Request cancellation (`Escape` or Cancel button) and stale-response protection.
- **Response Inspector**:
  - Semantic status tag, latency (ms), payload size, and detected format (`JSON`, `HTML`, `XML`, `Text`).
  - Pretty/Raw JSON toggle, syntax-highlighted read-only response viewer, response headers table, one-click clipboard copy, and save to file.
- **Workspace & Git Integration**:
  - Live sidebar request filtering, folder-based `.json` collections (backwards compatible with legacy header-map JSON files), inline/menu rename, and confirmation-guarded delete.
  - Built-in Git sidebar for viewing staged/unstaged changes, staging/unstaging files, and committing.

## Keyboard Shortcuts

| Action | macOS | Windows / Linux |
| --- | --- | --- |
| Send request | `Cmd + Enter` | `Ctrl + Enter` |
| Cancel request | `Escape` | `Escape` |
| Save request | `Cmd + S` | `Ctrl + S` |
| New request | `Cmd + N` | `Ctrl + N` |
| Open folder | `Cmd + O` | `Ctrl + O` |
| Toggle sidebar | `Cmd + B` | `Ctrl + B` |
| Toggle split layout | `Cmd + \` | `Ctrl + \` |
| Format JSON body | `Cmd + Shift + F` | `Ctrl + Shift + F` |
| Copy as cURL | `Cmd + Shift + C` | `Ctrl + Shift + C` |
| Toggle theme | `Cmd + Shift + T` | `Ctrl + Shift + T` |
| Close window | `Cmd + W` | `Ctrl + W` |

## Building and Testing

```bash
cargo test
cargo build --release
```

## Dependencies

| Library | Version | Purpose |
| --- | --- | --- |
| [gpui-kit](https://crates.io/crates/gpui-kit) | 0.11 (`syntect`) | Desktop UI framework, components, syntax highlighting, assets, and test support |
| [reqwest](https://crates.io/crates/reqwest) | 0.12 | Async HTTP client |
| [tokio](https://crates.io/crates/tokio) | 1.x | Async runtime for HTTP requests |
| [git2](https://crates.io/crates/git2) | 0.21 | Git status, staging, and commits |
| [serde](https://crates.io/crates/serde) / [serde_json](https://crates.io/crates/serde_json) | 1.0 | Request persistence and JSON formatting |
| [rfd](https://crates.io/crates/rfd) | 0.18 | Native open/save file dialogs |
| [dirs](https://crates.io/crates/dirs) | 7.0 | Cross-platform configuration directory resolution |
