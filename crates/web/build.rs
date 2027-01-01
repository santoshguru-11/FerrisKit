//! Writes the tool list into the page, so it can show every tool before the tools themselves arrive.
use ferriskit_core::ToolRegistry;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    for path in ["../core", "../engine", "../../Cargo.toml", "../../Cargo.lock", "static/worker.js", "build.rs"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let tools: Vec<_> = ToolRegistry::new().all().iter().map(|t| serde_json::json!({ "meta": t.metadata(), "schema": t.schema() })).collect();
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    std::fs::write(format!("{out}/catalog.json"), serde_json::to_string(&tools).expect("tools are plain data")).expect("OUT_DIR is writable");
    let build = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
    println!("cargo:rustc-env=FERRISKIT_BUILD={build}");
}
