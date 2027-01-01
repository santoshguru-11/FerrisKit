use crate::catalog::registry;
use crate::state::{AppRoute, AppState};
use ferriskit_core::{ToolCategory};
use leptos::prelude::*;
use std::collections::BTreeSet;

pub fn category_badge_classes(cat: ToolCategory) -> &'static str {
    match cat {
        ToolCategory::Data => "bg-emerald-500/15 text-emerald-700 dark:text-emerald-400",
        ToolCategory::Developer => "bg-indigo-500/15 text-indigo-700 dark:text-indigo-400",
        ToolCategory::Text => "bg-amber-500/15 text-amber-700 dark:text-amber-400",
        ToolCategory::Crypto => "bg-cyan-500/15 text-cyan-700 dark:text-cyan-400",
        ToolCategory::Images => "bg-purple-500/15 text-purple-700 dark:text-purple-400",
        ToolCategory::Pdf => "bg-rose-500/15 text-rose-700 dark:text-rose-400",
        ToolCategory::Design => "bg-pink-500/15 text-pink-700 dark:text-pink-400",
        ToolCategory::Calculators => "bg-orange-500/15 text-orange-700 dark:text-orange-400",
        ToolCategory::Files => "bg-teal-500/15 text-teal-700 dark:text-teal-400",
        ToolCategory::Business => "bg-yellow-500/15 text-yellow-700 dark:text-yellow-400",
        ToolCategory::Social => "bg-fuchsia-500/15 text-fuchsia-700 dark:text-fuchsia-400",
        ToolCategory::Audio => "bg-violet-500/15 text-violet-700 dark:text-violet-400",
    }
}

#[component]
pub fn Sidebar(state: AppState) -> impl IntoView {
    let expanded = RwSignal::new({
        let mut s = BTreeSet::new();
        s.insert(ToolCategory::Data);
        s.insert(ToolCategory::Developer);
        s
    });

    let toggle_cat = move |cat: ToolCategory| {
        expanded.update(|set| {
            if set.contains(&cat) {
                set.remove(&cat);
            } else {
                set.insert(cat);
            }
        });
    };

    let registry = registry();
    let total_tools = registry.all().len();
    let cat_groups: Vec<(ToolCategory, Vec<(&'static str, &'static str, bool)>)> = ToolCategory::ALL
        .iter()
        .map(|&cat| {
            let items = registry
                .by_category(cat)
                .into_iter()
                .map(|t| {
                    let m = t.metadata();
                    (m.id, m.name, m.heavy_native)
                })
                .collect();
            (cat, items)
        })
        .collect();

    // Auto-expand the active tool's category when navigating via Command Palette or Dashboard.
    let tool_to_cat: Vec<(&'static str, ToolCategory)> = registry
        .all()
        .iter()
        .map(|t| {
            let m = t.metadata();
            (m.id, m.category)
        })
        .collect();
    Effect::new(move |_| {
        if let AppRoute::Tool(ref id) = state.route.get() {
            if let Some(&(_, cat)) = tool_to_cat.iter().find(|&&(tid, _)| tid == id) {
                expanded.update(|set| {
                    set.insert(cat);
                });
            }
        }
    });

    let collapsed = state.sidebar_collapsed;
    let mobile_open = state.mobile_menu_open;

    view! {
        <Show when=move || mobile_open.get()>
            <div
                class="fixed inset-0 z-30 bg-black/50 md:hidden"
                on:click=move |_| mobile_open.set(false)
            />
        </Show>

        <aside
            class=move || {
                let width = if collapsed.get() { "md:w-16" } else { "md:w-64" };
                let slide = if mobile_open.get() { "translate-x-0" } else { "-translate-x-full md:translate-x-0" };
                format!(
                    "fixed md:sticky top-0 left-0 z-40 h-screen w-64 {width} shrink-0 flex flex-col \
                     border-r border-stone-200 dark:border-stone-800 bg-[#F2F0EA] dark:bg-[#191815] \
                     transition-all duration-200 {slide}"
                )
            }
        >
            // Brand Header
            <div class="h-14 px-3.5 flex items-center justify-between border-b border-stone-200 dark:border-stone-800 shrink-0">
                <button class="flex items-center gap-2.5 text-left min-w-0" on:click=move |_| state.open_home()>
                    <div class="w-8 h-8 rounded-lg grid grid-cols-2 gap-0.5 p-1 bg-white dark:bg-[#23221E] border border-stone-200 dark:border-stone-700 shrink-0">
                        <span class="rounded-[2px] bg-orange-600"></span>
                        <span class="rounded-[2px] bg-emerald-500"></span>
                        <span class="rounded-[2px] bg-cyan-500"></span>
                        <span class="rounded-[2px] bg-amber-500"></span>
                    </div>
                    <Show when=move || !collapsed.get()>
                        <div class="min-w-0">
                            <div class="font-bold tracking-tight text-sm leading-tight truncate">"FERRISKIT"</div>
                            <div class="text-xs font-mono text-stone-500 dark:text-stone-400 leading-tight">concat!("fk · v", env!("CARGO_PKG_VERSION"))</div>
                        </div>
                    </Show>
                </button>
                <button
                    title="Collapse sidebar"
                    class="hidden md:flex items-center justify-center w-7 h-7 rounded-md text-stone-500 hover:text-stone-900 dark:hover:text-stone-100 hover:bg-white dark:hover:bg-stone-800"
                    on:click=move |_| collapsed.update(|c| *c = !*c)
                >
                    {move || if collapsed.get() { "»" } else { "«" }}
                </button>
                <button
                    title="Close menu"
                    class="flex md:hidden items-center justify-center w-7 h-7 rounded-md text-stone-500 hover:bg-white dark:hover:bg-stone-800"
                    on:click=move |_| mobile_open.set(false)
                >
                    "✕"
                </button>
            </div>

            // Search Trigger
            <div class="p-3 shrink-0">
                <button
                    id="sidebar-search-btn"
                    class="w-full flex items-center justify-between gap-2 px-3 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#22211D] text-xs text-stone-500 dark:text-stone-400 hover:border-orange-500 transition-colors"
                    on:click=move |_| state.palette_open.set(true)
                >
                    <span class="flex items-center gap-2 truncate">
                        <span>"⌕"</span>
                        <Show when=move || !collapsed.get()>
                            <span class="truncate">{format!("Search {total_tools} tools...")}</span>
                        </Show>
                    </span>
                    <Show when=move || !collapsed.get()>
                        <kbd class="px-1.5 py-0.5 rounded border border-stone-200 dark:border-stone-700 bg-stone-50 dark:bg-stone-900 font-mono text-xs">"⌘K"</kbd>
                    </Show>
                </button>
            </div>

            // Primary Nav + 12 Categories
            <nav class="flex-1 overflow-y-auto px-3 pb-3 space-y-4">
                <div class="space-y-1">
                    <button
                        class=move || nav_btn_class(state.route.get() == AppRoute::Home)
                        on:click=move |_| state.open_home()
                    >
                        <span class="flex items-center gap-2.5 truncate">
                            <span class="w-4 text-center shrink-0">"⌂"</span>
                            <Show when=move || !collapsed.get()><span>"Home"</span></Show>
                        </span>
                    </button>
                    <button
                        class=move || nav_btn_class(state.route.get() == AppRoute::Favorites)
                        on:click=move |_| { state.route.set(AppRoute::Favorites); mobile_open.set(false); }
                    >
                        <span class="flex items-center gap-2.5 truncate">
                            <span class="w-4 text-center shrink-0">"★"</span>
                            <Show when=move || !collapsed.get()><span>"Favorites"</span></Show>
                        </span>
                        <Show when=move || !collapsed.get()>
                            <span class="font-mono text-xs px-1.5 py-0.5 rounded bg-stone-200/70 dark:bg-stone-800">
                                {move || state.favorites.with(Vec::len)}
                            </span>
                        </Show>
                    </button>
                    <button
                        class=move || nav_btn_class(state.route.get() == AppRoute::Recent)
                        on:click=move |_| { state.route.set(AppRoute::Recent); mobile_open.set(false); }
                    >
                        <span class="flex items-center gap-2.5 truncate">
                            <span class="w-4 text-center shrink-0">"◷"</span>
                            <Show when=move || !collapsed.get()><span>"Recent"</span></Show>
                        </span>
                        <Show when=move || !collapsed.get()>
                            <span class="font-mono text-xs px-1.5 py-0.5 rounded bg-stone-200/70 dark:bg-stone-800">
                                {move || state.recent.with(Vec::len)}
                            </span>
                        </Show>
                    </button>
                    <button
                        class=move || nav_btn_class(state.route.get() == AppRoute::Settings)
                        on:click=move |_| state.open_settings()
                    >
                        <span class="flex items-center gap-2.5 truncate">
                            <span class="w-4 text-center shrink-0">"⚙"</span>
                            <Show when=move || !collapsed.get()><span>"Settings"</span></Show>
                        </span>
                    </button>
                </div>

                <div class="pt-2 border-t border-stone-200 dark:border-stone-800 space-y-1">
                    <Show when=move || !collapsed.get()>
                        <div class="px-2 pb-1 text-xs font-semibold uppercase tracking-wider text-stone-500 dark:text-stone-400">
                            {format!("12 Categories · {total_tools} Tools")}
                        </div>
                    </Show>

                    {cat_groups
                        .into_iter()
                        .map(|(cat, items)| {
                            let count = items.len();
                            let badge = category_badge_classes(cat);
                            view! {
                                <div>
                                    <button
                                        class="w-full flex items-center justify-between px-2 py-1.5 rounded-lg text-xs font-medium hover:bg-white dark:hover:bg-[#22211D] transition-colors"
                                        on:click=move |_| toggle_cat(cat)
                                    >
                                        <span class="flex items-center gap-2 min-w-0">
                                            <span class=format!("w-7 h-6 rounded-md flex items-center justify-center font-bold font-mono text-[11px] shrink-0 {badge}")>
                                                {cat.icon()}
                                            </span>
                                            <Show when=move || !collapsed.get()>
                                                <span class="truncate">{cat.label()}</span>
                                            </Show>
                                        </span>
                                        <Show when=move || !collapsed.get()>
                                            <span class="flex items-center gap-1 text-stone-500 dark:text-stone-400 font-mono shrink-0">
                                                <span>{count}</span>
                                                <span>{move || if expanded.with(|s| s.contains(&cat)) { "▾" } else { "▸" }}</span>
                                            </span>
                                        </Show>
                                    </button>

                                    <Show when=move || !collapsed.get() && expanded.with(|s| s.contains(&cat))>
                                        <div class="pl-8 pr-1 pt-1 pb-1 space-y-0.5">
                                            {items
                                                .iter()
                                                .map(|&(id, name, heavy)| {
                                                    view! {
                                                        <button
                                                            class=move || {
                                                                let active = state.route.get() == AppRoute::Tool(id.to_string());
                                                                if active {
                                                                    "w-full text-left px-2.5 py-1.5 rounded-md text-xs font-semibold bg-[#1A1917] text-[#F7F6F2] dark:bg-[#F5F3EE] dark:text-[#141311] flex items-center justify-between gap-1"
                                                                } else {
                                                                    "w-full text-left px-2.5 py-1.5 rounded-md text-xs text-stone-600 dark:text-stone-400 hover:text-stone-900 dark:hover:text-stone-100 hover:bg-white dark:hover:bg-[#22211D] flex items-center justify-between gap-1"
                                                                }
                                                            }
                                                            on:click=move |_| state.open_tool(id)
                                                        >
                                                            <span class="truncate">{name}</span>
                                                            {if heavy && state.is_tauri {
                                                                Some(view! { <span class="font-mono text-xs opacity-75">"MT"</span> })
                                                            } else {
                                                                None
                                                            }}
                                                        </button>
                                                    }
                                                })
                                                .collect_view()}
                                        </div>
                                    </Show>
                                </div>
                            }
                        })
                        .collect_view()}
                </div>
            </nav>

            <Show when=move || !collapsed.get()>
                <div class="p-3 border-t border-stone-200 dark:border-stone-800 space-y-1.5 text-xs text-stone-500 dark:text-stone-400 shrink-0">
                    <div class="flex items-center justify-between">
                        <span>"Engine"</span>
                        <span class="font-mono font-medium text-stone-700 dark:text-stone-300">
                            {if state.is_tauri { "Tauri v2 Native" } else { "Rust WASM" }}
                        </span>
                    </div>
                    <div class="flex items-center justify-between">
                        <span>"CLI Companion"</span>
                        <span class="font-mono text-orange-600 dark:text-orange-400">"$ fk list"</span>
                    </div>
                </div>
            </Show>
        </aside>
    }
}

fn nav_btn_class(active: bool) -> &'static str {
    if active {
        "w-full flex items-center justify-between px-2.5 py-2 rounded-lg text-xs font-semibold bg-orange-600 text-white transition-colors"
    } else {
        "w-full flex items-center justify-between px-2.5 py-2 rounded-lg text-xs font-medium text-stone-700 dark:text-stone-300 hover:bg-white dark:hover:bg-[#22211D] transition-colors"
    }
}
