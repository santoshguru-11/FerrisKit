use crate::catalog::registry;
use crate::state::AppState;
use ferriskit_core::{ToolCategory};
use leptos::prelude::*;

#[component]
pub fn SettingsView(state: AppState) -> impl IntoView {
    let refresh_tick = RwSignal::new(0u32);
    let storage_info = Memo::new(move |_| {
        let _ = refresh_tick.get();
        let _ = state.favorites.get();
        let _ = state.recent.get();
        let _ = state.dark_mode.get();
        state.local_storage_bytes()
    });

    let tool_count = registry().all().len();
    let cat_count = ToolCategory::ALL.len();

    view! {
        <div class="space-y-6 max-w-3xl">
            <div>
                <h1 class="text-xl font-bold tracking-tight">"Settings & Local Data"</h1>
                <p class="text-xs text-stone-500 dark:text-stone-400 mt-1">
                    "Everything in FerrisKit stays on this device. Zero accounts, zero telemetry, zero server uploads."
                </p>
            </div>

            // Appearance & Workspace Preferences
            <section class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] divide-y divide-stone-100 dark:divide-stone-800 text-xs">
                <div class="p-4 flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <div class="font-semibold text-sm">"Color Theme"</div>
                        <div class="text-stone-500 dark:text-stone-400">"Saved locally under ferriskit.theme"</div>
                    </div>
                    <div class="inline-flex p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                        <button
                            class=move || if !state.dark_mode.get() { "px-3 py-1 rounded-md font-semibold bg-orange-600 text-white" } else { "px-3 py-1 rounded-md text-stone-500" }
                            on:click=move |_| state.set_theme(false)
                        >
                            "☀ Light"
                        </button>
                        <button
                            class=move || if state.dark_mode.get() { "px-3 py-1 rounded-md font-semibold bg-orange-600 text-white" } else { "px-3 py-1 rounded-md text-stone-500" }
                            on:click=move |_| state.set_theme(true)
                        >
                            "☾ Dark"
                        </button>
                    </div>
                </div>

                <div class="p-4 flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <div class="font-semibold text-sm">"Sidebar Layout"</div>
                        <div class="text-stone-500 dark:text-stone-400">"Collapse sidebar for wider split-pane editors"</div>
                    </div>
                    <div class="inline-flex p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                        <button
                            class=move || if !state.sidebar_collapsed.get() { "px-3 py-1 rounded-md font-semibold bg-orange-600 text-white" } else { "px-3 py-1 rounded-md text-stone-500" }
                            on:click=move |_| state.sidebar_collapsed.set(false)
                        >
                            "Expanded"
                        </button>
                        <button
                            class=move || if state.sidebar_collapsed.get() { "px-3 py-1 rounded-md font-semibold bg-orange-600 text-white" } else { "px-3 py-1 rounded-md text-stone-500" }
                            on:click=move |_| state.sidebar_collapsed.set(true)
                        >
                            "Collapsed"
                        </button>
                    </div>
                </div>
            </section>

            // Local Storage Transparency & Controls
            <section class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 space-y-4 text-xs">
                <div class="flex flex-wrap items-center justify-between gap-2">
                    <div>
                        <div class="font-semibold text-sm">"Browser Local Storage"</div>
                        <div class="text-stone-500 dark:text-stone-400">"Only favorites, recent tool IDs, and theme preference are stored locally."</div>
                    </div>
                    <span id="settings-storage-usage" class="px-2.5 py-1 rounded-md bg-stone-100 dark:bg-stone-800 font-mono font-semibold">
                        {move || {
                            let (keys, bytes) = storage_info.get();
                            format!("{keys} keys · {bytes} B stored")
                        }}
                    </span>
                </div>

                <div class="flex flex-wrap items-center gap-2 pt-1">
                    <button
                        class="px-3 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 hover:border-orange-500 font-medium"
                        on:click=move |_| {
                            state.clear_recent();
                            refresh_tick.update(|n| *n += 1);
                        }
                    >
                        "Clear Recent History (" {move || state.recent.with(Vec::len)} ")"
                    </button>
                    <button
                        class="px-3 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 hover:border-orange-500 font-medium"
                        on:click=move |_| {
                            state.reset_favorites();
                            refresh_tick.update(|n| *n += 1);
                        }
                    >
                        "Reset Favorites"
                    </button>
                    <button
                        id="settings-erase-btn"
                        class="px-3 py-1.5 rounded-lg border border-rose-300 dark:border-rose-800 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/40 font-semibold"
                        on:click=move |_| {
                            state.erase_all_local_data();
                            refresh_tick.update(|n| *n += 1);
                        }
                    >
                        "Erase All Local Data"
                    </button>
                </div>
            </section>

            // Runtime & Offline PWA Info
            <section class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 space-y-3 text-xs">
                <div class="font-semibold text-sm">"Runtime & Offline Capabilities"</div>
                <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5 font-mono">
                    <div class="p-3 rounded-lg bg-[#F7F6F2] dark:bg-[#141311]">
                        <div class="text-stone-400">"Execution Engine"</div>
                        <div class="font-semibold mt-0.5">{if state.is_tauri { "Tauri v2 Native + WASM" } else { "Pure-Rust WebAssembly" }}</div>
                    </div>
                    <div class="p-3 rounded-lg bg-[#F7F6F2] dark:bg-[#141311]">
                        <div class="text-stone-400">"Registered Tools"</div>
                        <div class="font-semibold mt-0.5">{format!("{tool_count} tools · {cat_count} categories")}</div>
                    </div>
                    <div class="p-3 rounded-lg bg-[#F7F6F2] dark:bg-[#141311]">
                        <div class="text-stone-400">"Offline PWA Cache"</div>
                        <div class="font-semibold mt-0.5 text-emerald-600 dark:text-emerald-400">"Enabled (Service Worker)"</div>
                    </div>
                    <div class="p-3 rounded-lg bg-[#F7F6F2] dark:bg-[#141311]">
                        <div class="text-stone-400">"Keyboard Shortcuts"</div>
                        <div class="font-semibold mt-0.5">"⌘K / Ctrl+K · Ctrl+V · Drag & Drop"</div>
                    </div>
                </div>
            </section>
        </div>
    }
}
