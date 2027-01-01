//! The names and options of every tool, without the tools. See `build.rs`.
use ferriskit_core::{Tool, ToolAlias, ToolCategory, ToolError, ToolInput, ToolMetadata, ToolOutput, ToolRegistry, ToolSchema};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Entry {
    meta: Meta,
    schema: ToolSchema,
}

#[derive(Deserialize)]
struct Meta {
    id: String,
    name: String,
    category: ToolCategory,
    description: String,
    keywords: Vec<String>,
    aliases: Vec<Alias>,
    supports_stdin: bool,
    heavy_native: bool,
    sample_input: String,
}

#[derive(Deserialize)]
struct Alias {
    id: String,
    description: String,
    preset_params: Vec<(String, String)>,
}

struct Listed {
    meta: ToolMetadata,
    schema: ToolSchema,
}

impl Tool for Listed {
    fn metadata(&self) -> ToolMetadata {
        self.meta.clone()
    }
    fn schema(&self) -> ToolSchema {
        self.schema.clone()
    }
    fn execute(&self, _: ToolInput) -> Result<ToolOutput, ToolError> {
        Err(ToolError::ProcessingError("tools run in the background worker".into()))
    }
}

/// Read once and kept for as long as the page is open, so leaking is fine.
fn keep(s: String) -> &'static str {
    s.leak()
}

pub fn registry() -> &'static ToolRegistry {
    static LIST: OnceLock<ToolRegistry> = OnceLock::new();
    LIST.get_or_init(|| {
        let entries: Vec<Entry> = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/catalog.json"))).expect("build.rs writes this list");
        ToolRegistry::with_tools(entries.into_iter().map(|e| {
            let m = e.meta;
            let alias = |a: Alias| ToolAlias {
                id: keep(a.id),
                description: keep(a.description),
                preset_params: a.preset_params.into_iter().map(|(k, v)| (keep(k), keep(v))).collect::<Vec<_>>().leak(),
            };
            let meta = ToolMetadata {
                id: keep(m.id),
                name: keep(m.name),
                category: m.category,
                description: keep(m.description),
                keywords: m.keywords.into_iter().map(keep).collect::<Vec<_>>().leak(),
                aliases: m.aliases.into_iter().map(alias).collect::<Vec<_>>().leak(),
                supports_stdin: m.supports_stdin,
                heavy_native: m.heavy_native,
                sample_input: keep(m.sample_input),
            };
            Box::new(Listed { meta, schema: e.schema }) as Box<dyn Tool>
        }).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::registry;

    #[test]
    fn list_matches_the_tools() {
        assert_eq!(registry().all().len(), 254);
        let (tool, alias) = registry().resolve("pdf-fonts").unwrap();
        assert_eq!((tool.metadata().id, alias.unwrap().preset_params), ("pdf-report", &[("show", "fonts")][..]));
        assert!(!tool.schema().inputs.is_empty());
    }
}
