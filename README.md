# FerrisKit (`fk`)

<!-- The MCP Registry checks this line on PyPI. mcp-name: io.github.santoshguru-11/ferriskit -->

**Merge PDFs, shrink photos, convert data and 250 other everyday jobs, without uploading your files anywhere.**

FerrisKit is 254 free tools that run on your own computer. The tools send nothing to a server, and after installing, or opening the web app once, they work without internet.

| You want to | Start here |
|---|---|
| Use it in the browser | **[Open the web app](https://santoshguru-11.github.io/FerrisKit/)**. Nothing to install, no account |
| Use it in a terminal or Python | `pip install ferriskit` |
| Let an AI agent use it | [`uvx ferriskit mcp`](#for-ai-agents) |
| Build it into your program | [Rust](#rust), [Node.js](#nodejs), [Go](#go), [C and C++](#c-and-c) |

## For AI agents

`ferriskit mcp` is an MCP server, so agents such as Claude Code can find and run every tool on your computer. It needs [uv](https://docs.astral.sh/uv/):

```bash
claude mcp add ferriskit -- uvx ferriskit mcp
```

Then ask in plain words, such as "merge these PDFs and add page numbers" or "make this photo a JPEG under 200 KB". Other apps can find it in the [MCP Registry](https://registry.modelcontextprotocol.io) as `io.github.santoshguru-11/ferriskit`, and agents can read [llms.txt](https://santoshguru-11.github.io/FerrisKit/llms.txt).

The files stay on your computer, but the agent sees the text a tool returns, as with anything it reads.

## Python and terminal

```bash
pip install ferriskit
```

```python
import ferriskit

ferriskit.run("pdf-merge", files=["a.pdf", "b.pdf"], output="merged.pdf")
ferriskit.run("json-to-yaml", '{"a": 1}').text
ferriskit.run("image-compress", files="photo.jpg", target_kb=200).files
```

The same tools work in a terminal: `fk pdf-merge a.pdf b.pdf -o merged.pdf`. `fk list` shows them all, and `fk pdf-merge --help` shows one tool's options.

## Rust

```bash
cargo add ferriskit
```

```rust
use ferriskit::{ToolInput, ToolRegistry};

let yaml = ToolRegistry::new().execute("json-to-yaml", ToolInput::from_text(r#"{"a": 1}"#))?;
```

## Node.js

```bash
npm install ferriskit
```

```js
import { run } from "ferriskit";

run("json-to-yaml", { text: '{"a": 1}' }).text;
const merged = run("pdf-merge", { files: ["a.pdf", "b.pdf"] }).files[0].bytes;
```

See [npm/README.md](https://github.com/santoshguru-11/FerrisKit/blob/main/npm/README.md) for more.

## Go

```bash
go get github.com/santoshguru-11/FerrisKit/go@latest
```

```go
yaml, err := ferriskit.Run("json-to-yaml", ferriskit.Input{Text: `{"a": 1}`})
```

See [go/README.md](https://github.com/santoshguru-11/FerrisKit/blob/main/go/README.md) for more.

## C and C++

```cmake
include(FetchContent)
FetchContent_Declare(ferriskit
  URL https://github.com/santoshguru-11/FerrisKit/releases/latest/download/ferriskit-cpp.tar.gz)
FetchContent_MakeAvailable(ferriskit)
target_link_libraries(my_app PRIVATE ferriskit::ferriskit)
```

```cpp
auto yaml = ferriskit::run("json-to-yaml", {R"({"a": 1})"}).text;
```

See [cpp/README.md](https://github.com/santoshguru-11/FerrisKit/blob/main/cpp/README.md) for more.

## All 254 tools

1. **Data & Spreadsheets (28):** `data-convert` (`json-to-yaml`, `yaml-to-json`, `json-to-toml`, `toml-to-json`, `yaml-to-toml`, `toml-to-yaml`, `json-format`), `csv-json` (`csv-to-json`, `json-to-csv`, `csv-to-tsv`), `json-query` (`jsonpath`, `json-flatten`, `json-unflatten`), `json-diff`, `json-schema`, `config-diff` (`yaml-diff`, `toml-diff`), `xml-format`, `base64` (`base64-encode`, `base64-decode`), `url-encode` (`url-decode`, `url-parse`), `csv-clean` (`csv-dedupe`), `csv-sort` (`csv-filter`), `csv-split`, `csv-join`, `csv-transpose`, `csv-pivot` (`csv-group-by`), `csv-diff`, `csv-validate`, `csv-to-sql` (`json-to-sql`), `xml-json` (`xml-to-json`, `json-to-xml`), `ndjson` (`jsonl-to-json`, `json-to-jsonl`), `json5-to-json` (`jsonc-to-json`), `json-schema-gen`, `mock-data`, `xlsx-to-csv`, `csv-columns` (`csv-split-column`, `csv-merge-columns`, `csv-fill`), `csv-stats` (`csv-analyze`), `csv-format` (`csv-align`), `csv-chart` (`csv-line-chart`)
2. **Developer (32):** `regex-test`, `cron-explain`, `sql-format`, `graphql-format`, `html-entities`, `code-minify`, `chmod-calc`, `cidr-calc`, `ipv6-calc`, `semver-check`, `http-snippet`, `http-headers`, `json-to-typescript` (`json-to-ts`), `curl-convert` (`curl-to-python`, `curl-to-fetch`), `base-codec` (`base32-encode`, `base32-decode`, `base58-encode`, `base58-decode`, `text-to-hex`, `hex-to-text`, `text-to-binary`, `binary-to-text`), `string-escape` (`string-unescape`), `unicode-inspect`, `gitignore-gen`, `cidr-split` (`ip-range-to-cidr`), `user-agent`, `docker-to-compose`, `code-format` (`css-format`, `html-format`), `regex-split`, `regex-library`, `github-url`, `ip-convert`, `query-string`, `commit-message`, `branch-name`, `git-commands`, `http-header-info`, `ascii-table`
3. **Text & Writing (21):** `markdown-preview`, `text-diff`, `word-count`, `case-convert`, `line-tools` (`shuffle-lines`), `slugify`, `lorem-ipsum`, `find-replace`, `text-extract` (`extract-emails`, `extract-urls`, `extract-phones`, `extract-numbers`, `extract-hashtags`, `extract-mentions`), `text-clean` (`remove-accents`), `line-join` (`line-split`), `html-to-markdown` (`strip-html`), `markdown-table` (`csv-to-markdown`), `markdown-toc`, `caesar-cipher` (`rot13`), `morse-code` (`morse-decode`), `nato-alphabet`, `letter-frequency` (`word-frequency`), `duplicate-words`, `repeated-phrases`, `show-whitespace`
4. **Crypto & Security (19):** `hash` (`sha256`, `sha512`, `md5`, `crc32`), `hmac`, `uuid` (`nanoid`), `jwt-decode`, `totp-gen`, `ed25519-keygen`, `x509-decode`, `password-gen` (`passphrase-gen`, `pin-gen`, `random-string`), `aes-encrypt`, `pii-redact`, `jwt-encode` (`jwt-sign`), `password-hash` (`argon2`, `bcrypt`), `password-strength`, `rsa-keygen`, `csr-gen`, `pem-convert` (`pem-to-der`, `der-to-pem`), `hash-identify`, `luhn-check`, `file-encrypt` (`file-decrypt`)
5. **Images (29):** `image-convert` (`png-to-webp`, `png-to-jpg`, `jpg-to-png`, `webp-to-png`), `image-transform`, `image-filter`, `image-info`, `image-base64`, `favicon-gen`, `exif-strip`, `svg-placeholder`, `image-compress`, `image-text` (`image-text-watermark`), `image-watermark`, `image-frame` (`image-rounded`, `image-circle`), `image-combine` (`image-collage`), `sprite-sheet`, `image-split`, `image-redact` (`image-pixelate`), `image-palette`, `image-compare`, `gif-maker`, `gif-frames`, `erase-background` (`remove-white-background`, `remove-green-screen`, `signature-extract`), `image-mockup` (`browser-mockup`, `phone-mockup`, `laptop-mockup`, `mac-window`, `windows-window`), `meme-gen`, `social-image` (`instagram-post`, `instagram-story`, `x-post-image`, `x-header`, `linkedin-post`, `linkedin-banner`, `youtube-thumbnail`, `youtube-banner`, `og-image`, `profile-picture`), `image-batch` (`batch-convert`, `batch-resize`, `batch-compress`), `exif-view`, `pixel-art`, `image-ascii`, `text-favicon`
6. **PDF & Documents (27):** `pdf-merge`, `pdf-split`, `pdf-info`, `pdf-rotate`, `pdf-reorder`, `images-to-pdf`, `pdf-watermark`, `pdf-compress`, `pdf-protect`, `pdf-unlock`, `pdf-header-footer` (`pdf-page-numbers`, `pdf-bates`), `pdf-crop`, `pdf-resize`, `pdf-insert-blank`, `pdf-interleave`, `pdf-nup` (`pdf-booklet`), `pdf-text` (`pdf-to-text`), `pdf-images`, `pdf-attachments`, `pdf-metadata` (`pdf-strip-metadata`), `pdf-fill`, `pdf-flatten`, `text-to-pdf`, `pdf-delete-blank`, `pdf-margins` (`pdf-binding-margin`), `pdf-report` (`pdf-fonts`, `pdf-page-sizes`, `pdf-word-count`), `pdf-compare`
7. **Design & Color (26):** `color-convert` (`hex-to-rgb`), `wcag-contrast`, `palette-gen`, `css-gradient`, `box-shadow`, `border-radius`, `clip-path`, `glassmorphism`, `px-to-rem` (`rem-to-px`), `css-clamp` (`fluid-type`), `type-scale`, `color-mix`, `color-blindness`, `svg-optimize` (`svg-minify`), `svg-to-png` (`svg-to-jpg`), `text-shadow`, `neumorphism`, `css-button` (`neo-brutalism`), `css-pattern`, `mesh-gradient`, `svg-blob` (`svg-wave`), `noise-texture`, `css-grid`, `spacing-scale` (`golden-ratio`), `random-color`, `svg-inspect`
8. **Calculators & Units (29):** `unit-convert`, `timestamp-convert`, `number-base`, `percentage-calc`, `math-stats`, `date-diff` (`age-calc`, `working-days`), `date-add`, `time-zone`, `duration-calc`, `sci-calc` (`calc`), `fraction-calc`, `gcd-lcm`, `prime-check`, `roman-numerals`, `number-to-words`, `random-number` (`dice-roll`), `bmi-calc`, `gpa-calc`, `ratio-calc` (`aspect-ratio`), `quadratic-solver`, `unit-price`, `electricity-cost`, `fuel-cost`, `pace-calc`, `weighted-average` (`grade-calc`), `calorie-calc` (`bmr-calc`), `screen-dpi` (`print-size`), `random-pick` (`random-teams`), `date-info` (`week-number`, `day-of-week`)
9. **Files & Archives (10):** `gzip-codec`, `zip-inspect`, `zip-create` (`zip-encrypt`), `hex-dump`, `zip-extract` (`unzip`), `tar` (`tar-create`, `tar-extract`), `file-split` (`file-join`), `text-encoding` (`line-endings`), `mime-lookup`, `duplicate-files`
10. **Business & Finance (19):** `margin-calc`, `loan-calc`, `invoice-gen` (`receipt-gen`, `quote-gen`, `proforma-invoice`, `bill-gen`, `credit-note`, `purchase-order`, `packing-slip`), `vat-calc` (`sales-tax`), `discount-calc`, `interest-calc` (`compound-interest`, `simple-interest`), `savings-goal`, `break-even`, `tip-split`, `cagr-calc`, `npv-irr`, `salary-convert`, `barcode`, `ad-metrics` (`cpm-calc`, `cpc-calc`, `ctr-calc`, `roas-calc`, `conversion-rate`), `commission-calc`, `freelance-rate`, `timesheet` (`invoice-hours`), `expense-report`, `inflation-calc` (`rule-of-72`)
11. **Social & Marketing (12):** `qr-code` (`wifi-qr`, `vcard-qr`), `utm-builder`, `meta-tags`, `fancy-text` (`fancy-to-plain`), `char-counter`, `hashtag-format`, `thread-split`, `robots-txt`, `sitemap-xml`, `schema-markup`, `serp-preview`, `caption-format` (`line-breaks`)
12. **Audio & Media (2):** `wav-synth`, `wav-inspect`

## Development

Everything is written in Rust. The tools are in `crates/core`, and the web app, the `fk` command and every package use them from there. `src-tauri` holds a desktop app that is not released yet.

After adding or changing a tool, refresh the guide for AI agents:

```bash
cargo run -p ferriskit-cli -- list --markdown > crates/web/static/llms.txt
```

```bash
cargo check --workspace
cargo check --target wasm32-unknown-unknown -p ferriskit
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
cargo run -p ferriskit-cli --bin fk -- exif-view photo.jpg                       # shows the camera and the place
cargo run -p ferriskit-cli --bin fk -- batch-resize *.jpg --max-side 1600 -o small/
cargo run -p ferriskit-cli --bin fk -- browser-mockup screenshot.png --title example.com -o framed.png
cargo run -p ferriskit-cli --bin fk -- pdf-compare old.pdf new.pdf

# Web app (Leptos CSR + Tailwind CSS)
npm --prefix crates/web install
trunk serve --config crates/web/Trunk.toml
```
