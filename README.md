# FerrisKit (`fk`)

A local-first, offline-capable all-in-one developer and media utility suite written in pure Rust. One shared `ferriskit-core` crate powers the **Web (WASM)** UI, **Desktop (Tauri v2)** app, and **`fk` CLI** across **12 categories and 102 tools**.

Live Web App: https://santoshguru-11.github.io/FerrisKit/

## All 12 Tool Categories (102 Pure-Rust Tools)

1. **Data & Spreadsheets (9):** `data-convert` (`json-to-yaml`, `yaml-to-json`, `json-to-toml`, `toml-to-json`, `json-format`), `csv-json`, `json-query`, `json-diff`, `json-schema`, `config-diff` (`yaml-diff`, `toml-diff`), `xml-format`, `base64`, `url-encode`
2. **Developer (12):** `regex-test`, `cron-explain`, `sql-format`, `graphql-format`, `html-entities`, `code-minify`, `chmod-calc`, `cidr-calc`, `ipv6-calc`, `semver-check`, `http-snippet`, `http-headers`
3. **Text & Writing (7):** `markdown-preview`, `text-diff`, `word-count`, `case-convert`, `line-tools`, `slugify`, `lorem-ipsum`
4. **Crypto & Security (10):** `hash` (`sha256`, `sha512`, `md5`, `crc32`), `hmac`, `uuid`, `jwt-decode`, `totp-gen`, `ed25519-keygen`, `x509-decode`, `password-gen`, `aes-encrypt`, `pii-redact`
5. **Images (20):** `image-convert` (`png-to-webp`, `png-to-jpg`, `jpg-to-png`, `webp-to-png`), `image-transform`, `image-filter`, `image-info`, `image-base64`, `favicon-gen`, `exif-strip`, `svg-placeholder`, `image-compress`, `image-text` (`image-text-watermark`), `image-watermark`, `image-frame` (`image-rounded`, `image-circle`), `image-combine` (`image-collage`), `sprite-sheet`, `image-split`, `image-redact` (`image-pixelate`), `image-palette`, `image-compare`, `gif-maker`, `gif-frames`
6. **PDF & Documents (23):** `pdf-merge`, `pdf-split`, `pdf-info`, `pdf-rotate`, `pdf-reorder`, `images-to-pdf`, `pdf-watermark`, `pdf-compress`, `pdf-protect`, `pdf-unlock`, `pdf-header-footer` (`pdf-page-numbers`, `pdf-bates`), `pdf-crop`, `pdf-resize`, `pdf-insert-blank`, `pdf-interleave`, `pdf-nup` (`pdf-booklet`), `pdf-text` (`pdf-to-text`), `pdf-images`, `pdf-attachments`, `pdf-metadata` (`pdf-strip-metadata`), `pdf-fill`, `pdf-flatten`, `text-to-pdf`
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
cargo run -p ferriskit-cli --bin fk -- totp-gen -t JBSWY3DPEHPK3PXP
cargo run -p ferriskit-cli --bin fk -- ed25519-keygen --comment dev@local
cargo run -p ferriskit-cli --bin fk -- ipv6-calc -t 2001:db8:85a3::/48
cargo run -p ferriskit-cli --bin fk -- graphql-format -t 'query{user(id:1){id name}}'

cargo run -p ferriskit-cli --bin fk -- pdf-page-numbers -i report.pdf -o numbered.pdf
cargo run -p ferriskit-cli --bin fk -- pdf-fill -i form.pdf                       # list the fields
cargo run -p ferriskit-cli --bin fk -- pdf-fill -i form.pdf --data '{"Name":"Ferris"}' -o filled.pdf
cargo run -p ferriskit-cli --bin fk -- image-compress -i photo.png --target-kb 200 -o photo.jpg

# Web app (Leptos CSR + Tailwind CSS)
npm --prefix crates/web install
trunk serve --config crates/web/Trunk.toml
```
