use crate::components::command_palette::CommandPalette;
use crate::components::dashboard::{DashboardView, ToolCollectionView};
use crate::components::sidebar::{category_badge_classes, Sidebar};
use crate::components::tool_view::ToolWorkspace;
use crate::state::{AppRoute, AppState};
use ferriskit_core::ToolRegistry;
use leptos::prelude::*;

#[component]
pub fn App() -> impl IntoView {
    let state = AppState::new();
    let all_tools = ToolRegistry::new().metadata_list();

    let header_tools = all_tools.clone();

    view! {
        <div class="flex min-h-screen w-full bg-[#F7F6F2] text-[#1A1917] dark:bg-[#141311] dark:text-[#F5F3EE]">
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
                            AppRoute::Favorites => view! {
                                <span class="font-semibold text-sm">"Favorites"</span>
                            }.into_any(),
                            AppRoute::Recent => view! {
                                <span class="font-semibold text-sm">"Recent Tools"</span>
                            }.into_any(),
                            AppRoute::Tool(id) => {
                                if let Some(meta) = header_tools.iter().find(|t| t.id == id).cloned() {
                                    let badge = category_badge_classes(meta.category);
                                    let tid = meta.id;
                                    let tname = meta.name;
                                    let cli_cmd = meta.aliases.first().map(|a| a.id).unwrap_or(meta.id);
                                    view! {
                                        <div class="flex items-center gap-2.5 min-w-0">
                                            <span class=format!("w-7 h-7 rounded-md flex items-center justify-center font-bold font-mono text-xs shrink-0 {badge}")>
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
                        <span class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-medium bg-emerald-500/15 text-emerald-700 dark:text-emerald-400 border border-emerald-500/25">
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
                            "Runs locally in Rust WASM · nothing uploaded"
                        }}
                    </div>
                </footer>
            </div>

            <CommandPalette state=state />

            // Toast Overlay
            <Show when=move || state.toast.get().is_some()>
                <div class="fixed bottom-12 right-5 z-50 px-3.5 py-2 rounded-lg bg-[#1A1917] text-[#F7F6F2] dark:bg-[#F5F3EE] dark:text-[#141311] text-xs font-medium shadow-lg">
                    {move || state.toast.get().unwrap_or_default()}
                </div>
            </Show>
        </div>
    }
}
