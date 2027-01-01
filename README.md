# FerrisKit (`fk`)

A local-first, offline-capable all-in-one developer and media utility suite written in pure Rust. One shared `ferriskit-core` crate powers the **Web (WASM)** UI, **Desktop (Tauri v2)** app, and **`fk` CLI**.

## Workspace Architecture

| Crate | Path | Role |
| :--- | :--- | :--- |
| `ferriskit-core` | `crates/core` | Pure-Rust tool engine (`Tool` trait + `ToolRegistry`) compiling strictly to native and `wasm32-unknown-unknown`. |
| `ferriskit-web` | `crates/web` | Leptos 0.7 (CSR) + Trunk + Tailwind CSS frontend with `Cmd+K`/`Ctrl+K` command palette, `localStorage` favorites/recent, and Tauri IPC bridge. |
| `ferriskit-cli` (`fk`) | `crates/cli` | Clap v4 CLI auto-registering every tool and preset alias with stdin/stdout pipe and file path support. |
| `ferriskit-desktop` | `src-tauri` | Tauri v2 desktop wrapper reusing `crates/web/dist` and routing heavy PDF/image/hashing ops to multi-threaded native Rust commands. |

## MVP Tools

- **Data Formatters:** `data-convert` (`json-to-yaml`, `yaml-to-json`, `json-to-toml`, `toml-to-json`, `json-format`), `base64`, `url-encode`
- **Text & Diff:** `markdown-preview` (`pulldown-cmark`), `text-diff` (`similar`)
- **Crypto & Security:** `hash` (SHA-256 / SHA-512), `uuid` (v4 / v7), `jwt-decode`
- **Media & PDF:** `image-convert` (PNG / JPEG / WebP + resize), `pdf-merge`, `pdf-split` (`lopdf`)

## Quick Start

```bash
# Verify workspace + wasm32 core compilation
cargo check --workspace
cargo check --target wasm32-unknown-unknown -p ferriskit-core

# Run all unit tests
cargo test --workspace

# CLI usage examples
cargo run -p ferriskit-cli --bin fk -- list
echo '{"b": 2, "a": 1}' | cargo run -p ferriskit-cli --bin fk -- json-to-yaml --sort-keys
printf 'hello' | cargo run -p ferriskit-cli --bin fk -- hash --algorithm sha256

# Run Web app (Leptos CSR + Tailwind CSS)
npm --prefix crates/web install
trunk serve --config crates/web/Trunk.toml
```
