# FerrisKit

254 offline tools for PDFs, images, data, text and more, in pure Rust. Nothing is uploaded, and it also builds for `wasm32-unknown-unknown`.

```rust
use ferriskit::{FilePayload, ToolInput, ToolRegistry};

fn main() -> Result<(), ferriskit::ToolError> {
    let kit = ToolRegistry::new();

    let yaml = kit.execute("json-to-yaml", ToolInput::from_text(r#"{"a": 1}"#))?;
    assert_eq!(yaml.text.unwrap().trim(), "a: 1");

    // Files go in and come out as bytes. Options are text.
    let page = kit.execute("text-to-pdf", ToolInput::from_text("Hello").with_param("page_size", "a4"))?;
    let pages = ToolInput::default().with_file(page.files[0].clone()).with_file(page.files[0].clone());
    let merged: &FilePayload = &kit.execute("pdf-merge", pages)?.files[0];
    assert!(merged.bytes.starts_with(b"%PDF"));
    Ok(())
}
```

`kit.search("pdf")` finds tools, and `kit.get("pdf-merge").unwrap().schema()` lists a tool's options.

The full list of tools, the `fk` command, the Python package and the MCP server for AI agents are at
[github.com/santoshguru-11/FerrisKit](https://github.com/santoshguru-11/FerrisKit). To try the tools in a browser, open the
[web app](https://santoshguru-11.github.io/FerrisKit/).
