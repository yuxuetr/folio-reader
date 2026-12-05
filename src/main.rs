#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod annotation;
mod components;
mod epub;
mod pdf;
mod prefs;
mod state;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use dioxus::desktop::tao::event::{Event, WindowEvent};
use dioxus::desktop::wry::http::Response;
use dioxus::desktop::{Config, LogicalSize, WindowBuilder, use_asset_handler, window};
use dioxus::prelude::*;
use tokio::sync::mpsc::{self, UnboundedReceiver};

use crate::components::app_shell::AppShell;
use crate::epub::{EPUB_ASSET_PREFIX, EpubBook};
use crate::pdf::{PDF_ASSET_PREFIX, PDF_JS_MJS, PDF_WORKER_MJS, parse_http_range, read_cmap};
use crate::prefs::PrefsStore;
use crate::state::{BookDocument, ReaderState, SharedBookHandle};

const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");
const READER_CSS: Asset = asset!("/assets/reader.css");
const FOLIO_LOGO: Asset = asset!("/assets/logo.svg");

/// Queues `.epub` paths delivered by macOS `Event::Opened` (both cold-launch and
/// while running) and extra CLI arguments until `App` mounts its receiver task.
static PENDING_OPEN_RX: OnceLock<Mutex<Option<UnboundedReceiver<PathBuf>>>> = OnceLock::new();
static INITIAL_CLI_BOOK: OnceLock<PathBuf> = OnceLock::new();

fn is_supported_doc_path(path: &Path) -> bool {
  path.exists()
    && path
      .extension()
      .and_then(|ext| ext.to_str())
      .is_some_and(|ext| {
        ext.eq_ignore_ascii_case("epub") || (ext.eq_ignore_ascii_case("pdf") && path.is_file())
      })
}

fn extract_cli_epub_paths<I>(args: I) -> Vec<PathBuf>
where
  I: IntoIterator<Item = OsString>,
{
  args
    .into_iter()
    .filter_map(|arg| {
      let s = arg.to_string_lossy();
      // Ignore macOS LaunchServices process serial number flags (-psn_0_...) and CLI options.
      if s.starts_with('-') {
        return None;
      }
      let path = PathBuf::from(arg);
      is_supported_doc_path(&path).then_some(path)
    })
    .collect()
}

fn main() {
  #[cfg(target_os = "macos")]
  reexec_without_polluted_dyld();

  let (open_tx, open_rx) = mpsc::unbounded_channel::<PathBuf>();
  let _ = PENDING_OPEN_RX.set(Mutex::new(Some(open_rx)));

  let cli_books = extract_cli_epub_paths(std::env::args_os().skip(1));
  if let Some(first) = cli_books.first() {
    let _ = INITIAL_CLI_BOOK.set(first.clone());
  }

  let window_builder = WindowBuilder::new()
    .with_title("Folio — EPUB & PDF Reader")
    .with_inner_size(LogicalSize::new(1360.0, 860.0))
    .with_min_inner_size(LogicalSize::new(920.0, 620.0));

  let event_tx = open_tx;
  let config = Config::new()
    .with_window(window_builder)
    .with_custom_event_handler(move |event, _target| match event {
      Event::Opened { urls } => {
        for url in urls {
          if let Ok(path) = url.to_file_path()
            && is_supported_doc_path(&path)
          {
            let _ = event_tx.send(path);
          }
        }
      }
      Event::WindowEvent {
        event: WindowEvent::DroppedFile(path),
        ..
      } if is_supported_doc_path(path) => {
        let _ = event_tx.send(path.clone());
      }
      _ => {}
    });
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
    let prefs_store = PrefsStore::default_location();
    let mut saved_prefs = prefs_store.load();

    // Priority 1: Explicit `.epub` or `.pdf` passed via CLI (e.g. `folio-reader book.pdf`).
    if let Some(cli_path) = INITIAL_CLI_BOOK.get()
      && let Ok(doc) = BookDocument::from_path(cli_path)
    {
      if let Some(parent) = cli_path.parent().and_then(|p| p.to_str()) {
        saved_prefs.last_open_dir = Some(parent.to_string());
      }
      let meta = doc.metadata();
      saved_prefs.record_recent_book(
        meta.title.clone(),
        meta.authors.join(", "),
        cli_path.to_string_lossy().to_string(),
      );
      let _ = prefs_store.save(&saved_prefs);
      return doc;
    }

    // Priority 2: Resume last-read local EPUB or PDF.
    if let Some(ref last_path) = saved_prefs.last_book_path {
      let path = Path::new(last_path);
      if path.exists()
        && let Ok(doc) = BookDocument::from_path(path)
      {
        return doc;
      }
    }

    // Priority 3: Built-in bilingual demo book.
    BookDocument::Epub(Arc::new(
      EpubBook::demo_book().unwrap_or_else(|_| EpubBook::empty_fallback()),
    ))
  });

  let shared_book: SharedBookHandle = use_hook(|| Arc::new(RwLock::new(initial_book.clone())));

  // Register custom asset handler so `/epub-res/<archive-path>` serves embedded
  // EPUB images, SVGs, and fonts directly on demand without extracting to disk.
  let handler_book = shared_book.clone();
  let asset_mount = EPUB_ASSET_PREFIX.trim_start_matches('/');
  use_asset_handler(asset_mount, move |request, responder| {
    let raw_uri_path = request.uri().path();
    let prefix_with_slash = format!("/{asset_mount}/");
    let rel_path = raw_uri_path
      .strip_prefix(&prefix_with_slash)
      .or_else(|| raw_uri_path.strip_prefix('/'))
      .unwrap_or(raw_uri_path);

    let doc = handler_book.read().ok().map(|guard| guard.clone());
    let found = doc.and_then(|d| d.as_epub().and_then(|book| book.resource(rel_path)));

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

  // Register custom asset handler for offline PDF.js, compressed CMaps, and HTTP Range
  // streaming of the active local PDF file (`/pdf-res/file`).
  let pdf_handler_book = shared_book.clone();
  let pdf_mount = PDF_ASSET_PREFIX.trim_start_matches('/');
  use_asset_handler(pdf_mount, move |request, responder| {
    let raw_uri_path = request.uri().path();
    let prefix_with_slash = format!("/{pdf_mount}/");
    let rel_path = raw_uri_path
      .strip_prefix(&prefix_with_slash)
      .or_else(|| raw_uri_path.strip_prefix('/'))
      .unwrap_or(raw_uri_path);

    let response = match rel_path {
      "pdf.min.mjs" => Response::builder()
        .status(200)
        .header("Content-Type", "text/javascript; charset=utf-8")
        .header("Cache-Control", "public, max-age=86400")
        .body(PDF_JS_MJS.to_vec()),
      "pdf.worker.min.mjs" => Response::builder()
        .status(200)
        .header("Content-Type", "text/javascript; charset=utf-8")
        .header("Cache-Control", "public, max-age=86400")
        .body(PDF_WORKER_MJS.to_vec()),
      path if path.starts_with("cmaps/") => {
        let cmap_name = path.trim_start_matches("cmaps/");
        match read_cmap(cmap_name) {
          Some(bytes) => Response::builder()
            .status(200)
            .header("Content-Type", "application/octet-stream")
            .header("Cache-Control", "public, max-age=86400")
            .body(bytes),
          None => Response::builder()
            .status(404)
            .header("Content-Type", "text/plain")
            .body(b"CMap not found".to_vec()),
        }
      }
      "file" => {
        let active_pdf = pdf_handler_book
          .read()
          .ok()
          .and_then(|guard| guard.as_pdf().cloned());
        let Some(pdf_doc) = active_pdf else {
          if let Ok(resp) = Response::builder()
            .status(404)
            .header("Content-Type", "text/plain")
            .body(b"No active PDF document".to_vec())
          {
            responder.respond(resp);
          }
          return;
        };

        let total = pdf_doc.file_size;
        let is_head = request.method().as_str().eq_ignore_ascii_case("HEAD");
        let range_header = request
          .headers()
          .get("range")
          .and_then(|v| v.to_str().ok());

        if let Some(range_str) = range_header {
          match parse_http_range(range_str, total) {
            Some((start, end)) => match pdf_doc.read_range(start, end) {
              Ok(chunk) => {
                let actual_end = start + (chunk.len() as u64).saturating_sub(1);
                let len = chunk.len();
                Response::builder()
                  .status(206)
                  .header("Content-Type", "application/pdf")
                  .header("Accept-Ranges", "bytes")
                  .header("Content-Range", format!("bytes {start}-{actual_end}/{total}"))
                  .header("Content-Length", len.to_string())
                  .header("Cache-Control", "no-store")
                  .body(if is_head { Vec::new() } else { chunk })
              }
              Err(_) => Response::builder()
                .status(500)
                .header("Content-Type", "text/plain")
                .body(b"Failed to read PDF range".to_vec()),
            },
            None => Response::builder()
              .status(416)
              .header("Content-Range", format!("bytes */{total}"))
              .body(Vec::new()),
          }
        } else if is_head {
          Response::builder()
            .status(200)
            .header("Content-Type", "application/pdf")
            .header("Accept-Ranges", "bytes")
            .header("Content-Length", total.to_string())
            .header("Cache-Control", "no-store")
            .body(Vec::new())
        } else {
          match pdf_doc.read_all() {
            Ok(bytes) => Response::builder()
              .status(200)
              .header("Content-Type", "application/pdf")
              .header("Accept-Ranges", "bytes")
              .header("Content-Length", bytes.len().to_string())
              .header("Cache-Control", "no-store")
              .body(bytes),
            Err(_) => Response::builder()
              .status(500)
              .header("Content-Type", "text/plain")
              .body(b"Failed to read PDF file".to_vec()),
          }
        }
      }
      _ => Response::builder()
        .status(404)
        .header("Content-Type", "text/plain")
        .body(b"PDF resource not found".to_vec()),
    };

    if let Ok(resp) = response {
      responder.respond(resp);
    }
  });

  let state = ReaderState::provide(initial_book, shared_book);

  // Keep the native window title bar synced with the currently opened file name.
  use_effect(move || {
    let title = state.book.read().window_title();
    window().set_title(&title);
  });

  // Consume `.epub` files opened via Finder double-click, "Open With", or Dock drop
  // (works for both cold launch and already-running instances).
  use_effect(move || {
    let maybe_rx = PENDING_OPEN_RX
      .get()
      .and_then(|cell| cell.lock().ok())
      .and_then(|mut guard| guard.take());
    if let Some(mut rx) = maybe_rx {
      spawn(async move {
        while let Some(path) = rx.recv().await {
          state.open_book_from_path(&path);
          let desktop = window();
          desktop.set_minimized(false);
          desktop.set_focus();
        }
      });
    }
  });

  rsx! {
    document::Link { rel: "icon", r#type: "image/svg+xml", href: FOLIO_LOGO }
    document::Stylesheet { href: TAILWIND_CSS }
    document::Stylesheet { href: READER_CSS }
    AppShell {}
  }
}

#[cfg(test)]
mod launch_tests {
  use super::*;
  use std::fs;

  #[test]
  fn extract_cli_epub_paths_filters_psn_flags_and_accepts_files_and_dirs() {
    let base = std::env::temp_dir().join(format!("folio-cli-open-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).expect("create temp test dir");

    let epub_file = base.join("book.epub");
    fs::write(&epub_file, b"PK").expect("create mock epub file");

    let pdf_file = base.join("paper.pdf");
    fs::write(&pdf_file, b"%PDF-1.7").expect("create mock pdf file");

    let apple_books_dir = base.join("Unpacked.EPUB");
    fs::create_dir_all(&apple_books_dir).expect("create mock epub dir");

    let txt_file = base.join("other.txt");
    fs::write(&txt_file, b"plain").expect("create mock txt file");

    let missing_epub = base.join("missing.epub");

    let parsed = extract_cli_epub_paths(vec![
      OsString::from("-psn_0_123456"),
      OsString::from("--flag"),
      epub_file.clone().into_os_string(),
      pdf_file.clone().into_os_string(),
      txt_file.into_os_string(),
      missing_epub.into_os_string(),
      apple_books_dir.clone().into_os_string(),
    ]);

    assert_eq!(parsed, vec![epub_file, pdf_file, apple_books_dir]);
    let _ = fs::remove_dir_all(&base);
  }
}
