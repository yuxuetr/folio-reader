mod annotation;
mod components;
mod epub;
mod prefs;
mod state;

use std::path::Path;
use std::sync::{Arc, RwLock};

use dioxus::desktop::wry::http::Response;
use dioxus::desktop::{Config, LogicalSize, WindowBuilder, use_asset_handler};
use dioxus::prelude::*;

use crate::components::app_shell::AppShell;
use crate::epub::{EPUB_ASSET_PREFIX, EpubBook};
use crate::prefs::PrefsStore;
use crate::state::{ReaderState, SharedBookHandle};

const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");
const READER_CSS: Asset = asset!("/assets/reader.css");
const FOLIO_LOGO: Asset = asset!("/assets/logo.svg");

fn main() {
  #[cfg(target_os = "macos")]
  reexec_without_polluted_dyld();

  let window = WindowBuilder::new()
    .with_title("Folio — EPUB Reader")
    .with_inner_size(LogicalSize::new(1360.0, 860.0))
    .with_min_inner_size(LogicalSize::new(920.0, 620.0));

  let config = Config::new().with_window(window);
  dioxus::LaunchBuilder::desktop().with_cfg(config).launch(App);
}

/// On macOS, inheriting `LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH` (e.g. pointing at
/// `/opt/homebrew/lib`) causes Apple's `ImageIO` / `ShareKit` inside `WKWebView`
/// to bind Homebrew's `libpng`/`libtiff`/`libjpeg` instead of the system dyld
/// shared cache, crashing with `EXC_ARM_DA_ALIGN` (`0xbad4007`).
/// Re-execing in place (preserving PID for `dx serve`) clears those vars before
/// AppKit/WebKit initialize.
#[cfg(target_os = "macos")]
fn reexec_without_polluted_dyld() {
  use std::os::unix::process::CommandExt;

  if std::env::var_os("EPUB_READER_CLEAN_DYLD").is_some() {
    return;
  }
  let polluted = std::env::var_os("LD_LIBRARY_PATH").is_some()
    || std::env::var_os("DYLD_LIBRARY_PATH").is_some()
    || std::env::var_os("DYLD_FALLBACK_LIBRARY_PATH").is_some();
  if !polluted {
    return;
  }
  if let Ok(exe) = std::env::current_exe() {
    let mut cmd = std::process::Command::new(exe);
    cmd
      .args(std::env::args_os().skip(1))
      .env_remove("LD_LIBRARY_PATH")
      .env_remove("DYLD_LIBRARY_PATH")
      .env_remove("DYLD_FALLBACK_LIBRARY_PATH")
      .env("EPUB_READER_CLEAN_DYLD", "1");
    let _ = cmd.exec();
  }
}

#[component]
fn App() -> Element {
  let initial_book = use_hook(|| {
    let saved_prefs = PrefsStore::default_location().load();
    if let Some(ref last_path) = saved_prefs.last_book_path {
      let path = Path::new(last_path);
      if path.exists()
        && let Ok(book) = EpubBook::from_path(path)
      {
        return book;
      }
    }
    EpubBook::demo_book().unwrap_or_else(|_| EpubBook {
      metadata: crate::epub::BookMetadata {
        id: "empty-book".to_string(),
        title: "Folio".to_string(),
        authors: Vec::new(),
        language: "zh-CN".to_string(),
        cover_href: None,
      },
      toc: Vec::new(),
      chapters: Vec::new(),
      resources: std::collections::HashMap::new(),
    })
  });

  let shared_book: SharedBookHandle =
    use_hook(|| Arc::new(RwLock::new(initial_book.clone())));

  // Register custom asset handler so `/epub-res/<archive-path>` serves embedded
  // EPUB images, SVGs, and fonts directly from memory without extracting to disk.
  let handler_book = shared_book.clone();
  let asset_mount = EPUB_ASSET_PREFIX.trim_start_matches('/');
  use_asset_handler(asset_mount, move |request, responder| {
    let raw_uri_path = request.uri().path();
    let prefix_with_slash = format!("/{asset_mount}/");
    let rel_path = raw_uri_path
      .strip_prefix(&prefix_with_slash)
      .or_else(|| raw_uri_path.strip_prefix('/'))
      .unwrap_or(raw_uri_path);

    let found = handler_book
      .read()
      .ok()
      .and_then(|book| book.resource(rel_path).cloned());

    let response = match found {
      Some(res) => Response::builder()
        .status(200)
        .header("Content-Type", res.mime_type.as_str())
        .header("Cache-Control", "no-store")
        .body(res.bytes),
      None => Response::builder()
        .status(404)
        .header("Content-Type", "text/plain")
        .body(b"EPUB resource not found".to_vec()),
    };

    if let Ok(resp) = response {
      responder.respond(resp);
    }
  });

  ReaderState::provide(initial_book, shared_book);

  rsx! {
    document::Link { rel: "icon", r#type: "image/svg+xml", href: FOLIO_LOGO }
    document::Stylesheet { href: TAILWIND_CSS }
    document::Stylesheet { href: READER_CSS }
    AppShell {}
  }
}
