use crate::runtime::is_tauri_desktop;
use leptos::prelude::*;
use serde::{de::DeserializeOwned, Serialize};

const KEY_FAVORITES: &str = "ferriskit.favorites";
const KEY_RECENT: &str = "ferriskit.recent";
const KEY_THEME: &str = "ferriskit.theme";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppRoute {
    Home,
    Favorites,
    Recent,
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
    pub status_text: RwSignal<String>,
    pub status_ok: RwSignal<bool>,
    pub toast: RwSignal<Option<String>>,
    pub is_tauri: bool,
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

        Self {
            route: RwSignal::new(AppRoute::Home),
            favorites: RwSignal::new(initial_favs),
            recent: RwSignal::new(initial_recent),
            dark_mode: RwSignal::new(initial_dark),
            sidebar_collapsed: RwSignal::new(false),
            mobile_menu_open: RwSignal::new(false),
            palette_open: RwSignal::new(false),
            status_text: RwSignal::new(format!(
                "Ready · {} pure-Rust tools across 12 categories",
                ferriskit_core::ToolRegistry::new().all().len()
            )),
            status_ok: RwSignal::new(true),
            toast: RwSignal::new(None),
            is_tauri: is_tauri_desktop(),
        }
    }

    pub fn open_home(&self) {
        self.route.set(AppRoute::Home);
        self.mobile_menu_open.set(false);
        self.set_status(
            format!(
                "Ready · {} pure-Rust tools across 12 categories",
                ferriskit_core::ToolRegistry::new().all().len()
            ),
            true,
        );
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

    pub fn toggle_theme(&self) {
        let next = !self.dark_mode.get_untracked();
        self.dark_mode.set(next);
        apply_dark_class(next);
        let label = if next { "dark" } else { "light" };
        save_storage(KEY_THEME, &label.to_string());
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
            let promise = js_sys::Promise::new(&mut |resolve, _| {
                if let Some(win) = web_sys::window() {
                    let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 2200);
                }
            });
            let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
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
