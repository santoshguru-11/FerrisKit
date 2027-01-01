use crate::components::sidebar::category_badge_classes;
use crate::runtime::read_web_file;
use crate::state::AppState;
use ferriskit_core::{ToolCategory, ToolMetadata, ToolRegistry};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlInputElement;

#[component]
pub fn DashboardView(state: AppState) -> impl IntoView {
    let filter = RwSignal::new(Option::<ToolCategory>::None);
    let registry = ToolRegistry::new();
    let all_tools = registry.metadata_list();
    let total_count = all_tools.len();

    let all_for_grid = all_tools.clone();
    let all_for_favs = all_tools.clone();
    let all_for_recent = all_tools.clone();

    let on_universal_pick = move |ev: web_sys::Event| {
        if let Some(target) = ev.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) {
            if let Some(list) = target.files() {
                let len = list.length();
                if len > 0 {
                    let mut picked = Vec::new();
                    for i in 0..len {
                        if let Some(f) = list.get(i) {
                            picked.push(f);
                        }
                    }
                    wasm_bindgen_futures::spawn_local(async move {
                        let mut loaded = Vec::new();
                        for f in picked {
                            if let Ok(p) = read_web_file(f).await {
                                loaded.push(p);
                            }
                        }
                        if !loaded.is_empty() {
                            state.route_dropped_files(loaded);
                        }
                    });
                }
            }
        }
    };

    view! {
        <div class="space-y-6">
            // Hero + Local-First Universal Dropzone
            <section class="grid grid-cols-1 lg:grid-cols-12 gap-4 items-stretch">
                <div class="lg:col-span-7 rounded-2xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-5 sm:p-6 flex flex-col justify-between gap-4">
                    <div class="space-y-3">
                        <div class="flex flex-wrap items-center gap-2">
                            <span class="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-xs font-medium bg-emerald-500/15 text-emerald-700 dark:text-emerald-400 border border-emerald-500/25">
                                <span class="w-1.5 h-1.5 rounded-full bg-emerald-500"></span>
                                "100% Local Pure-Rust Core"
                            </span>
                            <span class="inline-flex items-center px-2.5 py-0.5 rounded-full text-xs font-medium bg-orange-500/15 text-orange-700 dark:text-orange-400 border border-orange-500/25">
                                "WASM PWA + Tauri v2 + fk CLI"
                            </span>
                        </div>
                        <h1 class="text-2xl sm:text-3xl font-bold tracking-tight leading-tight">
                            "FerrisKit. Everything you need."
                            <br />
                            <span class="text-stone-500 dark:text-stone-400">"Zero backend. Native Rust speed."</span>
                        </h1>
                        <p class="text-xs sm:text-sm text-stone-600 dark:text-stone-400 leading-relaxed max-w-xl">
                            "One pure-Rust "
                            <code class="font-mono px-1.5 py-0.5 rounded bg-stone-100 dark:bg-stone-800 border border-stone-200 dark:border-stone-700">"ferriskit-core"</code>
                            " library powering offline browser WASM, multi-threaded Tauri v2 desktop file ops, and pipe-ready "
                            <code class="font-mono px-1.5 py-0.5 rounded bg-stone-100 dark:bg-stone-800 border border-stone-200 dark:border-stone-700">"fk"</code>
                            " CLI subcommands."
                        </p>
                    </div>
                    <div class="flex flex-wrap items-center gap-2 pt-1">
                        <button
                            class="px-3.5 py-2 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold flex items-center gap-2 transition-colors"
                            on:click=move |_| state.palette_open.set(true)
                        >
                            <span>"Quick Search"</span>
                            <span class="font-mono opacity-85">"⌘K"</span>
                        </button>
                        <button
                            class="px-3.5 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] text-xs font-medium hover:border-orange-500 transition-colors"
                            on:click=move |_| state.open_tool("data-convert")
                        >
                            "JSON → YAML"
                        </button>
                        <button
                            class="px-3.5 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] text-xs font-medium hover:border-orange-500 transition-colors"
                            on:click=move |_| state.open_tool("hash")
                        >
                            "Multi-Hash"
                        </button>
                        <button
                            class="px-3.5 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] text-xs font-medium hover:border-orange-500 transition-colors"
                            on:click=move |_| state.open_tool("pdf-merge")
                        >
                            "PDF Merge"
                        </button>
                    </div>
                </div>

                // Interactive Universal Dropzone Card
                <div id="universal-dropzone" class="lg:col-span-5 rounded-2xl border-2 border-dashed border-stone-300 dark:border-stone-700 hover:border-orange-500 bg-white/70 dark:bg-[#1E1D1A]/70 p-5 sm:p-6 flex flex-col items-center justify-center text-center gap-3 transition-colors">
                    <div class="w-11 h-11 rounded-xl bg-orange-500/15 text-orange-600 dark:text-orange-400 flex items-center justify-center font-mono font-bold text-base">
                        "↓"
                    </div>
                    <div class="space-y-1">
                        <div class="font-semibold text-sm">"Universal Dropzone · Auto-Route"</div>
                        <div class="text-xs text-stone-500 dark:text-stone-400 max-w-xs">
                            "Drop any PDF, PNG/JPG/WebP, ZIP, Gzip, WAV, PEM, JSON, CSV, or Markdown — we'll open the matching tool."
                        </div>
                    </div>
                    <div class="flex flex-wrap items-center justify-center gap-2 pt-1 text-xs">
                        <label class="cursor-pointer px-3.5 py-1.5 rounded-lg bg-[#1A1917] text-[#F7F6F2] dark:bg-[#F5F3EE] dark:text-[#141311] font-semibold hover:opacity-90">
                            <span>"Choose file(s)"</span>
                            <input type="file" multiple class="hidden" on:change=on_universal_pick />
                        </label>
                        <span class="text-stone-500 dark:text-stone-400">
                            "or paste " <kbd class="px-1.5 py-0.5 rounded border border-stone-300 dark:border-stone-700 bg-white dark:bg-[#141311] font-mono">"Ctrl V"</kbd>
                        </span>
                    </div>
                    <div class="text-xs text-emerald-600 dark:text-emerald-400 flex items-center gap-1.5 pt-1">
                        <span class="w-1.5 h-1.5 rounded-full bg-emerald-500"></span>
                        <span>"Nothing leaves this device"</span>
                    </div>
                </div>
            </section>

            // Favorites & Recent Row
            <section class="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 space-y-3">
                    <div class="flex items-center justify-between text-xs">
                        <span class="font-semibold uppercase tracking-wider text-stone-500 dark:text-stone-400">"★ Pinned Favorites"</span>
                        <span class="font-mono text-stone-400">"localStorage"</span>
                    </div>
                    <div class="flex flex-wrap gap-2">
                        {move || {
                            let fav_ids = state.favorites.get();
                            let items: Vec<ToolMetadata> = fav_ids
                                .iter()
                                .filter_map(|id| all_for_favs.iter().find(|t| t.id == id).cloned())
                                .collect();
                            if items.is_empty() {
                                return view! {
                                    <span class="text-xs text-stone-500">"Star any tool to pin it here."</span>
                                }.into_any();
                            }
                            items.into_iter().map(|t| {
                                let id = t.id;
                                let badge = category_badge_classes(t.category);
                                view! {
                                    <button
                                        class="px-3 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] hover:border-orange-500 text-xs font-medium flex items-center gap-2 transition-colors"
                                        on:click=move |_| state.open_tool(id)
                                    >
                                        <span class=format!("px-1.5 py-0.5 rounded font-mono text-xs font-bold {badge}")>{t.category.icon()}</span>
                                        <span>{t.name}</span>
                                    </button>
                                }
                            }).collect_view().into_any()
                        }}
                    </div>
                </div>

                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 space-y-3">
                    <div class="flex items-center justify-between text-xs">
                        <span class="font-semibold uppercase tracking-wider text-stone-500 dark:text-stone-400">"◷ Recently Used"</span>
                        <span class="font-mono text-stone-400">{move || format!("{} tools", state.recent.with(Vec::len))}</span>
                    </div>
                    <div class="flex flex-wrap gap-2">
                        {move || {
                            let rec_ids = state.recent.get();
                            let items: Vec<ToolMetadata> = rec_ids
                                .iter()
                                .filter_map(|id| all_for_recent.iter().find(|t| t.id == id).cloned())
                                .collect();
                            if items.is_empty() {
                                return view! {
                                    <span class="text-xs text-stone-500">"Open any tool to populate recent history."</span>
                                }.into_any();
                            }
                            items.into_iter().map(|t| {
                                let id = t.id;
                                view! {
                                    <button
                                        class="px-3 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] hover:border-orange-500 text-xs font-medium flex items-center gap-2 transition-colors"
                                        on:click=move |_| state.open_tool(id)
                                    >
                                        <span class="font-mono text-stone-400">{t.category.icon()}</span>
                                        <span>{t.name}</span>
                                    </button>
                                }
                            }).collect_view().into_any()
                        }}
                    </div>
                </div>
            </section>

            // Category Filter Tabs + Inline Search + Tool Grid
            {
                let search_q = RwSignal::new(String::new());
                view! {
                    <section class="space-y-4">
                        <div class="flex flex-wrap items-center justify-between gap-3">
                            <h2 class="font-bold text-base">{format!("All {total_count} Tools · 12 Categories")}</h2>
                            <input
                                type="text"
                                placeholder="Filter tools by name or keyword..."
                                class="w-full sm:w-64 px-3 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] text-xs focus:outline-none focus:border-orange-500"
                                prop:value=move || search_q.get()
                                on:input=move |ev| search_q.set(event_target_value(&ev))
                            />
                        </div>

                        <div class="flex items-center gap-1.5 overflow-x-auto whitespace-nowrap pb-1">
                            <button
                                class=move || filter_pill_class(filter.get().is_none())
                                on:click=move |_| filter.set(None)
                            >
                                {format!("All ({total_count})")}
                            </button>
                            {ToolCategory::ALL
                                .iter()
                                .map(|&cat| {
                                    let count = all_tools.iter().filter(|t| t.category == cat).count();
                                    view! {
                                        <button
                                            class=move || filter_pill_class(filter.get() == Some(cat))
                                            on:click=move |_| filter.set(Some(cat))
                                        >
                                            {format!("{} ({count})", cat.short_label())}
                                        </button>
                                    }
                                })
                                .collect_view()}
                        </div>

                        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3.5">
                            {move || {
                                let active_cat = filter.get();
                                let q = search_q.get().trim().to_ascii_lowercase();
                                all_for_grid
                                    .iter()
                                    .filter(|t| active_cat.is_none_or(|c| t.category == c))
                                    .filter(|t| {
                                        q.is_empty()
                                            || t.name.to_ascii_lowercase().contains(&q)
                                            || t.id.to_ascii_lowercase().contains(&q)
                                            || t.description.to_ascii_lowercase().contains(&q)
                                            || t.keywords.iter().any(|k| k.to_ascii_lowercase().contains(&q))
                                    })
                                    .cloned()
                                    .map(|t| view! { <ToolCard tool=t state=state /> })
                                    .collect_view()
                            }}
                        </div>
                    </section>
                }
            }
        </div>
    }
}

#[component]
pub fn ToolCollectionView(
    title: &'static str,
    ids: Signal<Vec<String>>,
    state: AppState,
) -> impl IntoView {
    let all_tools = ToolRegistry::new().metadata_list();
    view! {
        <div class="space-y-4">
            <div class="flex items-center justify-between">
                <h1 class="text-lg font-bold">{title}</h1>
                <span class="font-mono text-xs text-stone-500">{move || format!("{} tools", ids.with(Vec::len))}</span>
            </div>
            {move || {
                let current_ids = ids.get();
                let list: Vec<ToolMetadata> = current_ids
                    .iter()
                    .filter_map(|id| all_tools.iter().find(|t| t.id == id).cloned())
                    .collect();
                if list.is_empty() {
                    return view! {
                        <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-8 text-center text-xs text-stone-500">
                            "Nothing here yet. Open any tool or click the star icon to pin favorites."
                        </div>
                    }.into_any();
                }
                view! {
                    <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3.5">
                        {list.into_iter().map(|t| view! { <ToolCard tool=t state=state /> }).collect_view()}
                    </div>
                }.into_any()
            }}
        </div>
    }
}

#[component]
fn ToolCard(tool: ToolMetadata, state: AppState) -> impl IntoView {
    let id = tool.id;
    let name = tool.name;
    let badge = category_badge_classes(tool.category);
    let cli_cmd = tool.aliases.first().map(|a| a.id).unwrap_or(tool.id);

    view! {
        <div
            class="group cursor-pointer rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 hover:border-orange-500 transition-all flex flex-col justify-between gap-3"
            on:click=move |_| state.open_tool(id)
        >
            <div class="space-y-2">
                <div class="flex items-start justify-between gap-2">
                    <div class="flex items-center gap-2.5 min-w-0">
                        <span class=format!("w-8 h-8 rounded-lg flex items-center justify-center font-bold font-mono text-xs shrink-0 {badge}")>
                            {tool.category.icon()}
                        </span>
                        <div class="min-w-0">
                            <div class="font-semibold text-sm group-hover:text-orange-600 dark:group-hover:text-orange-400 transition-colors truncate">
                                {name}
                            </div>
                            <div class="text-xs text-stone-500 dark:text-stone-400">
                                {tool.category.short_label()}
                            </div>
                        </div>
                    </div>
                    <button
                        title="Toggle favorite"
                        class=move || {
                            if state.is_favorite(id) {
                                "w-7 h-7 rounded-md flex items-center justify-center text-amber-500 hover:bg-stone-100 dark:hover:bg-stone-800 text-sm"
                            } else {
                                "w-7 h-7 rounded-md flex items-center justify-center text-stone-400 hover:text-amber-500 hover:bg-stone-100 dark:hover:bg-stone-800 text-sm"
                            }
                        }
                        on:click=move |ev| {
                            ev.stop_propagation();
                            state.toggle_favorite(id, name);
                        }
                    >
                        {move || if state.is_favorite(id) { "★" } else { "☆" }}
                    </button>
                </div>
                <p class="text-xs text-stone-600 dark:text-stone-400 leading-relaxed">
                    {tool.description}
                </p>
            </div>
            <div class="pt-2 border-t border-stone-100 dark:border-stone-800 flex items-center justify-between gap-2 text-xs">
                <span class="font-mono text-stone-500 dark:text-stone-400 truncate">"$ fk " {cli_cmd}</span>
                {if tool.heavy_native {
                    view! { <span class="px-1.5 py-0.5 rounded bg-stone-100 dark:bg-stone-800 border border-stone-200 dark:border-stone-700 text-stone-500 dark:text-stone-400 shrink-0">"Native MT"</span> }.into_any()
                } else {
                    view! { <span class="text-stone-400 shrink-0">"Instant →"</span> }.into_any()
                }}
            </div>
        </div>
    }
}

fn filter_pill_class(active: bool) -> &'static str {
    if active {
        "px-3 py-1.5 rounded-full text-xs font-medium border border-[#1A1917] dark:border-[#F5F3EE] bg-[#1A1917] text-[#F7F6F2] dark:bg-[#F5F3EE] dark:text-[#141311] transition-colors"
    } else {
        "px-3 py-1.5 rounded-full text-xs font-medium border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] text-stone-600 dark:text-stone-400 hover:border-orange-500 transition-colors"
    }
}
