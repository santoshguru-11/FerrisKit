use crate::catalog::registry;
use crate::runtime::is_tauri_desktop;
use ferriskit_core::{FilePayload};
use leptos::prelude::*;
use serde::{de::DeserializeOwned, Serialize};

pub const KEY_FAVORITES: &str = "ferriskit.favorites";
pub const KEY_RECENT: &str = "ferriskit.recent";
pub const KEY_THEME: &str = "ferriskit.theme";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppRoute {
    Home,
    Favorites,
    Recent,
    Settings,
    /// How AI agents can use FerrisKit. Opens with `?view=ai`.
    Agents,
    Tool(String),
}

#[derive(Clone, Copy)]
pub struct AppState {
    pub route: RwSignal<AppRoute>,
    pub favorites: RwSignal<Vec<String>>,
    pub recent: RwSignal<Vec<String>>,
    pub dark_mode: RwSignal<bool>,
    pub sidebar_collapsed: RwSignal<bool>,
    pub mobile_menu_open: RwSignal<bool>,
    pub palette_open: RwSignal<bool>,
    pub drag_active: RwSignal<bool>,
    pub pending_files: RwSignal<Vec<FilePayload>>,
    pub pending_text: RwSignal<Option<String>>,
    pub status_text: RwSignal<String>,
    pub status_ok: RwSignal<bool>,
    pub toast: RwSignal<Option<String>>,
    pub is_tauri: bool,
}

fn search() -> String {
    web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()
}

/// Keeps the address in step with the AI view, so it can be shared.
pub fn show_in_address(agents: bool) {
    if agents == search().contains("view=ai") {
        return;
    }
    if let Some((window, path)) = web_sys::window().and_then(|w| w.location().pathname().ok().map(|p| (w, p))) {
        let address = if agents { format!("{path}?view=ai") } else { path };
        let _ = window.history().and_then(|h| h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&address)));
    }
}

impl AppState {
    pub fn new() -> Self {
        let initial_favs: Vec<String> = load_storage(KEY_FAVORITES)
            .unwrap_or_else(|| vec!["data-convert".into(), "hash".into()]);
        let initial_recent: Vec<String> = load_storage(KEY_RECENT)
            .unwrap_or_else(|| vec!["data-convert".into(), "markdown-preview".into(), "pdf-merge".into()]);
        let initial_dark: bool = load_storage::<String>(KEY_THEME)
            .map(|t| t == "dark")
            .unwrap_or(false);

        apply_dark_class(initial_dark);

        let tool_count = registry().all().len();
        Self {
            route: RwSignal::new(if search().contains("view=ai") { AppRoute::Agents } else { AppRoute::Home }),
            favorites: RwSignal::new(initial_favs),
            recent: RwSignal::new(initial_recent),
            dark_mode: RwSignal::new(initial_dark),
            sidebar_collapsed: RwSignal::new(false),
            mobile_menu_open: RwSignal::new(false),
            palette_open: RwSignal::new(false),
            drag_active: RwSignal::new(false),
            pending_files: RwSignal::new(Vec::new()),
            pending_text: RwSignal::new(None),
            status_text: RwSignal::new(format!(
                "Ready · {tool_count} pure-Rust tools across 12 categories"
            )),
            status_ok: RwSignal::new(true),
            toast: RwSignal::new(None),
            is_tauri: is_tauri_desktop(),
        }
    }

    pub fn open_home(&self) {
        self.route.set(AppRoute::Home);
        self.mobile_menu_open.set(false);
        let n = registry().all().len();
        self.set_status(format!("Ready · {n} pure-Rust tools across 12 categories"), true);
    }

    pub fn open_agents(&self) {
        self.route.set(AppRoute::Agents);
        self.mobile_menu_open.set(false);
        self.set_status("AI agents can run every tool on your own computer", true);
    }

    pub fn open_settings(&self) {
        self.route.set(AppRoute::Settings);
        self.mobile_menu_open.set(false);
        self.set_status("Settings & local data management (stored strictly on this device)", true);
    }

    pub fn open_tool(&self, tool_id: &str) {
        let id = tool_id.to_string();
        self.route.set(AppRoute::Tool(id.clone()));
        self.mobile_menu_open.set(false);
        self.recent.update(|list| {
            list.retain(|x| x != &id);
            list.insert(0, id.clone());
            list.truncate(8);
            save_storage(KEY_RECENT, list);
        });
    }

    pub fn take_pending_files(&self) -> Vec<FilePayload> {
        let mut taken = Vec::new();
        self.pending_files.update(|v| {
            std::mem::swap(v, &mut taken);
        });
        taken
    }

    pub fn take_pending_text(&self) -> Option<String> {
        let mut taken = None;
        self.pending_text.update(|v| {
            taken = v.take();
        });
        taken
    }

    /// Auto-detects dropped file type(s) by extension + magic bytes and routes directly into the right tool.
    pub fn route_dropped_files(&self, files: Vec<FilePayload>) {
        if files.is_empty() {
            return;
        }
        let first = &files[0];
        let ext = first
            .name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        let bytes = &first.bytes;

        let is_pdf = ext == "pdf" || bytes.starts_with(b"%PDF-");
        let is_image = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp")
            || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
            || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP");

        if is_pdf {
            let target = if files.len() >= 2 { "pdf-merge" } else { "pdf-split" };
            let count = files.len();
            self.pending_files.set(files);
            self.open_tool(target);
            self.show_toast(format!("Routed {count} PDF file(s) to {target}"));
            return;
        }
        if is_image {
            let target = if files.len() >= 2 { "images-to-pdf" } else { "image-convert" };
            let count = files.len();
            self.pending_files.set(files);
            self.open_tool(target);
            self.show_toast(format!("Routed {count} image(s) to {target}"));
            return;
        }
        if ext == "zip" || bytes.starts_with(b"PK\x03\x04") {
            self.pending_files.set(files);
            self.open_tool("zip-inspect");
            self.show_toast("Routed ZIP archive to ZIP Inspector");
            return;
        }
        if ext == "gz" || bytes.starts_with(b"\x1F\x8B") {
            self.pending_files.set(files);
            self.open_tool("gzip-codec");
            self.show_toast("Routed Gzip file to Gzip Codec");
            return;
        }
        if ext == "wav" || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE") {
            self.pending_files.set(files);
            self.open_tool("wav-inspect");
            self.show_toast("Routed WAV audio to WAV Inspector");
            return;
        }
        if matches!(ext.as_str(), "pem" | "crt" | "cer" | "der") {
            self.pending_files.set(files);
            self.open_tool("x509-decode");
            self.show_toast("Routed certificate to X.509 Decoder");
            return;
        }

        // Text-based formats -> decode UTF-8 and pre-populate text workspace.
        if let Ok(text) = String::from_utf8(bytes.clone()) {
            let target = match ext.as_str() {
                "json" | "yaml" | "yml" | "toml" => Some("data-convert"),
                "csv" | "tsv" => Some("csv-json"),
                "md" | "markdown" => Some("markdown-preview"),
                "xml" | "svg" => Some("xml-format"),
                "sql" => Some("sql-format"),
                "graphql" | "gql" => Some("graphql-format"),
                _ => None,
            };
            if let Some(tid) = target {
                self.pending_text.set(Some(text));
                self.open_tool(tid);
                self.show_toast(format!("Opened {} in {tid}", first.name));
                return;
            }
        }

        // Fallback: inspect raw bytes in Hex Viewer & Magic-Byte Detector.
        self.pending_files.set(files);
        self.open_tool("hex-dump");
        self.show_toast("Opened binary file in Hex Viewer");
    }

    /// Auto-detects clipboard text pasted on the Dashboard (`Ctrl+V` / `Cmd+V`) and opens the best tool.
    pub fn route_pasted_text(&self, raw: String) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let target = if trimmed.contains("-----BEGIN CERTIFICATE-----") {
            "x509-decode"
        } else if trimmed.starts_with("eyJ") && trimmed.split('.').count() == 3 {
            "jwt-decode"
        } else if trimmed.starts_with('{') || trimmed.starts_with('[') {
            "data-convert"
        } else if trimmed.starts_with('#') && (trimmed.len() == 4 || trimmed.len() == 7) {
            "color-convert"
        } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            if trimmed.contains("utm_") { "utm-builder" } else { "qr-code" }
        } else if trimmed.contains(':') && trimmed.contains('/') && !trimmed.contains(' ') {
            "ipv6-calc"
        } else if trimmed.contains('.') && trimmed.contains('/') && !trimmed.contains(' ') && trimmed.len() <= 20 {
            "cidr-calc"
        } else if trimmed.starts_with('<') && trimmed.ends_with('>') {
            "xml-format"
        } else {
            "word-count"
        };

        self.pending_text.set(Some(raw));
        self.open_tool(target);
        self.show_toast(format!("Pasted input routed to {target}"));
    }

    pub fn toggle_favorite(&self, tool_id: &str, tool_name: &str) {
        let id = tool_id.to_string();
        let mut added = false;
        self.favorites.update(|list| {
            if let Some(pos) = list.iter().position(|x| x == &id) {
                list.remove(pos);
            } else {
                list.insert(0, id.clone());
                added = true;
            }
            save_storage(KEY_FAVORITES, list);
        });
        let msg = if added {
            format!("Added {tool_name} to favorites")
        } else {
            format!("Removed {tool_name} from favorites")
        };
        self.show_toast(msg);
    }

    pub fn is_favorite(&self, tool_id: &str) -> bool {
        self.favorites.with(|list| list.iter().any(|x| x == tool_id))
    }

    pub fn set_theme(&self, dark: bool) {
        self.dark_mode.set(dark);
        apply_dark_class(dark);
        let label = if dark { "dark" } else { "light" };
        save_storage(KEY_THEME, &label.to_string());
    }

    pub fn toggle_theme(&self) {
        self.set_theme(!self.dark_mode.get_untracked());
    }

    pub fn clear_recent(&self) {
        self.recent.set(Vec::new());
        save_storage(KEY_RECENT, &Vec::<String>::new());
        self.show_toast("Cleared recent tools history");
    }

    pub fn reset_favorites(&self) {
        let defaults = vec!["data-convert".to_string(), "hash".to_string()];
        self.favorites.set(defaults.clone());
        save_storage(KEY_FAVORITES, &defaults);
        self.show_toast("Reset favorites to defaults");
    }

    pub fn erase_all_local_data(&self) {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = storage.remove_item(KEY_FAVORITES);
            let _ = storage.remove_item(KEY_RECENT);
            let _ = storage.remove_item(KEY_THEME);
        }
        self.favorites.set(Vec::new());
        self.recent.set(Vec::new());
        self.dark_mode.set(false);
        apply_dark_class(false);
        self.show_toast("Erased all FerrisKit localStorage data");
    }

    pub fn local_storage_bytes(&self) -> (usize, usize) {
        let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
            return (0, 0);
        };
        let mut count = 0usize;
        let mut bytes = 0usize;
        for key in [KEY_FAVORITES, KEY_RECENT, KEY_THEME] {
            if let Ok(Some(val)) = storage.get_item(key) {
                count += 1;
                bytes += key.len() + val.len();
            }
        }
        (count, bytes)
    }

    pub fn set_status(&self, text: impl Into<String>, ok: bool) {
        self.status_text.set(text.into());
        self.status_ok.set(ok);
    }

    pub fn show_toast(&self, msg: impl Into<String>) {
        let text = msg.into();
        self.toast.set(Some(text.clone()));
        let toast_sig = self.toast;
        let expected = text;
        wasm_bindgen_futures::spawn_local(async move {
            crate::runtime::sleep(2200).await;
            if toast_sig.get_untracked().as_deref() == Some(expected.as_str()) {
                toast_sig.set(None);
            }
        });
    }
}

fn apply_dark_class(dark: bool) {
    if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
        if let Some(el) = doc.document_element() {
            let classes = el.class_list();
            if dark {
                let _ = classes.add_1("dark");
            } else {
                let _ = classes.remove_1("dark");
            }
        }
    }
}

fn load_storage<T: DeserializeOwned>(key: &str) -> Option<T> {
    let storage = web_sys::window()?.local_storage().ok()??;
    let raw = storage.get_item(key).ok()??;
    serde_json::from_str(&raw).ok()
}

fn save_storage<T: Serialize>(key: &str, value: &T) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        if let Ok(json) = serde_json::to_string(value) {
            let _ = storage.set_item(key, &json);
        }
    }
}
