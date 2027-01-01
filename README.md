# FerrisKit (`fk`)

A local-first, offline-capable all-in-one developer and media utility suite written in pure Rust. One shared `ferriskit-core` crate powers the **Web (WASM)** UI, **Desktop (Tauri v2)** app, and **`fk` CLI** across **12 categories and 197 tools**.

Live Web App: https://santoshguru-11.github.io/FerrisKit/

## All 12 Tool Categories (197 Pure-Rust Tools)

1. **Data & Spreadsheets (24):** `data-convert` (`json-to-yaml`, `yaml-to-json`, `json-to-toml`, `toml-to-json`, `yaml-to-toml`, `toml-to-yaml`, `json-format`), `csv-json` (`csv-to-json`, `json-to-csv`, `csv-to-tsv`), `json-query` (`jsonpath`, `json-flatten`, `json-unflatten`), `json-diff`, `json-schema`, `config-diff` (`yaml-diff`, `toml-diff`), `xml-format`, `base64` (`base64-encode`, `base64-decode`), `url-encode` (`url-decode`, `url-parse`), `csv-clean` (`csv-dedupe`), `csv-sort` (`csv-filter`), `csv-split`, `csv-join`, `csv-transpose`, `csv-pivot` (`csv-group-by`), `csv-diff`, `csv-validate`, `csv-to-sql` (`json-to-sql`), `xml-json` (`xml-to-json`, `json-to-xml`), `ndjson` (`jsonl-to-json`, `json-to-jsonl`), `json5-to-json` (`jsonc-to-json`), `json-schema-gen`, `mock-data`, `xlsx-to-csv`
2. **Developer (21):** `regex-test`, `cron-explain`, `sql-format`, `graphql-format`, `html-entities`, `code-minify`, `chmod-calc`, `cidr-calc`, `ipv6-calc`, `semver-check`, `http-snippet`, `http-headers`, `json-to-typescript` (`json-to-ts`), `curl-convert` (`curl-to-python`, `curl-to-fetch`), `base-codec` (`base32-encode`, `base32-decode`, `base58-encode`, `base58-decode`, `text-to-hex`, `hex-to-text`, `text-to-binary`, `binary-to-text`), `string-escape` (`string-unescape`), `unicode-inspect`, `gitignore-gen`, `cidr-split` (`ip-range-to-cidr`), `user-agent`, `docker-to-compose`
3. **Text & Writing (19):** `markdown-preview`, `text-diff`, `word-count`, `case-convert`, `line-tools` (`shuffle-lines`), `slugify`, `lorem-ipsum`, `find-replace`, `text-extract` (`extract-emails`, `extract-urls`, `extract-phones`, `extract-numbers`), `text-clean` (`remove-accents`), `line-join` (`line-split`), `html-to-markdown` (`strip-html`), `markdown-table` (`csv-to-markdown`), `markdown-toc`, `caesar-cipher` (`rot13`), `morse-code` (`morse-decode`), `nato-alphabet`, `letter-frequency` (`word-frequency`), `duplicate-words`
4. **Crypto & Security (19):** `hash` (`sha256`, `sha512`, `md5`, `crc32`), `hmac`, `uuid` (`nanoid`), `jwt-decode`, `totp-gen`, `ed25519-keygen`, `x509-decode`, `password-gen` (`passphrase-gen`, `pin-gen`, `random-string`), `aes-encrypt`, `pii-redact`, `jwt-encode` (`jwt-sign`), `password-hash` (`argon2`, `bcrypt`), `password-strength`, `rsa-keygen`, `csr-gen`, `pem-convert` (`pem-to-der`, `der-to-pem`), `hash-identify`, `luhn-check`, `file-encrypt` (`file-decrypt`)
5. **Images (20):** `image-convert` (`png-to-webp`, `png-to-jpg`, `jpg-to-png`, `webp-to-png`), `image-transform`, `image-filter`, `image-info`, `image-base64`, `favicon-gen`, `exif-strip`, `svg-placeholder`, `image-compress`, `image-text` (`image-text-watermark`), `image-watermark`, `image-frame` (`image-rounded`, `image-circle`), `image-combine` (`image-collage`), `sprite-sheet`, `image-split`, `image-redact` (`image-pixelate`), `image-palette`, `image-compare`, `gif-maker`, `gif-frames`
6. **PDF & Documents (23):** `pdf-merge`, `pdf-split`, `pdf-info`, `pdf-rotate`, `pdf-reorder`, `images-to-pdf`, `pdf-watermark`, `pdf-compress`, `pdf-protect`, `pdf-unlock`, `pdf-header-footer` (`pdf-page-numbers`, `pdf-bates`), `pdf-crop`, `pdf-resize`, `pdf-insert-blank`, `pdf-interleave`, `pdf-nup` (`pdf-booklet`), `pdf-text` (`pdf-to-text`), `pdf-images`, `pdf-attachments`, `pdf-metadata` (`pdf-strip-metadata`), `pdf-fill`, `pdf-flatten`, `text-to-pdf`
7. **Design & Color (15):** `color-convert` (`hex-to-rgb`), `wcag-contrast`, `palette-gen`, `css-gradient`, `box-shadow`, `border-radius`, `clip-path`, `glassmorphism`, `px-to-rem` (`rem-to-px`), `css-clamp` (`fluid-type`), `type-scale`, `color-mix`, `color-blindness`, `svg-optimize` (`svg-minify`), `svg-to-png` (`svg-to-jpg`)
8. **Calculators & Units (20):** `unit-convert`, `timestamp-convert`, `number-base`, `percentage-calc`, `math-stats`, `date-diff` (`age-calc`, `working-days`), `date-add`, `time-zone`, `duration-calc`, `sci-calc` (`calc`), `fraction-calc`, `gcd-lcm`, `prime-check`, `roman-numerals`, `number-to-words`, `random-number` (`dice-roll`), `bmi-calc`, `gpa-calc`, `ratio-calc` (`aspect-ratio`), `quadratic-solver`
9. **Files & Archives (10):** `gzip-codec`, `zip-inspect`, `zip-create` (`zip-encrypt`), `hex-dump`, `zip-extract` (`unzip`), `tar` (`tar-create`, `tar-extract`), `file-split` (`file-join`), `text-encoding` (`line-endings`), `mime-lookup`, `duplicate-files`
10. **Business & Finance (13):** `margin-calc`, `loan-calc`, `invoice-gen` (`receipt-gen`, `quote-gen`), `vat-calc` (`sales-tax`), `discount-calc`, `interest-calc` (`compound-interest`, `simple-interest`), `savings-goal`, `break-even`, `tip-split`, `cagr-calc`, `npv-irr`, `salary-convert`, `barcode`
11. **Social & Marketing (11):** `qr-code` (`wifi-qr`, `vcard-qr`), `utm-builder`, `meta-tags`, `fancy-text`, `char-counter`, `hashtag-format`, `thread-split`, `robots-txt`, `sitemap-xml`, `schema-markup`, `serp-preview`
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

cargo run -p ferriskit-cli --bin fk -- csv-filter people.csv --filter 'age >= 18; city contains os' --sort 'age desc'
cargo run -p ferriskit-cli --bin fk -- csv-join orders.csv customers.csv --key customer_id --kind left
cargo run -p ferriskit-cli --bin fk -- csv-to-sql people.csv --table people --dialect postgres
cargo run -p ferriskit-cli --bin fk -- time-zone -t '2027-07-01 09:00' --from 'New York' --to 'London, Tokyo'
cargo run -p ferriskit-cli --bin fk -- wifi-qr -t 'My Network' --password 'secret' -o wifi.svg

cargo run -p ferriskit-cli --bin fk -- passphrase-gen --count 3
cargo run -p ferriskit-cli --bin fk -- file-encrypt report.pdf --passphrase 'several random words'   # opens with `age -d` too
cargo run -p ferriskit-cli --bin fk -- ip-range-to-cidr -t '10.0.0.5-10.0.0.90'
cargo run -p ferriskit-cli --bin fk -- svg-to-png logo.svg --width 512 -o logo.png
cargo run -p ferriskit-cli --bin fk -- unzip photos.zip                          # unpacks into photos/

cargo run -p ferriskit-cli --bin fk -- pdf-page-numbers -i report.pdf -o numbered.pdf
cargo run -p ferriskit-cli --bin fk -- pdf-fill -i form.pdf                       # list the fields
cargo run -p ferriskit-cli --bin fk -- pdf-fill -i form.pdf --data '{"Name":"Ferris"}' -o filled.pdf
cargo run -p ferriskit-cli --bin fk -- image-compress -i photo.png --target-kb 200 -o photo.jpg

# Web app (Leptos CSR + Tailwind CSS)
npm --prefix crates/web install
trunk serve --config crates/web/Trunk.toml
```
