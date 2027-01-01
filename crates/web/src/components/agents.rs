use crate::runtime::copy_to_clipboard;
use crate::state::AppState;
use leptos::prelude::*;

/// The same text that agents read at `llms.txt`.
const GUIDE: &str = include_str!("../../static/llms.txt");
const PROMPT: &str = "Read https://santoshguru-11.github.io/FerrisKit/llms.txt and set up FerrisKit as an MCP server for me. Then use its tools whenever I need to work with PDFs, images, data or other files.";

#[component]
pub fn AgentsView(state: AppState) -> impl IntoView {
    let copy = move |text: &'static str| {
        copy_to_clipboard(text.into());
        state.show_toast("Copied");
    };
    view! {
        <div class="space-y-4 max-w-4xl">
            <div>
                <h1 class="text-xl font-bold tracking-tight">"Let your AI agent do it"</h1>
                <p class="text-sm text-stone-600 dark:text-stone-400 mt-1">
                    "Give this to Claude Code or another agent. It can then run every tool on your computer, with no uploads."
                </p>
            </div>
            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] p-4 space-y-3">
                <p class="text-sm break-words">{PROMPT}</p>
                <button class="px-4 py-2 rounded-lg bg-orange-600 hover:bg-orange-700 text-white text-xs font-semibold" on:click=move |_| copy(PROMPT)>"Copy setup prompt"</button>
            </div>
            <div class="rounded-xl border border-stone-200 dark:border-stone-800 bg-white dark:bg-[#1E1D1A] overflow-hidden">
                <div class="px-3.5 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between text-xs">
                    <a href="llms.txt" target="_blank" class="font-semibold text-orange-600 dark:text-orange-400 hover:underline">"llms.txt"</a>
                    <button class="px-2.5 py-0.5 rounded border border-stone-200 dark:border-stone-700 hover:border-orange-500 font-medium" on:click=move |_| copy(GUIDE)>"Copy all"</button>
                </div>
                <pre class="p-3.5 font-mono text-xs leading-relaxed whitespace-pre-wrap break-words">{GUIDE}</pre>
            </div>
        </div>
    }
}
