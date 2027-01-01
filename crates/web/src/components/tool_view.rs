use crate::components::generic_tool::GenericToolWorkspace;
use crate::runtime::{
    copy_to_clipboard, download_file, execute_tool_smart, is_loading, live_tool, read_web_file, read_web_files,
};
use crate::state::AppState;
use ferriskit_core::{ToolInput, ToolOutput};
use leptos::prelude::*;
use serde::Deserialize;
use wasm_bindgen::JsCast;
use web_sys::HtmlInputElement;

#[component]
pub fn ToolWorkspace(tool_id: String, state: AppState) -> impl IntoView {
    match tool_id.as_str() {
        "data-convert" => view! { <DataConvertWorkspace state=state /> }.into_any(),
        "base64" => view! { <Base64Workspace state=state /> }.into_any(),
        "url-encode" => view! { <UrlEncodeWorkspace state=state /> }.into_any(),
        "markdown-preview" => view! { <MarkdownWorkspace state=state /> }.into_any(),
        "text-diff" => view! { <TextDiffWorkspace state=state /> }.into_any(),
        "hash" => view! { <HashWorkspace state=state /> }.into_any(),
        "uuid" => view! { <UuidWorkspace state=state /> }.into_any(),
        "jwt-decode" => view! { <JwtWorkspace state=state /> }.into_any(),
        "image-convert" => view! { <ImageConvertWorkspace state=state /> }.into_any(),
        "pdf-merge" => view! { <PdfMergeWorkspace state=state /> }.into_any(),
        "pdf-split" => view! { <PdfSplitWorkspace state=state /> }.into_any(),
        _ => view! { <GenericToolWorkspace tool_id=tool_id state=state /> }.into_any(),
    }
}

#[component]
fn DataConvertWorkspace(state: AppState) -> impl IntoView {
    let sample = "{\n  \"name\": \"ferriskit\",\n  \"binary\": \"fk\",\n  \"targets\": [\"wasm32\", \"tauri-v2\", \"cli\"],\n  \"offline\": true,\n  \"metrics\": {\n    \"zero_backend\": true,\n    \"tools\": 254\n  }\n}";
    let input = RwSignal::new(state.take_pending_text().unwrap_or_else(|| sample.to_string()));
    let from_fmt = RwSignal::new("auto".to_string());
    let to_fmt = RwSignal::new("yaml".to_string());
    let indent = RwSignal::new("2".to_string());
    let minify = RwSignal::new(false);
    let sort_keys = RwSignal::new(false);

    let result = live_tool("data-convert", move || {
        let req = ToolInput::from_text(input.get())
            .with_param("from", from_fmt.get())
            .with_param("to", to_fmt.get())
            .with_param("indent", indent.get())
            .with_param("minify", minify.get().to_string())
            .with_param("sort_keys", sort_keys.get().to_string());
        req
    });

    Effect::new(move |_| match result.get() {
        Ok(out) if is_loading(&out) => {}
        Ok(out) => {
            let in_fmt = out.metadata.get("input_format").cloned().unwrap_or_default();
            let bytes = out.metadata.get("input_bytes").cloned().unwrap_or_default();
            let keys = out.metadata.get("keys").cloned().unwrap_or_default();
            let depth = out.metadata.get("depth").cloned().unwrap_or_default();
            state.set_status(
                format!(
                    "Valid {} · {} B · {} keys · depth {}",
                    in_fmt.to_ascii_uppercase(),
                    bytes,
                    keys,
                    depth
                ),
                true,
            );
        }
        Err(err) => state.set_status(err.to_string(), false),
    });

    view! {
        <div class="grid grid-cols-1 lg:grid-cols-12 gap-4">
            // Split-Pane Editor
            <div class="lg:col-span-9 grid grid-cols-1 md:grid-cols-2 gap-4">
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] flex flex-col overflow-hidden">
                    <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                        <span class="font-semibold">
                            "Input (" {move || from_fmt.get().to_ascii_uppercase()} ")"
                        </span>
                        <div class="flex items-center gap-2">
                            <button
                                class="text-orange-600 dark:text-orange-400 hover:underline font-medium"
                                on:click=move |_| input.set(sample.to_string())
                            >
                                "Sample"
                            </button>
                            <button
                                class="text-stone-500 hover:text-stone-900 dark:hover:text-stone-100"
                                on:click=move |_| input.set(String::new())
                            >
                                "Clear"
                            </button>
                        </div>
                    </div>
                    <textarea
                        id="data-convert-input"
                        rows="16"
                        placeholder="Paste JSON, YAML, or TOML..."
                        class="w-full p-3.5 bg-transparent font-mono text-xs leading-relaxed resize-y focus:outline-none"
                        prop:value=move || input.get()
                        on:input=move |ev| input.set(event_target_value(&ev))
                    />
                </div>

                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] flex flex-col overflow-hidden">
                    <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                        <span class="font-semibold">
                            "Output (" {move || to_fmt.get().to_ascii_uppercase()} ")"
                        </span>
                        <button
                            class="px-2.5 py-1 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500 font-medium"
                            on:click=move |_| {
                                if let Ok(out) = result.get_untracked() {
                                    if let Some(txt) = out.text {
                                        copy_to_clipboard(txt);
                                        state.show_toast("Copied output to clipboard");
                                    }
                                }
                            }
                        >
                            "Copy"
                        </button>
                    </div>
                    <textarea
                        id="data-convert-output"
                        rows="16"
                        readonly
                        class=move || {
                            let err_cls = if result.get().is_err() {
                                "text-rose-600 dark:text-rose-400"
                            } else {
                                "text-stone-800 dark:text-stone-100"
                            };
                            format!("w-full p-3.5 bg-stone-50/70 dark:bg-[#141311]/50 font-mono text-xs leading-relaxed resize-y focus:outline-none {err_cls}")
                        }
                        prop:value=move || match result.get() {
                            Ok(out) => out.text.unwrap_or_default(),
                            Err(e) => e.to_string(),
                        }
                    />
                </div>
            </div>

            // Right Inspector Panel
            <div class="lg:col-span-3 rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 space-y-4 h-fit">
                <div class="text-xs font-semibold uppercase tracking-wider text-stone-500 dark:text-stone-400">
                    "Formatting & Conversion"
                </div>

                <div class="space-y-1.5 text-xs">
                    <label class="block text-stone-500 dark:text-stone-400">"Input Format"</label>
                    <div class="grid grid-cols-4 gap-1 p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                        {["auto", "json", "yaml", "toml"]
                            .into_iter()
                            .map(|f| {
                                view! {
                                    <button
                                        class=move || seg_btn_class(from_fmt.get() == f)
                                        on:click=move |_| from_fmt.set(f.to_string())
                                    >
                                        {f.to_ascii_uppercase()}
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>
                </div>

                <div class="space-y-1.5 text-xs">
                    <label class="block text-stone-500 dark:text-stone-400">"Target Format"</label>
                    <div class="grid grid-cols-3 gap-1 p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                        {["json", "yaml", "toml"]
                            .into_iter()
                            .map(|f| {
                                view! {
                                    <button
                                        class=move || seg_btn_class(to_fmt.get() == f)
                                        on:click=move |_| to_fmt.set(f.to_string())
                                    >
                                        {f.to_ascii_uppercase()}
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>
                </div>

                <div class="space-y-1.5 text-xs">
                    <label class="block text-stone-500 dark:text-stone-400">"JSON Indentation"</label>
                    <div class="grid grid-cols-2 gap-1 p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                        {["2", "4"]
                            .into_iter()
                            .map(|n| {
                                view! {
                                    <button
                                        class=move || seg_btn_class(indent.get() == n && !minify.get())
                                        on:click=move |_| {
                                            indent.set(n.to_string());
                                            minify.set(false);
                                        }
                                    >
                                        {format!("{n} spaces")}
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>
                </div>

                <label class="flex items-center justify-between text-xs cursor-pointer">
                    <span>"Sort keys alphabetically"</span>
                    <input
                        type="checkbox"
                        class="accent-orange-600"
                        prop:checked=move || sort_keys.get()
                        on:change=move |ev| sort_keys.set(event_target_checked(&ev))
                    />
                </label>

                <label class="flex items-center justify-between text-xs cursor-pointer">
                    <span>"Minify JSON"</span>
                    <input
                        type="checkbox"
                        class="accent-orange-600"
                        prop:checked=move || minify.get()
                        on:change=move |ev| minify.set(event_target_checked(&ev))
                    />
                </label>

                // Live Document Metrics
                <div class="pt-3 border-t border-stone-200 dark:border-stone-800 space-y-2 text-xs">
                    <div class="font-semibold text-stone-500 dark:text-stone-400">"Document Metrics"</div>
                    {move || match result.get() {
                        Ok(out) => {
                            let bytes = out.metadata.get("output_bytes").cloned().unwrap_or_else(|| "0".into());
                            let keys = out.metadata.get("keys").cloned().unwrap_or_else(|| "0".into());
                            let depth = out.metadata.get("depth").cloned().unwrap_or_else(|| "0".into());
                            let objs = out.metadata.get("objects").cloned().unwrap_or_else(|| "0".into());
                            view! {
                                <div class="grid grid-cols-2 gap-2 font-mono">
                                    <div class="p-2 rounded bg-[#F7F6F2] dark:bg-[#141311]">
                                        <div class="text-stone-400">"Out Bytes"</div>
                                        <div class="font-semibold">{bytes}</div>
                                    </div>
                                    <div class="p-2 rounded bg-[#F7F6F2] dark:bg-[#141311]">
                                        <div class="text-stone-400">"Keys"</div>
                                        <div class="font-semibold">{keys}</div>
                                    </div>
                                    <div class="p-2 rounded bg-[#F7F6F2] dark:bg-[#141311]">
                                        <div class="text-stone-400">"Depth"</div>
                                        <div class="font-semibold">{depth}</div>
                                    </div>
                                    <div class="p-2 rounded bg-[#F7F6F2] dark:bg-[#141311]">
                                        <div class="text-stone-400">"Objects"</div>
                                        <div class="font-semibold">{objs}</div>
                                    </div>
                                </div>
                            }.into_any()
                        }
                        Err(_) => view! {
                            <div class="text-rose-600 dark:text-rose-400">"Fix syntax error to inspect metrics."</div>
                        }.into_any(),
                    }}
                </div>
            </div>
        </div>
    }
}

#[component]
fn Base64Workspace(state: AppState) -> impl IntoView {
    let input = RwSignal::new(
        state
            .take_pending_text()
            .unwrap_or_else(|| "FerrisKit runs 100% locally in Rust!".to_string()),
    );
    let mode = RwSignal::new("encode".to_string());
    let url_safe = RwSignal::new(false);
    let no_pad = RwSignal::new(false);

    let result = live_tool("base64", move || {
        ToolInput::from_text(input.get())
                .with_param("mode", mode.get())
                .with_param("url_safe", url_safe.get().to_string())
                .with_param("no_pad", no_pad.get().to_string())
    });

    Effect::new(move |_| match result.get() {
        Ok(out) if is_loading(&out) => {}
        Ok(out) => {
            let len = out.text.as_deref().map(str::len).unwrap_or(0);
            state.set_status(format!("Base64 {}d · {} chars", mode.get(), len), true);
        }
        Err(e) => state.set_status(e.to_string(), false),
    });

    view! {
        <div class="space-y-4">
            <div class="flex flex-wrap items-center gap-4">
                <div class="inline-flex p-1 rounded-lg bg-white dark:bg-[#1E1D1A] border border-stone-200 dark:border-stone-800 text-xs">
                    <button
                        class=move || seg_btn_class(mode.get() == "encode")
                        on:click=move |_| mode.set("encode".into())
                    >
                        "Encode"
                    </button>
                    <button
                        class=move || seg_btn_class(mode.get() == "decode")
                        on:click=move |_| mode.set("decode".into())
                    >
                        "Decode"
                    </button>
                </div>
                <label class="flex items-center gap-1.5 text-xs cursor-pointer">
                    <input type="checkbox" class="accent-orange-600" prop:checked=move || url_safe.get() on:change=move |ev| url_safe.set(event_target_checked(&ev)) />
                    <span>"URL-Safe"</span>
                </label>
                <label class="flex items-center gap-1.5 text-xs cursor-pointer">
                    <input type="checkbox" class="accent-orange-600" prop:checked=move || no_pad.get() on:change=move |ev| no_pad.set(event_target_checked(&ev)) />
                    <span>"No Padding"</span>
                </label>
            </div>

            <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                    <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                        <span class="font-semibold">"Input"</span>
                        <button class="text-stone-500 hover:text-stone-900 dark:hover:text-stone-100" on:click=move |_| input.set(String::new())>"Clear"</button>
                    </div>
                    <textarea
                        rows="12"
                        class="w-full p-3.5 bg-transparent font-mono text-xs resize-y focus:outline-none"
                        prop:value=move || input.get()
                        on:input=move |ev| input.set(event_target_value(&ev))
                    />
                </div>
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                    <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                        <span class="font-semibold">"Output"</span>
                        <button
                            class="px-2.5 py-1 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500"
                            on:click=move |_| {
                                if let Ok(out) = result.get_untracked() {
                                    if let Some(txt) = out.text {
                                        copy_to_clipboard(txt);
                                        state.show_toast("Copied Base64 output");
                                    }
                                }
                            }
                        >
                            "Copy"
                        </button>
                    </div>
                    <textarea
                        rows="12"
                        readonly
                        class=move || {
                            let err = if result.get().is_err() { "text-rose-600 dark:text-rose-400" } else { "" };
                            format!("w-full p-3.5 bg-stone-50/70 dark:bg-[#141311]/50 font-mono text-xs resize-y focus:outline-none {err}")
                        }
                        prop:value=move || match result.get() {
                            Ok(out) => out.text.unwrap_or_default(),
                            Err(e) => e.to_string(),
                        }
                    />
                </div>
            </div>
        </div>
    }
}

#[component]
fn UrlEncodeWorkspace(state: AppState) -> impl IntoView {
    let input = RwSignal::new(
        state
            .take_pending_text()
            .unwrap_or_else(|| "https://ferriskit.local/search?q=rust wasm & cli=fk".to_string()),
    );
    let mode = RwSignal::new("encode".to_string());

    let result = live_tool("url-encode", move || {
        ToolInput::from_text(input.get()).with_param("mode", mode.get())
    });

    Effect::new(move |_| match result.get() {
        Ok(out) if is_loading(&out) => {}
        Ok(out) => {
            let len = out.text.as_deref().map(str::len).unwrap_or(0);
            state.set_status(format!("URL {}d · {} chars", mode.get(), len), true);
        }
        Err(e) => state.set_status(e.to_string(), false),
    });

    view! {
        <div class="space-y-4">
            <div class="inline-flex p-1 rounded-lg bg-white dark:bg-[#1E1D1A] border border-stone-200 dark:border-stone-800 text-xs">
                <button class=move || seg_btn_class(mode.get() == "encode") on:click=move |_| mode.set("encode".into())>"Encode"</button>
                <button class=move || seg_btn_class(mode.get() == "decode") on:click=move |_| mode.set("decode".into())>"Decode"</button>
            </div>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                    <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 text-xs font-semibold">"Input"</div>
                    <textarea
                        rows="12"
                        class="w-full p-3.5 bg-transparent font-mono text-xs resize-y focus:outline-none"
                        prop:value=move || input.get()
                        on:input=move |ev| input.set(event_target_value(&ev))
                    />
                </div>
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                    <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                        <span class="font-semibold">"Output"</span>
                        <button
                            class="px-2.5 py-1 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500"
                            on:click=move |_| {
                                if let Ok(out) = result.get_untracked() {
                                    if let Some(txt) = out.text {
                                        copy_to_clipboard(txt);
                                        state.show_toast("Copied URL output");
                                    }
                                }
                            }
                        >
                            "Copy"
                        </button>
                    </div>
                    <textarea
                        rows="12"
                        readonly
                        class=move || {
                            let err = if result.get().is_err() { "text-rose-600 dark:text-rose-400" } else { "" };
                            format!("w-full p-3.5 bg-stone-50/70 dark:bg-[#141311]/50 font-mono text-xs resize-y focus:outline-none {err}")
                        }
                        prop:value=move || match result.get() {
                            Ok(out) => out.text.unwrap_or_default(),
                            Err(e) => e.to_string(),
                        }
                    />
                </div>
            </div>
        </div>
    }
}

#[component]
fn MarkdownWorkspace(state: AppState) -> impl IntoView {
    let sample = "# FerrisKit (`fk`)\n\nA **local-first**, offline-capable developer suite built in pure Rust.\n\n## Features\n- [x] Shared `ferriskit-core` across WASM, Tauri v2, and CLI\n- [x] Live GitHub-flavored Markdown via `pulldown-cmark`\n- [x] Zero uploads or backend servers\n\n| Target | Engine |\n| :--- | :--- |\n| Web | Leptos CSR + WASM |\n| Desktop | Tauri v2 Native |\n| CLI | Clap v4 (`fk`) |\n\n> Press `Cmd+K` or `Ctrl+K` anywhere to jump between tools.";
    let input = RwSignal::new(state.take_pending_text().unwrap_or_else(|| sample.to_string()));

    let result = live_tool("markdown-preview", move || {
        ToolInput::from_text(input.get())
    });

    Effect::new(move |_| {
        if let Some(out) = result.get().ok().filter(|o| !is_loading(o)) {
            let words = out.metadata.get("words").cloned().unwrap_or_default();
            let lines = out.metadata.get("lines").cloned().unwrap_or_default();
            state.set_status(format!("Markdown rendered · {words} words · {lines} lines"), true);
        }
    });

    view! {
        <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                    <span class="font-semibold">"Markdown Source"</span>
                    <button class="text-orange-600 dark:text-orange-400 hover:underline" on:click=move |_| input.set(sample.to_string())>"Sample"</button>
                </div>
                <textarea
                    rows="16"
                    class="w-full p-3.5 bg-transparent font-mono text-xs leading-relaxed resize-y focus:outline-none"
                    prop:value=move || input.get()
                    on:input=move |ev| input.set(event_target_value(&ev))
                />
            </div>

            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden flex flex-col">
                <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                    <span class="font-semibold">"Live HTML Preview"</span>
                    <button
                        class="px-2.5 py-1 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500"
                        on:click=move |_| {
                            if let Ok(out) = result.get_untracked() {
                                if let Some(html) = out.html {
                                    copy_to_clipboard(html);
                                    state.show_toast("Copied HTML to clipboard");
                                }
                            }
                        }
                    >
                        "Copy HTML"
                    </button>
                </div>
                <div
                    id="markdown-preview-html"
                    class="p-4 text-sm fk-prose overflow-y-auto"
                    inner_html=move || result.get().ok().and_then(|o| o.html).unwrap_or_default()
                />
            </div>
        </div>
    }
}

#[derive(Debug, Clone, Deserialize)]
struct DiffLineItem {
    tag: String,
    old_line: Option<usize>,
    new_line: Option<usize>,
    content: String,
}

#[component]
fn TextDiffWorkspace(state: AppState) -> impl IntoView {
    let left = RwSignal::new(
        "name = \"ferriskit\"\nedition = \"2021\"\nmembers = [\n  \"crates/core\",\n  \"crates/cli\"\n]\n".to_string(),
    );
    let right = RwSignal::new(
        "name = \"ferriskit\"\nedition = \"2021\"\nmembers = [\n  \"crates/core\",\n  \"crates/web\",\n  \"crates/cli\",\n  \"src-tauri\"\n]\n".to_string(),
    );
    let ignore_ws = RwSignal::new(false);

    let result = live_tool("text-diff", move || {
        ToolInput::from_text(left.get())
                .with_secondary_text(right.get())
                .with_param("ignore_whitespace", ignore_ws.get().to_string())
    });

    Effect::new(move |_| {
        if let Some(out) = result.get().ok().filter(|o| !is_loading(o)) {
            let add = out.metadata.get("added").cloned().unwrap_or_default();
            let del = out.metadata.get("removed").cloned().unwrap_or_default();
            state.set_status(format!("Diff computed · +{add} added, -{del} removed"), true);
        }
    });

    view! {
        <div class="space-y-4">
            <div class="flex items-center justify-between text-xs">
                <label class="flex items-center gap-2 cursor-pointer">
                    <input type="checkbox" class="accent-orange-600" prop:checked=move || ignore_ws.get() on:change=move |ev| ignore_ws.set(event_target_checked(&ev)) />
                    <span>"Ignore outer whitespace"</span>
                </label>
                <button
                    class="px-2.5 py-1 rounded border border-stone-200 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] hover:border-orange-500"
                    on:click=move |_| {
                        if let Ok(out) = result.get_untracked() {
                            if let Some(txt) = out.text {
                                copy_to_clipboard(txt);
                                state.show_toast("Copied unified diff");
                            }
                        }
                    }
                >
                    "Copy Unified Diff"
                </button>
            </div>

            <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                    <div class="px-3.5 py-2 border-b border-stone-200 dark:border-stone-800 text-xs font-semibold">"Original"</div>
                    <textarea
                        rows="8"
                        class="w-full p-3 bg-transparent font-mono text-xs resize-y focus:outline-none"
                        prop:value=move || left.get()
                        on:input=move |ev| left.set(event_target_value(&ev))
                    />
                </div>
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                    <div class="px-3.5 py-2 border-b border-stone-200 dark:border-stone-800 text-xs font-semibold">"Modified"</div>
                    <textarea
                        rows="8"
                        class="w-full p-3 bg-transparent font-mono text-xs resize-y focus:outline-none"
                        prop:value=move || right.get()
                        on:input=move |ev| right.set(event_target_value(&ev))
                    />
                </div>
            </div>

            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                    <span class="font-semibold">"Line-by-Line Diff"</span>
                    <span class="font-mono">
                        {move || match result.get() {
                            Ok(o) => format!(
                                "+{} / -{}",
                                o.metadata.get("added").cloned().unwrap_or_default(),
                                o.metadata.get("removed").cloned().unwrap_or_default()
                            ),
                            Err(_) => String::new(),
                        }}
                    </span>
                </div>
                <div class="p-3 font-mono text-xs space-y-0.5 overflow-x-auto">
                    {move || {
                        let lines: Vec<DiffLineItem> = result
                            .get()
                            .ok()
                            .and_then(|o| o.metadata.get("lines_json").cloned())
                            .and_then(|j| serde_json::from_str(&j).ok())
                            .unwrap_or_default();
                        lines
                            .into_iter()
                            .map(|l| {
                                let (cls, sign) = match l.tag.as_str() {
                                    "insert" => ("bg-emerald-500/15 text-emerald-700 dark:text-emerald-400", "+"),
                                    "delete" => ("bg-rose-500/15 text-rose-700 dark:text-rose-400", "-"),
                                    _ => ("text-stone-600 dark:text-stone-400", " "),
                                };
                                let old_s = l.old_line.map(|n| n.to_string()).unwrap_or_default();
                                let new_s = l.new_line.map(|n| n.to_string()).unwrap_or_default();
                                view! {
                                    <div class=format!("px-2 py-0.5 rounded whitespace-pre flex gap-3 {cls}")>
                                        <span class="w-6 text-right opacity-50 select-none shrink-0">{old_s}</span>
                                        <span class="w-6 text-right opacity-50 select-none shrink-0">{new_s}</span>
                                        <span class="select-none shrink-0">{sign}</span>
                                        <span>{l.content}</span>
                                    </div>
                                }
                            })
                            .collect_view()
                    }}
                </div>
            </div>
        </div>
    }
}

#[component]
fn HashWorkspace(state: AppState) -> impl IntoView {
    let input = RwSignal::new(
        state
            .take_pending_text()
            .unwrap_or_else(|| "hello ferriskit".to_string()),
    );
    let file_payload = RwSignal::new(state.take_pending_files().into_iter().next());
    let encoding = RwSignal::new("hex".to_string());
    let uppercase = RwSignal::new(false);
    let verify = RwSignal::new(String::new());

    let result = live_tool("hash", move || {
        let mut req = ToolInput::from_text(input.get())
            .with_param("algorithm", "all")
            .with_param("encoding", encoding.get())
            .with_param("uppercase", uppercase.get().to_string())
            .with_param("verify", verify.get());
        if let Some(f) = file_payload.get() {
            req.files.push(f);
        }
        req
    });

    Effect::new(move |_| {
        if let Some(out) = result.get().ok().filter(|o| !is_loading(o)) {
            let bytes = out.metadata.get("bytes").cloned().unwrap_or_default();
            state.set_status(format!("{bytes} bytes hashed locally with sha2"), true);
        }
    });

    let on_file_change = move |ev: web_sys::Event| {
        if let Some(target) = ev.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) {
            if let Some(files) = target.files() {
                if let Some(file) = files.get(0) {
                    wasm_bindgen_futures::spawn_local(async move {
                        match read_web_file(file).await {
                            Ok(payload) => file_payload.set(Some(payload)),
                            Err(e) => state.set_status(e, false),
                        }
                    });
                }
            }
        }
    };

    view! {
        <div class="space-y-4 max-w-3xl">
            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex flex-wrap items-center justify-between gap-2 text-xs">
                    <span class="font-semibold">"Input Text or File"</span>
                    <div class="flex flex-wrap items-center gap-3">
                        <label class="cursor-pointer px-2.5 py-1 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500">
                            <span>"Choose File"</span>
                            <input type="file" class="hidden" on:change=on_file_change />
                        </label>
                        <Show when=move || file_payload.get().is_some()>
                            <button
                                class="text-rose-600 dark:text-rose-400 hover:underline"
                                on:click=move |_| file_payload.set(None)
                            >
                                "Clear File"
                            </button>
                        </Show>
                        <div class="inline-flex p-0.5 rounded bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                            <button class=move || seg_btn_class(encoding.get() == "hex") on:click=move |_| encoding.set("hex".into())>"Hex"</button>
                            <button class=move || seg_btn_class(encoding.get() == "base64") on:click=move |_| encoding.set("base64".into())>"Base64"</button>
                        </div>
                        <label class="flex items-center gap-1.5 cursor-pointer">
                            <input type="checkbox" class="accent-orange-600" prop:checked=move || uppercase.get() on:change=move |ev| uppercase.set(event_target_checked(&ev)) />
                            <span>"Uppercase"</span>
                        </label>
                    </div>
                </div>
                {move || match file_payload.get() {
                    Some(f) => view! {
                        <div class="p-4 text-xs flex items-center justify-between bg-stone-50 dark:bg-[#141311]/50">
                            <span class="font-mono font-medium">{format!("File: {} ({} bytes)", f.name, f.bytes.len())}</span>
                            <span class="text-emerald-600 dark:text-emerald-400">"Hashing file bytes locally"</span>
                        </div>
                    }.into_any(),
                    None => view! {
                        <textarea
                            id="hash-input"
                            rows="4"
                            placeholder="Type or paste text to hash..."
                            class="w-full p-3.5 bg-transparent font-mono text-xs resize-y focus:outline-none"
                            prop:value=move || input.get()
                            on:input=move |ev| input.set(event_target_value(&ev))
                        />
                    }.into_any(),
                }}
            </div>

            // SHA-256, SHA-512, SHA-1, MD5, CRC32 Output Cards
            <div class="space-y-2.5">
                {[("sha256", "SHA-256"), ("sha512", "SHA-512"), ("sha1", "SHA-1 (Legacy)"), ("md5", "MD5 (Legacy)"), ("crc32", "CRC32")]
                    .into_iter()
                    .map(|(key, label)| {
                        let dom_id = format!("hash-output-{key}");
                        view! {
                            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-3.5 flex items-start justify-between gap-3">
                                <div class="min-w-0 space-y-1">
                                    <div class="text-xs font-semibold text-stone-500 dark:text-stone-400">{label}</div>
                                    <div id=dom_id class="font-mono text-xs break-all">
                                        {move || result.get().ok().and_then(|o| o.metadata.get(key).cloned()).unwrap_or_default()}
                                    </div>
                                </div>
                                <button
                                    class="px-2.5 py-1 rounded-md border border-stone-200 dark:border-stone-700 text-xs shrink-0 hover:border-orange-500"
                                    on:click=move |_| {
                                        if let Ok(o) = result.get_untracked() {
                                            if let Some(d) = o.metadata.get(key) {
                                                copy_to_clipboard(d.clone());
                                                state.show_toast(format!("Copied {label} digest"));
                                            }
                                        }
                                    }
                                >
                                    "Copy"
                                </button>
                            </div>
                        }
                    })
                    .collect_view()}
            </div>

            // Expected Hash Verification
            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-3.5 space-y-2">
                <div class="flex items-center justify-between text-xs">
                    <span class="font-semibold">"Verify Expected Hash"</span>
                    {move || {
                        let status = result
                            .get()
                            .ok()
                            .and_then(|o| o.metadata.get("verify_status").cloned())
                            .unwrap_or_else(|| "none".into());
                        match status.as_str() {
                            "match-sha256" => view! { <span class="text-emerald-600 dark:text-emerald-400 font-semibold">"✓ Matches SHA-256"</span> }.into_any(),
                            "match-sha512" => view! { <span class="text-emerald-600 dark:text-emerald-400 font-semibold">"✓ Matches SHA-512"</span> }.into_any(),
                            "mismatch" => view! { <span class="text-rose-600 dark:text-rose-400 font-semibold">"✗ No digest match"</span> }.into_any(),
                            _ => view! { <span /> }.into_any(),
                        }
                    }}
                </div>
                <input
                    type="text"
                    placeholder="Paste an expected SHA-256 or SHA-512 digest to verify..."
                    class="w-full px-3 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono text-xs focus:outline-none focus:border-orange-500"
                    prop:value=move || verify.get()
                    on:input=move |ev| verify.set(event_target_value(&ev))
                />
            </div>
        </div>
    }
}

#[component]
fn UuidWorkspace(state: AppState) -> impl IntoView {
    let version = RwSignal::new("v7".to_string());
    let count = RwSignal::new("5".to_string());
    let uppercase = RwSignal::new(false);
    let hyphens = RwSignal::new(true);
    let nonce = RwSignal::new(0u32);

    let result = live_tool("uuid", move || {
        let _ = nonce.get();
        ToolInput::default()
                .with_param("version", version.get())
                .with_param("count", count.get())
                .with_param("uppercase", uppercase.get().to_string())
                .with_param("hyphens", hyphens.get().to_string())
    });

    Effect::new(move |_| match result.get() {
        Ok(out) if is_loading(&out) => {}
        Ok(o) => {
            let c = o.metadata.get("count").cloned().unwrap_or_default();
            state.set_status(format!("Generated {c} {} identifiers", if version.get() == "nanoid" { "NanoID".into() } else { format!("UUID {}", version.get()) }), true);
        }
        Err(e) => state.set_status(e.to_string(), false),
    });

    view! {
        <div class="space-y-4 max-w-3xl">
            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 flex flex-wrap items-center justify-between gap-3 text-xs">
                <div class="flex flex-wrap items-center gap-3">
                    <div class="inline-flex p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                        <button class=move || seg_btn_class(version.get() == "v7") on:click=move |_| version.set("v7".into())>"UUID v7"</button>
                        <button class=move || seg_btn_class(version.get() == "v4") on:click=move |_| version.set("v4".into())>"UUID v4"</button>
                        <button class=move || seg_btn_class(version.get() == "nanoid") on:click=move |_| version.set("nanoid".into())>"NanoID"</button>
                    </div>
                    <label class="flex items-center gap-1.5">
                        <span class="text-stone-500">"Count"</span>
                        <input
                            type="number"
                            min="1"
                            max="100"
                            class="w-16 px-2 py-1 rounded border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono"
                            prop:value=move || count.get()
                            on:input=move |ev| count.set(event_target_value(&ev))
                        />
                    </label>
                    <label class="flex items-center gap-1.5 cursor-pointer">
                        <input type="checkbox" class="accent-orange-600" prop:checked=move || uppercase.get() on:change=move |ev| uppercase.set(event_target_checked(&ev)) />
                        <span>"Uppercase"</span>
                    </label>
                    <label class="flex items-center gap-1.5 cursor-pointer">
                        <input type="checkbox" class="accent-orange-600" prop:checked=move || hyphens.get() on:change=move |ev| hyphens.set(event_target_checked(&ev)) />
                        <span>"Hyphens"</span>
                    </label>
                </div>
                <div class="flex items-center gap-2">
                    <button
                        class="px-3 py-1.5 rounded-lg bg-orange-600 hover:bg-orange-700 text-white font-semibold"
                        on:click=move |_| nonce.update(|n| *n += 1)
                    >
                        "Regenerate"
                    </button>
                    <button
                        class="px-3 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 hover:border-orange-500"
                        on:click=move |_| {
                            if let Ok(o) = result.get_untracked() {
                                if let Some(txt) = o.text {
                                    copy_to_clipboard(txt);
                                    state.show_toast("Copied all UUIDs");
                                }
                            }
                        }
                    >
                        "Copy All"
                    </button>
                </div>
            </div>

            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] divide-y divide-stone-100 dark:divide-stone-800">
                {move || match result.get() {
                    Ok(o) => o
                        .text
                        .unwrap_or_default()
                        .lines()
                        .map(|u| {
                            let val = u.to_string();
                            let val_copy = val.clone();
                            view! {
                                <div class="px-4 py-2.5 flex items-center justify-between gap-2 text-xs">
                                    <span class="font-mono break-all">{val}</span>
                                    <button
                                        class="px-2 py-0.5 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500 shrink-0"
                                        on:click=move |_| {
                                            copy_to_clipboard(val_copy.clone());
                                            state.show_toast("Copied UUID");
                                        }
                                    >
                                        "Copy"
                                    </button>
                                </div>
                            }
                        })
                        .collect_view()
                        .into_any(),
                    Err(e) => view! {
                        <div class="p-4 text-xs text-rose-600 dark:text-rose-400">{e.to_string()}</div>
                    }
                    .into_any(),
                }}
            </div>
        </div>
    }
}

#[component]
fn JwtWorkspace(state: AppState) -> impl IntoView {
    let sample = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJmZXJyaXNfNDIiLCJuYW1lIjoiRmVycmlzS2l0IERldiIsInJvbGUiOiJhZG1pbiIsImlhdCI6MTczNTY4OTYwMCwiZXhwIjoxODkzNDU2MDAwfQ.offline_signature_placeholder";
    let input = RwSignal::new(state.take_pending_text().unwrap_or_else(|| sample.to_string()));

    let result = live_tool("jwt-decode", move || {
        ToolInput::from_text(input.get())
    });

    Effect::new(move |_| match result.get() {
        Ok(out) if is_loading(&out) => {}
        Ok(o) => {
            let alg = o.metadata.get("algorithm").cloned().unwrap_or_else(|| "unknown".into());
            state.set_status(format!("Decoded JWT locally · alg={alg}"), true);
        }
        Err(e) => state.set_status(e.to_string(), false),
    });

    view! {
        <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                    <span class="font-semibold">"Encoded Token (Decoded 100% Offline)"</span>
                    <button class="text-orange-600 dark:text-orange-400 hover:underline" on:click=move |_| input.set(sample.to_string())>"Sample"</button>
                </div>
                <textarea
                    rows="12"
                    class="w-full p-3.5 bg-transparent font-mono text-xs break-all resize-y focus:outline-none"
                    prop:value=move || input.get()
                    on:input=move |ev| input.set(event_target_value(&ev))
                />
            </div>

            <div class="space-y-4">
                {move || match result.get() {
                    Ok(o) => {
                        let header = o.metadata.get("header_json").cloned().unwrap_or_default();
                        let payload = o.metadata.get("payload_json").cloned().unwrap_or_default();
                        let alg = o.metadata.get("algorithm").cloned().unwrap_or_else(|| "—".into());
                        let sub = o.metadata.get("subject").cloned().unwrap_or_else(|| "—".into());
                        view! {
                            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                                <div class="px-3.5 py-2 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                                    <span class="font-semibold text-rose-600 dark:text-rose-400">"HEADER"</span>
                                    <span class="font-mono text-stone-500">{format!("alg: {alg} · sub: {sub}")}</span>
                                </div>
                                <pre class="p-3.5 font-mono text-xs overflow-x-auto">{header}</pre>
                            </div>
                            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                                <div class="px-3.5 py-2 border-b border-stone-200 dark:border-stone-800 text-xs font-semibold text-cyan-600 dark:text-cyan-400">
                                    "PAYLOAD CLAIMS"
                                </div>
                                <pre class="p-3.5 font-mono text-xs overflow-x-auto">{payload}</pre>
                            </div>
                        }.into_any()
                    }
                    Err(e) => view! {
                        <div class="rounded-xl border border-rose-300 dark:border-rose-800 bg-rose-50 dark:bg-rose-950/30 p-4 text-xs text-rose-700 dark:text-rose-300 font-mono">
                            {e.to_string()}
                        </div>
                    }.into_any(),
                }}
            </div>
        </div>
    }
}

#[component]
fn ImageConvertWorkspace(state: AppState) -> impl IntoView {
    let initial_file = state.take_pending_files().into_iter().next();
    let initial_status = match &initial_file {
        Some(f) => format!("Loaded {} ({} B) — choose target format & click Convert", f.name, f.bytes.len()),
        None => "Drop or choose a PNG, JPEG, or WebP image to convert".to_string(),
    };
    let source = RwSignal::new(initial_file);
    let format = RwSignal::new("webp".to_string());
    let width = RwSignal::new(String::new());
    let height = RwSignal::new(String::new());
    let keep_aspect = RwSignal::new(true);
    let quality = RwSignal::new("85".to_string());
    let output = RwSignal::new(Option::<Result<ToolOutput, String>>::None);
    let busy = RwSignal::new(false);

    state.set_status(initial_status, true);

    let on_pick = move |ev: web_sys::Event| {
        if let Some(target) = ev.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) {
            if let Some(files) = target.files() {
                if let Some(file) = files.get(0) {
                    wasm_bindgen_futures::spawn_local(async move {
                        match read_web_file(file).await {
                            Ok(p) => {
                                state.set_status(format!("Loaded {} ({} B)", p.name, p.bytes.len()), true);
                                source.set(Some(p));
                                output.set(None);
                            }
                            Err(e) => state.set_status(e, false),
                        }
                    });
                }
            }
        }
    };

    let run_convert = move |_| {
        let Some(file) = source.get_untracked() else {
            state.set_status("Choose an image file first", false);
            return;
        };
        busy.set(true);
        let mut req = ToolInput::default()
            .with_file(file)
            .with_param("format", format.get_untracked())
            .with_param("keep_aspect", keep_aspect.get_untracked().to_string())
            .with_param("quality", quality.get_untracked());
        let w = width.get_untracked();
        if !w.trim().is_empty() {
            req = req.with_param("width", w);
        }
        let h = height.get_untracked();
        if !h.trim().is_empty() {
            req = req.with_param("height", h);
        }
        wasm_bindgen_futures::spawn_local(async move {
            let res = execute_tool_smart("image-convert", req, true).await;
            match &res {
                Ok(out) => state.set_status(out.text.clone().unwrap_or_else(|| "Converted image".into()), true),
                Err(e) => state.set_status(e.clone(), false),
            }
            output.set(Some(res));
            busy.set(false);
        });
    };

    view! {
        <div class="grid grid-cols-1 lg:grid-cols-12 gap-4">
            <div class="lg:col-span-8 space-y-4">
                <div class="rounded-2xl border-2 border-dashed border-stone-300 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] p-8 flex flex-col items-center justify-center text-center gap-3 min-h-[240px]">
                    <div class="w-12 h-12 rounded-xl bg-rose-500/15 text-rose-600 dark:text-rose-400 flex items-center justify-center font-mono font-bold text-sm">"IMG"</div>
                    <div class="font-semibold text-sm">
                        {move || match source.get() {
                            Some(f) => format!("Selected: {} ({} bytes)", f.name, f.bytes.len()),
                            None => "Choose a PNG, JPEG, or WebP image".into(),
                        }}
                    </div>
                    <div class="text-xs text-stone-500 dark:text-stone-400">
                        {if state.is_tauri {
                            "Executes via Tauri v2 native multi-threaded Rust worker."
                        } else {
                            "Pure-Rust image decoder/encoder running locally in WASM."
                        }}
                    </div>
                    <div class="flex items-center gap-2 pt-1">
                        <label class="cursor-pointer px-4 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] text-xs font-semibold hover:border-orange-500">
                            <span>"Choose Image"</span>
                            <input type="file" accept="image/png,image/jpeg,image/webp" class="hidden" on:change=on_pick />
                        </label>
                        <button
                            class="px-4 py-2 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold disabled:opacity-50"
                            disabled=move || source.get().is_none() || busy.get()
                            on:click=run_convert
                        >
                            {move || if busy.get() { "Converting..." } else { "Convert Image" }}
                        </button>
                    </div>
                </div>

                {move || match output.get() {
                    Some(Ok(out)) => {
                        let summary = out.text.clone().unwrap_or_default();
                        let file = out.files.first().cloned();
                        view! {
                            <div class="rounded-xl border border-emerald-300 dark:border-emerald-800 bg-emerald-50/70 dark:bg-emerald-950/30 p-4 flex flex-wrap items-center justify-between gap-3 text-xs">
                                <span class="font-mono text-emerald-800 dark:text-emerald-300">{summary}</span>
                                {file.map(|f| view! {
                                    <button
                                        class="px-3.5 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-700 text-white font-semibold"
                                        on:click=move |_| download_file(&f)
                                    >
                                        "Download " {f.name.clone()}
                                    </button>
                                })}
                            </div>
                        }.into_any()
                    }
                    Some(Err(e)) => view! {
                        <div class="rounded-xl border border-rose-300 dark:border-rose-800 bg-rose-50 dark:bg-rose-950/30 p-4 text-xs font-mono text-rose-700 dark:text-rose-300">{e}</div>
                    }.into_any(),
                    None => view! { <div /> }.into_any(),
                }}
            </div>

            <div class="lg:col-span-4 rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 space-y-4 h-fit text-xs">
                <div class="font-semibold uppercase tracking-wider text-stone-500">"Output Settings"</div>
                <div class="space-y-1.5">
                    <label class="text-stone-500">"Target Format"</label>
                    <div class="grid grid-cols-3 gap-1 p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                        {["webp", "png", "jpeg"].into_iter().map(|f| view! {
                            <button class=move || seg_btn_class(format.get() == f) on:click=move |_| format.set(f.into())>{f.to_ascii_uppercase()}</button>
                        }).collect_view()}
                    </div>
                </div>
                <div class="grid grid-cols-2 gap-2">
                    <label class="space-y-1">
                        <span class="text-stone-500">"Width (px)"</span>
                        <input type="number" placeholder="Auto" class="w-full px-2.5 py-1.5 rounded border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono" prop:value=move || width.get() on:input=move |ev| width.set(event_target_value(&ev)) />
                    </label>
                    <label class="space-y-1">
                        <span class="text-stone-500">"Height (px)"</span>
                        <input type="number" placeholder="Auto" class="w-full px-2.5 py-1.5 rounded border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono" prop:value=move || height.get() on:input=move |ev| height.set(event_target_value(&ev)) />
                    </label>
                </div>
                <label class="flex items-center justify-between cursor-pointer">
                    <span>"Preserve aspect ratio"</span>
                    <input type="checkbox" class="accent-orange-600" prop:checked=move || keep_aspect.get() on:change=move |ev| keep_aspect.set(event_target_checked(&ev)) />
                </label>
                <label class="block space-y-1">
                    <span class="text-stone-500">"JPEG Quality (1-100)"</span>
                    <input type="number" min="1" max="100" class="w-full px-2.5 py-1.5 rounded border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono" prop:value=move || quality.get() on:input=move |ev| quality.set(event_target_value(&ev)) />
                </label>
            </div>
        </div>
    }
}

#[component]
fn PdfMergeWorkspace(state: AppState) -> impl IntoView {
    let initial_files = state.take_pending_files();
    let initial_status = if initial_files.is_empty() {
        "Add 2 or more PDFs to merge locally".to_string()
    } else {
        format!("{} PDF file(s) queued for merge", initial_files.len())
    };
    let files = RwSignal::new(initial_files);
    let output = RwSignal::new(Option::<Result<ToolOutput, String>>::None);
    let busy = RwSignal::new(false);

    state.set_status(initial_status, true);

    let on_pick = move |ev: web_sys::Event| {
        if let Some(target) = ev.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) {
            if let Some(list) = target.files() {
                let len = list.length();
                let mut picked = Vec::new();
                for i in 0..len {
                    if let Some(f) = list.get(i) {
                        picked.push(f);
                    }
                }
                // Merging waits for every file: a click while some were still loading would leave those out.
                busy.set(true);
                wasm_bindgen_futures::spawn_local(async move {
                    let (loaded, problem) = read_web_files(picked).await;
                    files.update(|v| v.extend(loaded));
                    busy.set(false);
                    let n = files.with_untracked(Vec::len);
                    let ok = problem.is_none();
                    state.set_status(problem.unwrap_or_else(|| format!("{n} PDF file(s) queued for merge")), ok);
                });
            }
        }
    };

    let run_merge = move |_| {
        let current = files.get_untracked();
        if current.len() < 2 {
            state.set_status("Add at least 2 PDF files to merge", false);
            return;
        }
        busy.set(true);
        let mut req = ToolInput::default();
        req.files = current;
        wasm_bindgen_futures::spawn_local(async move {
            let res = execute_tool_smart("pdf-merge", req, true).await;
            match &res {
                Ok(out) => state.set_status(out.text.clone().unwrap_or_else(|| "Merged PDFs".into()), true),
                Err(e) => state.set_status(e.clone(), false),
            }
            output.set(Some(res));
            busy.set(false);
        });
    };

    view! {
        <div class="space-y-4 max-w-4xl">
            <div class="rounded-2xl border-2 border-dashed border-stone-300 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] p-8 text-center space-y-3">
                <div class="font-semibold text-sm">"Select PDFs to merge in order"</div>
                <div class="text-xs text-stone-500 dark:text-stone-400">
                    "Pure-Rust lopdf assembly · Your documents stay on this device."
                </div>
                <div class="flex flex-wrap justify-center gap-2 pt-1">
                    <label class="cursor-pointer px-4 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] text-xs font-semibold hover:border-orange-500">
                        <span>"+ Add PDFs"</span>
                        <input type="file" accept="application/pdf" multiple class="hidden" on:change=on_pick />
                    </label>
                    <button
                        class="px-4 py-2 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold disabled:opacity-50"
                        disabled=move || files.with(Vec::len) < 2 || busy.get()
                        on:click=run_merge
                    >
                        {move || if busy.get() { "Working..." } else { "Merge PDFs" }}
                    </button>
                </div>
            </div>

            <Show when=move || !files.with(Vec::is_empty)>
                <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] divide-y divide-stone-100 dark:divide-stone-800">
                    {move || {
                        let list = files.get();
                        let len = list.len();
                        list.into_iter()
                            .enumerate()
                            .map(|(idx, f)| {
                                view! {
                                    <div class="px-4 py-3 flex items-center justify-between gap-3 text-xs">
                                        <div class="flex items-center gap-3 min-w-0">
                                            <span class="font-mono text-stone-400">{format!("{:02}", idx + 1)}</span>
                                            <span class="px-2 py-0.5 rounded font-mono font-bold bg-rose-500/15 text-rose-600 dark:text-rose-400">"PDF"</span>
                                            <span class="font-medium truncate">{f.name}</span>
                                            <span class="text-stone-400 font-mono">{format!("{} B", f.bytes.len())}</span>
                                        </div>
                                        <div class="flex items-center gap-1.5 shrink-0">
                                            <button
                                                class="px-2 py-1 rounded border border-stone-200 dark:border-stone-700 disabled:opacity-30"
                                                disabled={idx == 0}
                                                on:click=move |_| files.update(|v| if idx > 0 { v.swap(idx, idx - 1); })
                                            >
                                                "↑"
                                            </button>
                                            <button
                                                class="px-2 py-1 rounded border border-stone-200 dark:border-stone-700 disabled:opacity-30"
                                                disabled={idx + 1 >= len}
                                                on:click=move |_| files.update(|v| if idx + 1 < v.len() { v.swap(idx, idx + 1); })
                                            >
                                                "↓"
                                            </button>
                                            <button
                                                class="px-2 py-1 rounded border border-stone-200 dark:border-stone-700 text-rose-600"
                                                on:click=move |_| files.update(|v| { if idx < v.len() { v.remove(idx); } })
                                            >
                                                "✕"
                                            </button>
                                        </div>
                                    </div>
                                }
                            })
                            .collect_view()
                    }}
                </div>
            </Show>

            {move || match output.get() {
                Some(Ok(out)) => {
                    let summary = out.text.clone().unwrap_or_default();
                    let merged = out.files.first().cloned();
                    view! {
                        <div class="rounded-xl border border-emerald-300 dark:border-emerald-800 bg-emerald-50/70 dark:bg-emerald-950/30 p-4 flex flex-wrap items-center justify-between gap-3 text-xs">
                            <span class="font-mono text-emerald-800 dark:text-emerald-300">{summary}</span>
                            {merged.map(|f| view! {
                                <button class="px-3.5 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-700 text-white font-semibold" on:click=move |_| download_file(&f)>
                                    "Download " {f.name.clone()}
                                </button>
                            })}
                        </div>
                    }.into_any()
                }
                Some(Err(e)) => view! {
                    <div class="rounded-xl border border-rose-300 dark:border-rose-800 bg-rose-50 dark:bg-rose-950/30 p-4 text-xs font-mono text-rose-700 dark:text-rose-300">{e}</div>
                }.into_any(),
                None => view! { <div /> }.into_any(),
            }}
        </div>
    }
}

#[component]
fn PdfSplitWorkspace(state: AppState) -> impl IntoView {
    let initial_file = state.take_pending_files().into_iter().next();
    let initial_status = match &initial_file {
        Some(f) => format!("Loaded {} ({} B) — enter page ranges & click Split", f.name, f.bytes.len()),
        None => "Choose a PDF and enter page ranges (e.g. 1-3, 5 or odd)".to_string(),
    };
    let source = RwSignal::new(initial_file);
    let pages = RwSignal::new("1".to_string());
    let mode = RwSignal::new("extract".to_string());
    let output = RwSignal::new(Option::<Result<ToolOutput, String>>::None);
    let busy = RwSignal::new(false);

    state.set_status(initial_status, true);

    let on_pick = move |ev: web_sys::Event| {
        if let Some(target) = ev.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) {
            if let Some(list) = target.files() {
                if let Some(f) = list.get(0) {
                    wasm_bindgen_futures::spawn_local(async move {
                        match read_web_file(f).await {
                            Ok(p) => {
                                state.set_status(format!("Loaded {} ({} B)", p.name, p.bytes.len()), true);
                                source.set(Some(p));
                                output.set(None);
                            }
                            Err(e) => state.set_status(e, false),
                        }
                    });
                }
            }
        }
    };

    let run_split = move |_| {
        let Some(file) = source.get_untracked() else {
            state.set_status("Choose a PDF file first", false);
            return;
        };
        busy.set(true);
        let req = ToolInput::default()
            .with_file(file)
            .with_param("pages", pages.get_untracked())
            .with_param("mode", mode.get_untracked());
        wasm_bindgen_futures::spawn_local(async move {
            let res = execute_tool_smart("pdf-split", req, true).await;
            match &res {
                Ok(out) => state.set_status(out.text.clone().unwrap_or_else(|| "Split PDF".into()), true),
                Err(e) => state.set_status(e.clone(), false),
            }
            output.set(Some(res));
            busy.set(false);
        });
    };

    view! {
        <div class="space-y-4 max-w-4xl">
            <div class="rounded-2xl border-2 border-dashed border-stone-300 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] p-8 text-center space-y-3">
                <div class="font-semibold text-sm">
                    {move || match source.get() {
                        Some(f) => format!("Loaded: {} ({} bytes)", f.name, f.bytes.len()),
                        None => "Choose a PDF to split or extract pages".into(),
                    }}
                </div>
                <div class="flex flex-wrap justify-center items-center gap-2 pt-1">
                    <label class="cursor-pointer px-4 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] text-xs font-semibold hover:border-orange-500">
                        <span>"Choose PDF"</span>
                        <input type="file" accept="application/pdf" class="hidden" on:change=on_pick />
                    </label>
                    <button
                        class="px-4 py-2 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold disabled:opacity-50"
                        disabled=move || source.get().is_none() || busy.get()
                        on:click=run_split
                    >
                        {move || if busy.get() { "Splitting..." } else { "Split PDF" }}
                    </button>
                </div>
            </div>

            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 flex flex-wrap items-center justify-between gap-4 text-xs">
                <label class="flex items-center gap-2">
                    <span class="font-semibold">"Pages:"</span>
                    <input
                        type="text"
                        placeholder="e.g. 1-3, 5, odd, all"
                        class="px-3 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono"
                        prop:value=move || pages.get()
                        on:input=move |ev| pages.set(event_target_value(&ev))
                    />
                </label>
                <div class="inline-flex p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                    <button class=move || seg_btn_class(mode.get() == "extract") on:click=move |_| mode.set("extract".into())>"Extract (1 PDF)"</button>
                    <button class=move || seg_btn_class(mode.get() == "burst") on:click=move |_| mode.set("burst".into())>"Burst (Per Page)"</button>
                </div>
            </div>

            {move || match output.get() {
                Some(Ok(out)) => {
                    let summary = out.text.clone().unwrap_or_default();
                    let out_files = out.files.clone();
                    view! {
                        <div class="rounded-xl border border-emerald-300 dark:border-emerald-800 bg-emerald-50/70 dark:bg-emerald-950/30 p-4 space-y-3 text-xs">
                            <div class="font-mono text-emerald-800 dark:text-emerald-300">{summary}</div>
                            <div class="flex flex-wrap gap-2">
                                {out_files.into_iter().map(|f| view! {
                                    <button class="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-700 text-white font-semibold" on:click=move |_| download_file(&f)>
                                        "Download " {f.name.clone()}
                                    </button>
                                }).collect_view()}
                            </div>
                        </div>
                    }.into_any()
                }
                Some(Err(e)) => view! {
                    <div class="rounded-xl border border-rose-300 dark:border-rose-800 bg-rose-50 dark:bg-rose-950/30 p-4 text-xs font-mono text-rose-700 dark:text-rose-300">{e}</div>
                }.into_any(),
                None => view! { <div /> }.into_any(),
            }}
        </div>
    }
}

fn seg_btn_class(active: bool) -> &'static str {
    if active {
        "px-1.5 py-1 rounded-md font-semibold text-center bg-orange-600 text-white transition-colors"
    } else {
        "px-1.5 py-1 rounded-md font-medium text-center text-stone-600 dark:text-stone-400 hover:text-stone-900 dark:hover:text-stone-100 transition-colors"
    }
}
