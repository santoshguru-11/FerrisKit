use crate::catalog::registry;
use crate::runtime::{
    copy_to_clipboard, download_file, execute_tool_smart, live_tool_when, read_web_files,
};
use crate::state::AppState;
use ferriskit_core::{FieldKind, ToolInput, ToolOutput};
use leptos::prelude::*;
use std::collections::BTreeMap;
use wasm_bindgen::JsCast;
use web_sys::HtmlInputElement;

#[component]
pub fn GenericToolWorkspace(tool_id: String, state: AppState) -> impl IntoView {
    let reg = registry();
    let Some(tool) = reg.get(&tool_id) else {
        return view! {
            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-6 text-sm text-stone-500">
                "Unknown tool: " {tool_id}
            </div>
        }
        .into_any();
    };

    let meta = tool.metadata();
    let schema = tool.schema();

    let mut initial_params = BTreeMap::new();
    for f in &schema.inputs {
        if let Some(ref def) = f.default {
            initial_params.insert(f.name.clone(), def.clone());
        }
    }

    let needs_file = schema.inputs.iter().any(|f| {
        f.required && matches!(f.kind, FieldKind::File { .. } | FieldKind::FileList { .. })
    });
    // Too slow to repeat on every keystroke, so these wait for a click too.
    let on_demand = needs_file || matches!(meta.id, "rsa-keygen" | "password-hash" | "csr-gen");
    let file_field = schema
        .inputs
        .iter()
        .find(|f| matches!(f.kind, FieldKind::File { .. } | FieldKind::FileList { .. }))
        .cloned();
    let show_text_input = meta.supports_stdin || !meta.sample_input.is_empty();
    let param_fields: Vec<_> = schema
        .inputs
        .iter()
        .filter(|f| {
            f.name != "text"
                && !matches!(f.kind, FieldKind::File { .. } | FieldKind::FileList { .. })
        })
        .cloned()
        .collect();

    let initial_text = state
        .take_pending_text()
        .unwrap_or_else(|| meta.sample_input.to_string());
    let initial_files = state.take_pending_files();
    let text = RwSignal::new(initial_text);
    let params = RwSignal::new(initial_params);
    let files = RwSignal::new(initial_files);
    let nonce = RwSignal::new(0u32);
    let async_out = RwSignal::new(Option::<Result<ToolOutput, String>>::None);
    let busy = RwSignal::new(false);

    let live_out = live_tool_when(&tool_id, move || {
        let _ = nonce.get();
        if on_demand {
            return None;
        }
        let mut req = ToolInput::default();
        if show_text_input {
            req.text = Some(text.get());
        }
        req.params = params.get();
        req.files = files.get();
        Some(req)
    });
    let live_result = move || if on_demand { async_out.get() } else { live_out.get() };

    let tool_name_status = meta.name;
    Effect::new(move |_| match live_result() {
        Some(Ok(ref out)) => {
            let summary = if out.metadata.is_empty() {
                format!("{tool_name_status} ready")
            } else {
                out.metadata
                    .iter()
                    .filter(|(k, _)| k.as_str() != "lines_json")
                    .take(4)
                    .map(|(k, v)| format!("{k}: {v}"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            };
            state.set_status(summary, true);
        }
        Some(Err(ref e)) => state.set_status(e.clone(), false),
        None if needs_file => state.set_status(format!("Upload file(s) to run {tool_name_status}"), true),
        None if !on_demand => state.set_status("Loading tools...", true),
        None => state.set_status(format!("Click Run Tool to run {tool_name_status}"), true),
    });

    let tid_async = tool_id.clone();
    let heavy_native = meta.heavy_native;
    let trigger_async = move || {
        let current_files = files.get_untracked();
        if needs_file && current_files.is_empty() {
            state.set_status("Select file(s) first", false);
            return;
        }
        busy.set(true);
        let mut req = ToolInput::default();
        if show_text_input {
            req.text = Some(text.get_untracked());
        }
        req.params = params.get_untracked();
        req.files = current_files;
        let tid = tid_async.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let res = execute_tool_smart(&tid, req, heavy_native).await;
            async_out.set(Some(res));
            busy.set(false);
        });
    };

    if needs_file && !files.with_untracked(Vec::is_empty) {
        trigger_async();
    }

    let sample_str = meta.sample_input;
    let has_params = !param_fields.is_empty();

    view! {
        <div class="space-y-4">
            // Tool description banner
            <div class="text-xs text-stone-600 dark:text-stone-400">
                {meta.description}
            </div>

            // Parameter Controls Panel
            {if has_params {
                Some(view! {
                    <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3.5 text-xs">
                        {param_fields
                            .into_iter()
                            .map(|field| {
                                let fname = field.name.clone();
                                let label = field.label.clone();
                                let desc = field.description.clone();
                                match field.kind {
                                    FieldKind::Select { options } => {
                                        let fn_sel = fname.clone();
                                        if options.len() <= 4 {
                                            view! {
                                                <div class="space-y-1.5">
                                                    <div class="font-medium text-stone-700 dark:text-stone-300">{label}</div>
                                                    <div class="flex flex-wrap gap-1 p-1 rounded-lg bg-[#F7F6F2] dark:bg-[#141311] border border-stone-200 dark:border-stone-800">
                                                        {options.into_iter().map(|opt| {
                                                            let fn_btn = fn_sel.clone();
                                                            let opt_val = opt.clone();
                                                            let opt_cmp = opt.clone();
                                                            let opt_lbl = opt.clone();
                                                            view! {
                                                                <button
                                                                    class=move || {
                                                                        let active = params.with(|m| m.get(&fn_btn).map(String::as_str) == Some(opt_cmp.as_str()));
                                                                        if active {
                                                                            "px-2 py-1 rounded-md font-semibold bg-orange-600 text-white transition-colors"
                                                                        } else {
                                                                            "px-2 py-1 rounded-md font-medium text-stone-600 dark:text-stone-400 hover:text-stone-900 dark:hover:text-stone-100"
                                                                        }
                                                                    }
                                                                    on:click={
                                                                        let fn_click = fname.clone();
                                                                        move |_| {
                                                                            params.update(|m| { m.insert(fn_click.clone(), opt_val.clone()); });
                                                                        }
                                                                    }
                                                                >
                                                                    {opt_lbl}
                                                                </button>
                                                            }
                                                        }).collect_view()}
                                                    </div>
                                                </div>
                                            }.into_any()
                                        } else {
                                            view! {
                                                <label class="space-y-1.5 block">
                                                    <div class="font-medium text-stone-700 dark:text-stone-300">{label}</div>
                                                    <select
                                                        class="w-full px-2.5 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono text-xs"
                                                        prop:value={
                                                            let fn_val = fn_sel.clone();
                                                            move || params.with(|m| m.get(&fn_val).cloned().unwrap_or_default())
                                                        }
                                                        on:change={
                                                            let fn_ch = fname.clone();
                                                            move |ev| {
                                                                let v = event_target_value(&ev);
                                                                params.update(|m| { m.insert(fn_ch.clone(), v); });
                                                            }
                                                        }
                                                    >
                                                        {options.into_iter().map(|opt| { let val = opt.clone(); view! { <option value=val>{opt}</option> } }).collect_view()}
                                                    </select>
                                                </label>
                                            }.into_any()
                                        }
                                    }
                                    FieldKind::Bool => {
                                        let fn_chk = fname.clone();
                                        let fn_on = fname.clone();
                                        view! {
                                            <label class="flex items-center justify-between gap-2 p-2.5 rounded-lg border border-stone-200 dark:border-stone-800 bg-[#F7F6F2]/60 dark:bg-[#141311]/60 cursor-pointer h-fit self-end">
                                                <div>
                                                    <div class="font-medium text-stone-800 dark:text-stone-200">{label}</div>
                                                    <div class="text-[11px] text-stone-500">{desc}</div>
                                                </div>
                                                <input
                                                    type="checkbox"
                                                    class="accent-orange-600 shrink-0"
                                                    prop:checked=move || params.with(|m| m.get(&fn_chk).map(|v| v == "true").unwrap_or(false))
                                                    on:change=move |ev| {
                                                        let checked = event_target_checked(&ev);
                                                        params.update(|m| { m.insert(fn_on.clone(), checked.to_string()); });
                                                    }
                                                />
                                            </label>
                                        }.into_any()
                                    }
                                    FieldKind::Color => {
                                        let fn_c1 = fname.clone();
                                        let fn_c2 = fname.clone();
                                        let fn_t1 = fname.clone();
                                        let fn_t2 = fname.clone();
                                        view! {
                                            <div class="space-y-1.5">
                                                <div class="font-medium text-stone-700 dark:text-stone-300">{label}</div>
                                                <div class="flex items-center gap-2">
                                                    <input
                                                        type="color"
                                                        class="w-9 h-8 rounded border border-stone-200 dark:border-stone-700 bg-transparent cursor-pointer"
                                                        prop:value=move || params.with(|m| m.get(&fn_c1).cloned().unwrap_or_else(|| "#EA580C".into()))
                                                        on:input=move |ev| {
                                                            let v = event_target_value(&ev);
                                                            params.update(|m| { m.insert(fn_c2.clone(), v); });
                                                        }
                                                    />
                                                    <input
                                                        type="text"
                                                        class="flex-1 px-2.5 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono"
                                                        prop:value=move || params.with(|m| m.get(&fn_t1).cloned().unwrap_or_default())
                                                        on:input=move |ev| {
                                                            let v = event_target_value(&ev);
                                                            params.update(|m| { m.insert(fn_t2.clone(), v); });
                                                        }
                                                    />
                                                </div>
                                            </div>
                                        }.into_any()
                                    }
                                    FieldKind::MultilineText | FieldKind::Code { .. } => {
                                        let fn_v = fname.clone();
                                        let fn_i = fname.clone();
                                        view! {
                                            <label class="space-y-1.5 block sm:col-span-2 lg:col-span-3">
                                                <div class="font-medium text-stone-700 dark:text-stone-300">{label}</div>
                                                <textarea
                                                    rows="5"
                                                    placeholder=desc
                                                    class="w-full p-2.5 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono text-xs resize-y"
                                                    prop:value=move || params.with(|m| m.get(&fn_v).cloned().unwrap_or_default())
                                                    on:input=move |ev| {
                                                        let v = event_target_value(&ev);
                                                        params.update(|m| { m.insert(fn_i.clone(), v); });
                                                    }
                                                />
                                            </label>
                                        }.into_any()
                                    }
                                    _ => {
                                        let input_type = if matches!(field.kind, FieldKind::Number) { "number" } else { "text" };
                                        let fn_v = fname.clone();
                                        let fn_i = fname.clone();
                                        view! {
                                            <label class="space-y-1.5 block">
                                                <div class="font-medium text-stone-700 dark:text-stone-300">{label}</div>
                                                <input
                                                    type=input_type
                                                    step="any"
                                                    placeholder=desc
                                                    class="w-full px-2.5 py-1.5 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-mono"
                                                    prop:value=move || params.with(|m| m.get(&fn_v).cloned().unwrap_or_default())
                                                    on:input=move |ev| {
                                                        let v = event_target_value(&ev);
                                                        params.update(|m| { m.insert(fn_i.clone(), v); });
                                                    }
                                                />
                                            </label>
                                        }.into_any()
                                    }
                                }
                            })
                            .collect_view()}
                    </div>
                })
            } else {
                None
            }}

            // Optional or Required File Picker Dropzone
            {file_field.map(|ff| {
                let is_multi = matches!(ff.kind, FieldKind::FileList { .. });
                let accept = match ff.kind {
                    FieldKind::File { accept } | FieldKind::FileList { accept } => accept.join(","),
                    _ => "*/*".into(),
                };
                let trig_btn = trigger_async.clone();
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
                            wasm_bindgen_futures::spawn_local(async move {
                                busy.set(true);
                                let (loaded, problem) = read_web_files(picked).await;
                                busy.set(false);
                                if let Some(problem) = problem {
                                    state.set_status(problem, false);
                                }
                                if is_multi {
                                    files.update(|v| v.extend(loaded));
                                } else {
                                    files.set(loaded);
                                }
                            });
                        }
                    }
                };
                view! {
                    <div class="rounded-2xl border-2 border-dashed border-stone-300 dark:border-stone-700 bg-white dark:bg-[#1E1D1A] p-6 text-center space-y-3 text-xs">
                        <div class="font-semibold text-sm">{ff.label}</div>
                        <div class="text-stone-500 dark:text-stone-400">{ff.description}</div>
                        <div class="flex flex-wrap justify-center items-center gap-2 pt-1">
                            <label class="cursor-pointer px-4 py-2 rounded-lg border border-stone-200 dark:border-stone-700 bg-[#F7F6F2] dark:bg-[#141311] font-semibold hover:border-orange-500">
                                <span>{if is_multi { "+ Add Files" } else { "Choose File" }}</span>
                                <input type="file" accept=accept multiple=is_multi class="hidden" on:change=on_pick />
                            </label>
                            {if needs_file {
                                Some(view! {
                                    <button
                                        class="px-4 py-2 rounded-lg bg-orange-600 hover:bg-orange-700 text-white font-semibold disabled:opacity-50"
                                        disabled=move || files.with(Vec::is_empty) || busy.get()
                                        on:click=move |_| trig_btn()
                                    >
                                        {move || if busy.get() { "Processing..." } else { "Run Tool" }}
                                    </button>
                                })
                            } else {
                                None
                            }}
                            <Show when=move || !files.with(Vec::is_empty)>
                                <button
                                    class="px-3 py-2 rounded-lg text-rose-600 hover:underline"
                                    on:click=move |_| { files.set(Vec::new()); async_out.set(None); }
                                >
                                    "Clear Files"
                                </button>
                            </Show>
                        </div>
                        <Show when=move || !files.with(Vec::is_empty)>
                            <div class="flex flex-wrap justify-center gap-2 pt-2">
                                {move || files.get().into_iter().map(|f| view! {
                                    <span class="px-2.5 py-1 rounded-md bg-stone-100 dark:bg-stone-800 font-mono">
                                        {format!("{} ({} B)", f.name, f.bytes.len())}
                                    </span>
                                }).collect_view()}
                            </div>
                        </Show>
                    </div>
                }
            })}

            {(on_demand && !needs_file).then(|| {
                let run = trigger_async.clone();
                view! {
                    <button
                        class="px-4 py-2 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold disabled:opacity-50"
                        disabled=move || busy.get()
                        on:click=move |_| run()
                    >
                        {move || if busy.get() { "Working..." } else { "Run Tool" }}
                    </button>
                }
            })}

            // Split-Pane Text Input + Output / Preview
            <div class=if show_text_input { "grid grid-cols-1 lg:grid-cols-2 gap-4" } else { "space-y-4" }>
                {if show_text_input {
                    Some(view! {
                        <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden flex flex-col">
                            <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                                <span class="font-semibold">"Input"</span>
                                <div class="flex items-center gap-2">
                                    {if !sample_str.is_empty() {
                                        Some(view! {
                                            <button class="text-orange-600 dark:text-orange-400 hover:underline" on:click=move |_| text.set(sample_str.to_string())>"Sample"</button>
                                        })
                                    } else { None }}
                                    <button class="text-stone-500 hover:text-stone-900 dark:hover:text-stone-100" on:click=move |_| text.set(String::new())>"Clear"</button>
                                </div>
                            </div>
                            <textarea
                                id="generic-tool-input"
                                rows="12"
                                placeholder="Enter input text..."
                                class="w-full p-3.5 bg-transparent font-mono text-xs leading-relaxed resize-y focus:outline-none"
                                prop:value=move || text.get()
                                on:input=move |ev| text.set(event_target_value(&ev))
                            />
                        </div>
                    })
                } else {
                    None
                }}

                // Output Column
                <div class="space-y-4">
                    {move || match live_result() {
                        Some(Ok(out)) => {
                            let html_preview = out.html.clone();
                            let out_files = out.files.clone();
                            let out_text = out.text.clone();
                            let meta_pairs: Vec<(String, String)> = out
                                .metadata
                                .into_iter()
                                .filter(|(k, _)| k != "lines_json")
                                .collect();

                            view! {
                                <div class="space-y-3">
                                    {html_preview.map(|h| view! {
                                        <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                                            <div class="px-3.5 py-2 border-b border-stone-200 dark:border-stone-800 text-xs font-semibold">"Live Visual Preview"</div>
                                            <div class="p-4 overflow-x-auto" inner_html=h />
                                        </div>
                                    })}

                                    {if !out_files.is_empty() {
                                        Some(view! {
                                            <div class="rounded-xl border border-emerald-300 dark:border-emerald-800 bg-emerald-50/70 dark:bg-emerald-950/30 p-4 flex flex-wrap items-center gap-2 text-xs">
                                                {out_files.into_iter().map(|f| {
                                                    let label = format!("Download {} ({} B)", f.name, f.bytes.len());
                                                    view! {
                                                        <button
                                                            class="px-3.5 py-2 rounded-lg bg-emerald-600 hover:bg-emerald-700 text-white font-semibold"
                                                            on:click=move |_| download_file(&f)
                                                        >
                                                            {label}
                                                        </button>
                                                    }
                                                }).collect_view()}
                                            </div>
                                        })
                                    } else {
                                        None
                                    }}

                                    {out_text.map(|txt| {
                                        let txt_copy = txt.clone();
                                        view! {
                                            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                                                <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                                                    <span class="font-semibold">"Output"</span>
                                                    <div class="flex items-center gap-2">
                                                        {if !on_demand {
                                                            Some(view! {
                                                                <button
                                                                    class="px-2 py-0.5 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500"
                                                                    on:click=move |_| nonce.update(|n| *n += 1)
                                                                >
                                                                    "Refresh"
                                                                </button>
                                                            })
                                                        } else { None }}
                                                        <button
                                                            class="px-2.5 py-0.5 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500 font-medium"
                                                            on:click=move |_| {
                                                                copy_to_clipboard(txt_copy.clone());
                                                                state.show_toast("Copied output to clipboard");
                                                            }
                                                        >
                                                            "Copy"
                                                        </button>
                                                    </div>
                                                </div>
                                                <pre id="generic-tool-output" class="p-3.5 bg-stone-50/70 dark:bg-[#141311]/50 font-mono text-xs leading-relaxed whitespace-pre-wrap break-words max-h-[420px] overflow-y-auto">{txt}</pre>
                                            </div>
                                        }
                                    })}

                                    {if !meta_pairs.is_empty() {
                                        Some(view! {
                                            <div class="flex flex-wrap gap-2 text-xs font-mono">
                                                {meta_pairs.into_iter().map(|(k, v)| view! {
                                                    <span class="px-2.5 py-1 rounded-md border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] text-stone-600 dark:text-stone-400">
                                                        {k} ": " <strong class="text-stone-900 dark:text-stone-100">{v}</strong>
                                                    </span>
                                                }).collect_view()}
                                            </div>
                                        })
                                    } else {
                                        None
                                    }}
                                </div>
                            }.into_any()
                        }
                        Some(Err(err)) => view! {
                            <div class="rounded-xl border border-rose-300 dark:border-rose-800 bg-rose-50 dark:bg-rose-950/30 p-4 text-xs font-mono text-rose-700 dark:text-rose-300">
                                {err}
                            </div>
                        }.into_any(),
                        None => view! {
                            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-6 text-center text-xs text-stone-500">
                                {if !on_demand { "Loading tools..." } else if needs_file { "Select input file(s) and click Run Tool to process locally." } else { "Click Run Tool. Everything happens on your device." }}
                            </div>
                        }.into_any(),
                    }}
                </div>
            </div>
        </div>
    }
    .into_any()
}
