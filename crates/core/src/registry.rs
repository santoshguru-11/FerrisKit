use crate::tool::{Tool, ToolAlias, ToolCategory, ToolError, ToolInput, ToolMetadata, ToolOutput};
#[cfg(feature = "tools")]
use crate::tools;

/// Central auto-registration registry shared across Web (WASM), Desktop (Tauri v2), and CLI (`fk`).
pub struct ToolRegistry {
    tools: Vec<Box<dyn Tool>>,
}

#[cfg(feature = "tools")]
impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolRegistry {
    /// Creates a registry from a given list of tools.
    pub fn with_tools(tools: Vec<Box<dyn Tool>>) -> Self {
        Self { tools }
    }

    /// Creates a registry pre-populated with all built-in FerrisKit tools.
    #[cfg(feature = "tools")]
    pub fn new() -> Self {
        Self {
            tools: tools::builtin_tools(),
        }
    }

    pub fn all(&self) -> &[Box<dyn Tool>] {
        &self.tools
    }

    pub fn metadata_list(&self) -> Vec<ToolMetadata> {
        self.tools.iter().map(|t| t.metadata()).collect()
    }

    pub fn by_category(&self, category: ToolCategory) -> Vec<&dyn Tool> {
        self.tools
            .iter()
            .filter(|t| t.metadata().category == category)
            .map(|t| t.as_ref())
            .collect()
    }

    /// Finds a tool by its primary ID or any registered alias, returning the tool and optional alias presets.
    pub fn resolve(&self, id_or_alias: &str) -> Option<(&dyn Tool, Option<ToolAlias>)> {
        let needle = id_or_alias.trim();
        for tool in &self.tools {
            let meta = tool.metadata();
            if meta.id == needle {
                return Some((tool.as_ref(), None));
            }
            for alias in meta.aliases {
                if alias.id == needle {
                    return Some((tool.as_ref(), Some(alias.clone())));
                }
            }
        }
        None
    }

    pub fn get(&self, id: &str) -> Option<&dyn Tool> {
        self.resolve(id).map(|(t, _)| t)
    }

    /// Executes a tool by ID or alias, merging any alias preset parameters without overriding caller overrides.
    pub fn execute(&self, id_or_alias: &str, mut input: ToolInput) -> Result<ToolOutput, ToolError> {
        let (tool, alias) = self.resolve(id_or_alias).ok_or_else(|| {
            ToolError::InvalidInput(format!("unknown tool `{id_or_alias}`"))
        })?;

        if let Some(alias) = alias {
            for (k, v) in alias.preset_params {
                input
                    .params
                    .entry((*k).to_string())
                    .or_insert_with(|| (*v).to_string());
            }
        }

        tool.execute(input)
    }

    /// Case-insensitive search across tool IDs, names, descriptions, categories, aliases, and keywords.
    pub fn search(&self, query: &str) -> Vec<&dyn Tool> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.tools.iter().map(|t| t.as_ref()).collect();
        }
        self.tools
            .iter()
            .filter(|t| {
                let m = t.metadata();
                m.id.to_ascii_lowercase().contains(&q)
                    || m.name.to_ascii_lowercase().contains(&q)
                    || m.description.to_ascii_lowercase().contains(&q)
                    || m.category.label().to_ascii_lowercase().contains(&q)
                    || m.keywords.iter().any(|k| k.to_ascii_lowercase().contains(&q))
                    || m.aliases.iter().any(|a| a.id.to_ascii_lowercase().contains(&q))
            })
            .map(|t| t.as_ref())
            .collect()
    }
}
