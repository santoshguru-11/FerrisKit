use crate::catalog::registry;
use crate::components::command_palette::CommandPalette;
use crate::components::dashboard::{DashboardView, ToolCollectionView};
use crate::components::settings::SettingsView;
use crate::components::sidebar::{category_badge_classes, Sidebar};
use crate::components::tool_view::ToolWorkspace;
use crate::runtime::read_web_files;
use crate::components::agents::AgentsView;
use crate::state::{show_in_address, AppRoute, AppState};
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{ClipboardEvent, DragEvent};

#[component]
pub fn App() -> impl IntoView {
    let state = AppState::new();
    let all_tools = registry().metadata_list();
    let header_tools = all_tools.clone();

    Effect::new(move |_| show_in_address(state.route.get() == AppRoute::Agents));

    // Global Ctrl+V / Cmd+V paste-to-route on the Dashboard when not typing in an input/textarea.
    Effect::new(move |_| {
        let Some(win) = web_sys::window() else { return; };
        let cb = Closure::<dyn FnMut(ClipboardEvent)>::new(move |ev: ClipboardEvent| {
            if state.route.get_untracked() != AppRoute::Home || state.palette_open.get_untracked() {
                return;
            }
            if let Some(active) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.active_element())
            {
                let tag = active.tag_name().to_ascii_uppercase();
                if matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT") {
                    return;
                }
            }
            if let Some(dt) = ev.clipboard_data() {
                if let Some(files) = dt.files() {
                    if files.length() > 0 {
                        ev.prevent_default();
                        let mut picked = Vec::new();
                        for i in 0..files.length() {
                            if let Some(f) = files.get(i) {
                                picked.push(f);
                            }
                        }
                        wasm_bindgen_futures::spawn_local(async move {
                            let (loaded, problem) = read_web_files(picked).await;
                            if !loaded.is_empty() {
                                state.route_dropped_files(loaded);
                            }
                            if let Some(problem) = problem {
                                state.set_status(problem, false);
                            }
                        });
                        return;
                    }
                }
                if let Ok(txt) = dt.get_data("text/plain") {
                    if !txt.trim().is_empty() {
                        ev.prevent_default();
                        state.route_pasted_text(txt);
                    }
                }
            }
        });
        let _ = win.add_event_listener_with_callback("paste", cb.as_ref().unchecked_ref());
        cb.forget();
    });

    let on_dragover = move |ev: DragEvent| {
        ev.prevent_default();
        if !state.drag_active.get_untracked() {
            state.drag_active.set(true);
        }
    };

    let on_drop = move |ev: DragEvent| {
        ev.prevent_default();
        state.drag_active.set(false);
        if let Some(dt) = ev.data_transfer() {
            if let Some(list) = dt.files() {
                let len = list.length();
                if len > 0 {
                    let mut picked = Vec::new();
                    for i in 0..len {
                        if let Some(f) = list.get(i) {
                            picked.push(f);
                        }
                    }
                    wasm_bindgen_futures::spawn_local(async move {
                        let (loaded, problem) = read_web_files(picked).await;
                        if !loaded.is_empty() {
                            state.route_dropped_files(loaded);
                        }
                        if let Some(problem) = problem {
                            state.set_status(problem, false);
                        }
                    });
                }
            }
        }
    };

    view! {
        <div
            class="flex min-h-screen w-full bg-[#F7F6F2] text-[#1A1917] dark:bg-[#141311] dark:text-[#F5F3EE]"
            on:dragover=on_dragover
            on:drop=on_drop
        >
            <Sidebar state=state />

            <div class="flex-1 flex flex-col min-w-0 min-h-screen">
                // Sticky Top Header Bar
                <header class="sticky top-0 z-20 h-14 px-4 sm:px-6 flex items-center justify-between gap-3 border-b border-stone-200 dark:border-stone-800 bg-[#F7F6F2]/95 dark:bg-[#141311]/95 backdrop-blur shrink-0">
                    <div class="flex items-center gap-3 min-w-0">
                        <button
                            title="Open navigation"
                            class="md:hidden w-8 h-8 flex items-center justify-center rounded-lg border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#1E1D1A]"
                            on:click=move |_| state.mobile_menu_open.set(true)
                        >
                            "☰"
                        </button>

                        {move || match state.route.get() {
                            AppRoute::Home => view! {
                                <div class="flex items-center gap-2 min-w-0">
                                    <span class="font-semibold text-sm">"Dashboard"</span>
                                    <span class="hidden sm:inline text-stone-300 dark:text-stone-700">"|"</span>
                                    <button
                                        class="hidden sm:flex items-center gap-1.5 text-xs text-stone-500 hover:text-stone-900 dark:hover:text-stone-100"
                                        on:click=move |_| state.palette_open.set(true)
                                    >
                                        <kbd class="px-1.5 py-0.5 rounded border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] font-mono">"⌘K"</kbd>
                                        <span>"search"</span>
                                    </button>
                                </div>
                            }.into_any(),
                            AppRoute::Favorites => view! { <span class="font-semibold text-sm">"Favorites"</span> }.into_any(),
                            AppRoute::Recent => view! { <span class="font-semibold text-sm">"Recent Tools"</span> }.into_any(),
                            AppRoute::Agents => view! { <span class="font-semibold text-sm">"For AI agents"</span> }.into_any(),
                            AppRoute::Settings => view! { <span class="font-semibold text-sm">"Settings"</span> }.into_any(),
                            AppRoute::Tool(id) => {
                                if let Some(meta) = header_tools.iter().find(|t| t.id == id).cloned() {
                                    let badge = category_badge_classes(meta.category);
                                    let tid = meta.id;
                                    let tname = meta.name;
                                    let cli_cmd = meta.aliases.first().map(|a| a.id).unwrap_or(meta.id);
                                    view! {
                                        <div class="flex items-center gap-2.5 min-w-0">
                                            <span class=format!("w-7 h-7 rounded-md flex items-center justify-center font-bold font-mono text-[11px] shrink-0 {badge}")>
                                                {meta.category.icon()}
                                            </span>
                                            <div class="min-w-0">
                                                <div class="flex items-center gap-1.5 text-xs text-stone-500 dark:text-stone-400">
                                                    <button class="hover:text-stone-900 dark:hover:text-stone-100" on:click=move |_| state.open_home()>"Home"</button>
                                                    <span>"/"</span>
                                                    <span class="truncate">{meta.category.label()}</span>
                                                </div>
                                                <div class="flex items-center gap-2">
                                                    <h1 class="font-bold text-sm truncate">{tname}</h1>
                                                    <button
                                                        title="Toggle favorite"
                                                        class=move || {
                                                            if state.is_favorite(tid) {
                                                                "text-xs px-1.5 py-0.5 rounded border border-stone-200 dark:border-stone-700 text-amber-500"
                                                            } else {
                                                                "text-xs px-1.5 py-0.5 rounded border border-stone-200 dark:border-stone-700 text-stone-400 hover:text-amber-500"
                                                            }
                                                        }
                                                        on:click=move |_| state.toggle_favorite(tid, tname)
                                                    >
                                                        {move || if state.is_favorite(tid) { "★" } else { "☆" }}
                                                    </button>
                                                    <span class="hidden lg:inline-flex px-2 py-0.5 rounded border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] font-mono text-xs text-stone-500">
                                                        "$ fk " {cli_cmd}
                                                    </span>
                                                </div>
                                            </div>
                                        </div>
                                    }.into_any()
                                } else {
                                    view! { <span class="font-semibold text-sm">"Tool"</span> }.into_any()
                                }
                            }
                        }}
                    </div>

                    <div class="flex items-center gap-2 shrink-0">
                        <div role="group" aria-label="Who is this page for?" class="inline-flex p-0.5 rounded-lg bg-white dark:bg-[#1E1D1A] border border-stone-200 dark:border-stone-700 text-xs">
                            {[("Human", false), ("AI", true)].map(|(label, agents)| {
                                let active = move || (state.route.get() == AppRoute::Agents) == agents;
                                view! {
                                    <button
                                        aria-pressed=move || active().to_string()
                                        class=move || if active() { "px-2.5 py-0.5 rounded-md font-semibold bg-orange-600 text-white" } else { "px-2.5 py-0.5 rounded-md font-medium text-stone-600 dark:text-stone-400" }
                                        on:click=move |_| if !active() { if agents { state.open_agents() } else { state.open_home() } }
                                    >
                                        {label}
                                    </button>
                                }
                            })}
                        </div>
                        <span class="hidden sm:inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-medium bg-emerald-500/15 text-emerald-700 dark:text-emerald-400 border border-emerald-500/25">
                            <span class="w-2 h-2 rounded-full bg-emerald-500"></span>
                            {if state.is_tauri { "Local · Native" } else { "Local · WASM" }}
                        </span>
                        <button
                            id="theme-toggle-btn"
                            title="Toggle light/dark theme"
                            class="px-2.5 py-1 rounded-lg border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] text-xs font-medium hover:border-orange-500 transition-colors"
                            on:click=move |_| state.toggle_theme()
                        >
                            {move || if state.dark_mode.get() { "☀ Light" } else { "☾ Dark" }}
                        </button>
                        <button
                            id="header-settings-btn"
                            title="Settings & local data"
                            class="px-2.5 py-1 rounded-lg border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] text-xs font-medium hover:border-orange-500 transition-colors"
                            on:click=move |_| state.open_settings()
                        >
                            "⚙"
                        </button>
                    </div>
                </header>

                // Main Content Area
                <main class="flex-1 p-4 sm:p-6 max-w-6xl w-full mx-auto min-w-0">
                    {move || match state.route.get() {
                        AppRoute::Home => view! { <DashboardView state=state /> }.into_any(),
                        AppRoute::Favorites => view! {
                            <ToolCollectionView
                                title="Pinned Favorites"
                                ids=Signal::derive(move || state.favorites.get())
                                state=state
                            />
                        }.into_any(),
                        AppRoute::Recent => view! {
                            <ToolCollectionView
                                title="Recent Tools"
                                ids=Signal::derive(move || state.recent.get())
                                state=state
                            />
                        }.into_any(),
                        AppRoute::Agents => view! { <AgentsView state=state /> }.into_any(),
                        AppRoute::Settings => view! { <SettingsView state=state /> }.into_any(),
                        AppRoute::Tool(id) => view! { <ToolWorkspace tool_id=id state=state /> }.into_any(),
                    }}
                </main>

                // Persistent Bottom Status Bar
                <footer class="sticky bottom-0 z-10 px-4 sm:px-6 py-2 border-t border-stone-200 dark:border-stone-800 bg-[#F2F0EA] dark:bg-[#191815] flex flex-wrap items-center justify-between gap-2 text-xs text-stone-500 dark:text-stone-400 shrink-0">
                    <div id="status-bar-text" class="flex items-center gap-2 min-w-0">
                        <span class=move || {
                            if state.status_ok.get() {
                                "w-2 h-2 rounded-full bg-emerald-500 shrink-0"
                            } else {
                                "w-2 h-2 rounded-full bg-rose-500 shrink-0"
                            }
                        }></span>
                        <span class="truncate">{move || state.status_text.get()}</span>
                    </div>
                    <div class="font-mono">
                        {if state.is_tauri {
                            "Runs natively via Tauri v2 · nothing uploaded"
                        } else {
                            "Runs locally in Rust WASM · offline PWA ready"
                        }}
                    </div>
                </footer>
            </div>

            <CommandPalette state=state />

            // Global Drag-and-Drop Overlay
            <Show when=move || state.drag_active.get()>
                <div
                    class="fixed inset-0 z-50 bg-orange-600/20 backdrop-blur-sm flex items-center justify-center p-6"
                    on:dragleave=move |_| state.drag_active.set(false)
                    on:click=move |_| state.drag_active.set(false)
                >
                    <div class="pointer-events-none rounded-2xl border-2 border-dashed border-orange-500 bg-white dark:bg-[#1E1D1A] px-10 py-8 text-center shadow-2xl space-y-2">
                        <div class="text-lg font-bold text-orange-600 dark:text-orange-400">"Drop file(s) anywhere"</div>
                        <div class="text-xs text-stone-600 dark:text-stone-400">
                            "FerrisKit auto-detects PNG, JPEG, WebP, PDF, ZIP, Gzip, WAV, PEM, JSON, YAML, TOML, CSV & more — 100% locally."
                        </div>
                    </div>
                </div>
            </Show>

            // Toast Overlay
            <Show when=move || state.toast.get().is_some()>
                <div class="fixed bottom-12 right-5 z-50 px-3.5 py-2 rounded-lg bg-[#1A1917] text-[#F7F6F2] dark:bg-[#F5F3EE] dark:text-[#141311] text-xs font-medium shadow-lg">
                    {move || state.toast.get().unwrap_or_default()}
                </div>
            </Show>
        </div>
    }
}
