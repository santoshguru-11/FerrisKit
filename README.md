# FerrisKit (`fk`)

A local-first, offline-capable all-in-one developer and media utility suite written in pure Rust. One shared `ferriskit-core` crate powers the **Web (WASM)** UI, **Desktop (Tauri v2)** app, and **`fk` CLI** across **12 categories and 62 tools**.

Live Web App: https://santoshguru-11.github.io/FerrisKit/

## Workspace Architecture

| Crate | Path | Role |
| :--- | :--- | :--- |
| `ferriskit-core` | `crates/core` | Pure-Rust tool engine (`Tool` trait + `ToolRegistry` + 62 tools) compiling strictly to native and `wasm32-unknown-unknown`. |
| `ferriskit-web` | `crates/web` | Leptos 0.7 (CSR) + Trunk + Tailwind CSS frontend with `Cmd+K`/`Ctrl+K` command palette, `localStorage` favorites/recent, schema-driven workbench, and Tauri IPC bridge. |
| `ferriskit-cli` (`fk`) | `crates/cli` | Clap v4 CLI auto-registering all 62 tools and preset aliases with stdin/stdout pipe and file path support. |
| `ferriskit-desktop` | `src-tauri` | Tauri v2 desktop wrapper reusing `crates/web/dist` and routing heavy PDF/image/hashing ops to multi-threaded native Rust commands. |

## All 12 Tool Categories (62 Pure-Rust Tools)

1. **Data & Spreadsheets (7):** `data-convert` (`json-to-yaml`, `yaml-to-json`, `json-to-toml`, `toml-to-json`, `json-format`), `csv-json`, `json-query`, `json-diff`, `xml-format`, `base64`, `url-encode`
2. **Developer (9):** `regex-test`, `cron-explain`, `sql-format`, `html-entities`, `code-minify`, `chmod-calc`, `cidr-calc`, `semver-check`, `http-snippet`
3. **Text & Writing (7):** `markdown-preview`, `text-diff`, `word-count`, `case-convert`, `line-tools`, `slugify`, `lorem-ipsum`
4. **Crypto & Security (7):** `hash` (`sha256`, `sha512`, `md5`, `crc32`), `hmac`, `uuid`, `jwt-decode`, `password-gen`, `aes-encrypt`, `pii-redact`
5. **Images (6):** `image-convert` (`png-to-webp`, `png-to-jpg`, `jpg-to-png`, `webp-to-png`), `image-transform`, `image-filter`, `image-info`, `image-base64`, `svg-placeholder`
6. **PDF & Documents (5):** `pdf-merge`, `pdf-split`, `pdf-info`, `pdf-rotate`, `pdf-reorder`
7. **Design & Color (4):** `color-convert`, `wcag-contrast`, `palette-gen`, `css-gradient`
8. **Calculators & Units (5):** `unit-convert`, `timestamp-convert`, `number-base`, `percentage-calc`, `math-stats`
9. **Files & Archives (4):** `gzip-codec`, `zip-inspect`, `zip-create`, `hex-dump`
10. **Business & Finance (3):** `margin-calc`, `loan-calc`, `invoice-gen`
11. **Social & Marketing (3):** `qr-code`, `utm-builder`, `meta-tags`
12. **Audio & Media (2):** `wav-synth`, `wav-inspect`

## Quick Start

```bash
cargo check --workspace
cargo check --target wasm32-unknown-unknown -p ferriskit-core
cargo test --workspace

# CLI examples
cargo run -p ferriskit-cli --bin fk -- list
echo '{"b": 2, "a": 1}' | cargo run -p ferriskit-cli --bin fk -- json-to-yaml --sort-keys
printf 'hello' | cargo run -p ferriskit-cli --bin fk -- sha256
cargo run -p ferriskit-cli --bin fk -- cidr-calc -t 10.0.0.42/24
cargo run -p ferriskit-cli --bin fk -- qr-code -t https://santoshguru-11.github.io/FerrisKit/ -o qr.svg

# Web app (Leptos CSR + Tailwind CSS)
npm --prefix crates/web install
trunk serve --config crates/web/Trunk.toml
```
