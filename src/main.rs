mod annotation;
mod components;
mod epub;
mod state;

use dioxus::prelude::*;

fn main() {
  dioxus::launch(App);
}

#[component]
fn App() -> Element {
  rsx! {
    div { class: "min-h-screen bg-background text-foreground", "EPUB Reader" }
  }
}
