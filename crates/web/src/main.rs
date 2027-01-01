mod app;
mod catalog;
mod components;
mod engine;
mod runtime;
mod state;

use app::App;
use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    mount_to_body(App);
    if let Some(screen) = document().get_element_by_id("loading") {
        screen.remove();
    }
    // Starts once the page is on screen, so the tools are ready by the time one is opened.
    engine::start();
}
