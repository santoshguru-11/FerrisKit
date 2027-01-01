#![cfg_attr(feature = "tools", doc = include_str!("../README.md"))]

pub mod registry;
pub mod tool;
#[cfg(feature = "tools")]
pub mod tools;

pub use registry::ToolRegistry;
pub use tool::{
    FieldKind, FieldSpec, FilePayload, Tool, ToolAlias, ToolCategory, ToolError, ToolInput,
    ToolMetadata, ToolOutput, ToolSchema,
};
