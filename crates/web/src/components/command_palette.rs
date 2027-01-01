use crate::components::sidebar::category_badge_classes;
use crate::state::AppState;
use ferriskit_core::{ToolCategory, ToolRegistry};
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::KeyboardEvent;

#[derive(Clone, PartialEq, Eq)]
struct PaletteEntry {
    id: &'static str,
    name: &'static str,
    category: ToolCategory,
    description: &'static str,
    cli_hint: &'static str,
}

#[component]
pub fn CommandPalette(state: AppState) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let selected = RwSignal::new(0usize);
    let input_ref = NodeRef::<leptos::html::Input>::new();

    let matches = Memo::new(move |_| {
        let q = query.get();
        let reg = ToolRegistry::new();
        reg.search(&q)
            .into_iter()
            .map(|t| {
                let m = t.metadata();
                let cli_hint = m.aliases.first().map(|a| a.id).unwrap_or(m.id);
                PaletteEntry {
                    id: m.id,
                    name: m.name,
                    category: m.category,
                    description: m.description,
                    cli_hint,
                }
            })
            .collect::<Vec<_>>()
    });

    // Focus search input whenever palette opens.
    Effect::new(move |_| {
        if state.palette_open.get() {
            query.set(String::new());
            selected.set(0);
            if let Some(el) = input_ref.get() {
                let _ = el.focus();
            }
        }
    });

    // Register global Cmd+K / Ctrl+K + palette keyboard navigation listener once.
    Effect::new(move |_| {
        let Some(win) = web_sys::window() else {
            return;
        };
        let closure = Closure::<dyn FnMut(KeyboardEvent)>::new(move |ev: KeyboardEvent| {
            let key = ev.key();
            if (ev.meta_key() || ev.ctrl_key()) && key.eq_ignore_ascii_case("k") {
                ev.prevent_default();
                let next = !state.palette_open.get_untracked();
                state.palette_open.set(next);
                return;
            }
            if !state.palette_open.get_untracked() {
                return;
            }
            let list = matches.get_untracked();
            match key.as_str() {
                "Escape" => {
                    ev.prevent_default();
                    state.palette_open.set(false);
                }
                "ArrowDown" => {
                    ev.prevent_default();
                    if !list.is_empty() {
                        selected.update(|i| *i = (*i + 1) % list.len());
                    }
                }
                "ArrowUp" => {
                    ev.prevent_default();
                    if !list.is_empty() {
                        selected.update(|i| *i = (*i + list.len() - 1) % list.len());
                    }
                }
                "Enter" => {
                    let idx = selected.get_untracked();
                    if let Some(item) = list.get(idx) {
                        ev.prevent_default();
                        state.palette_open.set(false);
                        state.open_tool(item.id);
                    }
                }
                _ => {}
            }
        });
        let _ = win.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref());
        closure.forget();
    });

    view! {
        <Show when=move || state.palette_open.get()>
            <div
                id="command-palette-overlay"
                class="fixed inset-0 z-50 flex items-start justify-center pt-[12vh] px-4 bg-black/55 backdrop-blur-sm"
                on:click=move |_| state.palette_open.set(false)
            >
                <div
                    role="dialog"
                    aria-modal="true"
                    aria-label="Command palette"
                    class="w-full max-w-xl rounded-xl border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] shadow-2xl overflow-hidden"
                    on:click=move |ev| ev.stop_propagation()
                >
                    <div class="flex items-center gap-2.5 px-4 py-3 border-b border-stone-200 dark:border-stone-800">
                        <span class="text-stone-400">"⌕"</span>
                        <input
                            id="command-palette-input"
                            node_ref=input_ref
                            type="text"
                            placeholder="Search tools, categories, or fk commands (e.g. json, sha, pdf)..."
                            class="w-full bg-transparent text-sm text-stone-900 dark:text-stone-100 placeholder-stone-400 focus:outline-none"
                            prop:value=move || query.get()
                            on:input=move |ev| {
                                query.set(event_target_value(&ev));
                                selected.set(0);
                            }
                        />
                        <kbd class="px-1.5 py-0.5 rounded border border-stone-200 dark:border-stone-700 bg-stone-50 dark:bg-stone-900 font-mono text-xs text-stone-500">"Esc"</kbd>
                    </div>

                    <div class="max-h-80 overflow-y-auto p-2 space-y-1">
                        {move || {
                            let list = matches.get();
                            if list.is_empty() {
                                return view! {
                                    <div class="p-6 text-center text-xs text-stone-500">
                                        "No matching tools found."
                                    </div>
                                }.into_any();
                            }
                            let sel = selected.get().min(list.len().saturating_sub(1));
                            list.into_iter()
                                .enumerate()
                                .map(|(idx, item)| {
                                    let active = idx == sel;
                                    let badge = category_badge_classes(item.category);
                                    let id = item.id;
                                    view! {
                                        <button
                                            class=if active {
                                                "w-full text-left px-3 py-2.5 rounded-lg flex items-center justify-between gap-3 text-xs bg-orange-600 text-white transition-colors"
                                            } else {
                                                "w-full text-left px-3 py-2.5 rounded-lg flex items-center justify-between gap-3 text-xs hover:bg-stone-100 dark:hover:bg-stone-800/80 text-stone-900 dark:text-stone-100 transition-colors"
                                            }
                                            on:mouseenter=move |_| selected.set(idx)
                                            on:click=move |_| {
                                                state.palette_open.set(false);
                                                state.open_tool(id);
                                            }
                                        >
                                            <div class="flex items-center gap-2.5 min-w-0">
                                                <span class=if active {
                                                    "w-7 h-7 rounded-md flex items-center justify-center font-bold font-mono text-xs shrink-0 bg-white/20 text-white".to_string()
                                                } else {
                                                    format!("w-7 h-7 rounded-md flex items-center justify-center font-bold font-mono text-xs shrink-0 {badge}")
                                                }>
                                                    {item.category.icon()}
                                                </span>
                                                <div class="min-w-0">
                                                    <div class="font-semibold truncate">{item.name}</div>
                                                    <div class=if active { "truncate text-orange-100" } else { "truncate text-stone-500 dark:text-stone-400" }>
                                                        {item.category.label()} " · " <span class="font-mono">"$ fk " {item.cli_hint}</span>
                                                    </div>
                                                </div>
                                            </div>
                                            <span class="font-mono shrink-0">{if active { "↵" } else { "" }}</span>
                                        </button>
                                    }
                                })
                                .collect_view()
                                .into_any()
                        }}
                    </div>

                    <div class="px-4 py-2.5 border-t border-stone-200 dark:border-stone-800 bg-[#F2F0EA] dark:bg-[#191815] flex flex-wrap items-center justify-between gap-2 text-xs text-stone-500 dark:text-stone-400">
                        <div class="flex items-center gap-3">
                            <span><kbd class="px-1 rounded border border-stone-300 dark:border-stone-700 font-mono">"↑↓"</kbd> " navigate"</span>
                            <span><kbd class="px-1 rounded border border-stone-300 dark:border-stone-700 font-mono">"↵"</kbd> " open"</span>
                        </div>
                        <span class="flex items-center gap-1.5">
                            <span class="w-2 h-2 rounded-full bg-emerald-500"></span>
                            <span>{format!("{} pure-Rust tools · 12 categories · runs locally", ToolRegistry::new().all().len())}</span>
                        </span>
                    </div>
                </div>
            </div>
        </Show>
    }
}
