//! Shared reactive state for the EPUB reader workstation.

use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use dioxus::prelude::*;

use crate::annotation::store::{AnnotationStore, BookAnnotationFile};
use crate::annotation::{Annotation, HighlightColor, TextAnnotationStyle};
use crate::epub::EpubBook;
use crate::prefs::{PrefsStore, ReaderPrefs};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderToolMode {
  Select,
  AreaBox,
}

/// Shared backing store for the desktop custom asset handler (`/epub-res/...`).
/// Uses `Arc<EpubBook>` so the UI state and custom protocol handler share a single
/// allocation without cloning megabytes of chapters or resources.
pub type SharedBookHandle = Arc<RwLock<Arc<EpubBook>>>;

/// Application-wide reader state provided through Dioxus context.
#[derive(Clone, Copy)]
pub struct ReaderState {
  pub book: Signal<Arc<EpubBook>>,
  pub is_loading_book: Signal<bool>,
  pub loading_seq: Signal<u64>,
  pub chapter_index: Signal<usize>,
  pub scroll_ratio: Signal<f64>,
  /// One-shot scroll ratio to restore right after loading a book's saved chapter.
  pub restore_scroll_ratio: Signal<Option<f64>>,
  pub pending_fragment: Signal<Option<String>>,
  pub scroll_to_annotation: Signal<Option<String>>,
  /// Pending `(query, occurrence_in_chapter)` to scroll & highlight in the reader viewport.
  pub scroll_to_match: Signal<Option<(String, usize)>>,
  pub annotations: Signal<Vec<Annotation>>,
  pub active_tool: Signal<ReaderToolMode>,
  pub default_color: Signal<HighlightColor>,
  pub default_style: Signal<TextAnnotationStyle>,
  pub prefs: Signal<ReaderPrefs>,
  pub selected_annotation_id: Signal<Option<String>>,
  pub status_banner: Signal<Option<String>>,
  pub toast_seq: Signal<u64>,
  pub command_open: Signal<bool>,
  pub show_toc: Signal<bool>,
  pub show_inspector: Signal<bool>,
  pub left_panel_size: Signal<f64>,
  pub right_panel_size: Signal<f64>,
  pub shared_book: CopyValue<SharedBookHandle>,
  pub store: CopyValue<AnnotationStore>,
  pub prefs_store: CopyValue<PrefsStore>,
}

impl ReaderState {
  pub fn provide(initial_book: Arc<EpubBook>, shared_book: SharedBookHandle) -> Self {
    let store = AnnotationStore::default_location();
    let prefs_store = PrefsStore::default_location();
    let initial_prefs = prefs_store.load();

    let loaded = store
      .load_with_legacy(
        &initial_book.metadata.id,
        initial_book.metadata.legacy_id.as_deref(),
        &initial_book.metadata.title,
      )
      .unwrap_or_else(|_| {
        BookAnnotationFile::empty(&initial_book.metadata.id, &initial_book.metadata.title)
      });
    let initial_chapter = loaded
      .last_chapter_index
      .min(initial_book.chapters.len().saturating_sub(1));
    let initial_scroll = loaded.last_scroll_ratio.clamp(0.0, 1.0);
    let initial_restore = (initial_scroll > 0.005).then_some(initial_scroll);

    let state = Self {
      book: use_signal(|| initial_book),
      is_loading_book: use_signal(|| false),
      loading_seq: use_signal(|| 0),
      chapter_index: use_signal(|| initial_chapter),
      scroll_ratio: use_signal(|| initial_scroll),
      restore_scroll_ratio: use_signal(|| initial_restore),
      pending_fragment: use_signal(|| None),
      scroll_to_annotation: use_signal(|| None),
      scroll_to_match: use_signal(|| None),
      annotations: use_signal(|| loaded.annotations),
      active_tool: use_signal(|| ReaderToolMode::Select),
      default_color: use_signal(|| HighlightColor::Yellow),
      default_style: use_signal(|| TextAnnotationStyle::Highlight),
      prefs: use_signal(|| initial_prefs),
      selected_annotation_id: use_signal(|| None),
      status_banner: use_signal(|| None),
      toast_seq: use_signal(|| 0),
      command_open: use_signal(|| false),
      show_toc: use_signal(|| true),
      show_inspector: use_signal(|| true),
      left_panel_size: use_signal(|| 20.0),
      right_panel_size: use_signal(|| 25.0),
      shared_book: use_hook(|| CopyValue::new(shared_book)),
      store: use_hook(|| CopyValue::new(store)),
      prefs_store: use_hook(|| CopyValue::new(prefs_store)),
    };
    use_context_provider(|| state);
    state
  }

  /// Mutates preferences in memory (ideal for live slider drags) without disk I/O.
  pub fn mutate_prefs(mut self, f: impl FnOnce(&mut ReaderPrefs)) {
    let mut guard = self.prefs.write();
    f(&mut guard);
  }

  /// Mutates preferences and atomically persists them to disk.
  pub fn update_prefs(mut self, f: impl FnOnce(&mut ReaderPrefs)) {
    {
      let mut guard = self.prefs.write();
      f(&mut guard);
    }
    self.persist_prefs();
  }

  pub fn persist_prefs(self) {
    let snapshot = self.prefs.read().clone();
    let _ = self.prefs_store.read().save(&snapshot);
  }

  /// Opens an EPUB file or unpacked directory asynchronously on a blocking worker
  /// thread so large archives never stall the UI thread.
  pub fn open_book_from_path(mut self, path: &Path) {
    if let Some(parent) = path.parent().and_then(|p| p.to_str()) {
      let dir_str = parent.to_string();
      self.update_prefs(|p| p.last_open_dir = Some(dir_str));
    }
    let path_owned = path.to_path_buf();
    let seq = (self.loading_seq)().wrapping_add(1);
    self.loading_seq.set(seq);
    self.is_loading_book.set(true);

    spawn(async move {
      let parse_path = path_owned.clone();
      let result = tokio::task::spawn_blocking(move || EpubBook::from_path(&parse_path)).await;
      // Ignore stale completions if the user triggered another open while this one ran.
      if (self.loading_seq)() != seq {
        return;
      }
      self.is_loading_book.set(false);
      match result {
        Ok(Ok(book)) => {
          let title = book.metadata.title.clone();
          let authors = book.metadata.authors.join(", ");
          let path_str = path_owned.to_string_lossy().to_string();
          self.update_prefs(|p| p.record_recent_book(title, authors, path_str));
          self.load_book(Arc::new(book));
        }
        Ok(Err(err)) => self.notify(format!("打开 EPUB 失败：{err}")),
        Err(join_err) => self.notify(format!("解析任务异常：{join_err}")),
      }
    });
  }

  pub fn load_demo_book(self) {
    match EpubBook::demo_book() {
      Ok(book) => {
        self.update_prefs(|p| p.last_book_path = None);
        self.load_book(Arc::new(book));
      }
      Err(err) => self.notify(format!("加载示例书失败：{err}")),
    }
  }

  pub fn load_book(mut self, new_book: Arc<EpubBook>) {
    if let Ok(mut guard) = self.shared_book.read().write() {
      *guard = Arc::clone(&new_book);
    }
    let loaded = self
      .store
      .read()
      .load_with_legacy(
        &new_book.metadata.id,
        new_book.metadata.legacy_id.as_deref(),
        &new_book.metadata.title,
      )
      .unwrap_or_else(|_| {
        BookAnnotationFile::empty(&new_book.metadata.id, &new_book.metadata.title)
      });
    let chapter = loaded
      .last_chapter_index
      .min(new_book.chapters.len().saturating_sub(1));
    let saved_scroll = loaded.last_scroll_ratio.clamp(0.0, 1.0);

    self.book.set(new_book);
    self.chapter_index.set(chapter);
    self.scroll_ratio.set(saved_scroll);
    self.restore_scroll_ratio.set((saved_scroll > 0.005).then_some(saved_scroll));
    self.pending_fragment.set(None);
    self.scroll_to_annotation.set(None);
    self.scroll_to_match.set(None);
    self.selected_annotation_id.set(None);
    self.annotations.set(loaded.annotations);
    self.notify("已加载电子书");
  }

  pub fn go_to_chapter(mut self, index: usize, fragment: Option<String>) {
    let max_idx = self.book.read().chapters.len().saturating_sub(1);
    let clamped = index.min(max_idx);
    self.chapter_index.set(clamped);
    self.scroll_ratio.set(0.0);
    self.restore_scroll_ratio.set(None);
    self.pending_fragment.set(fragment);
    self.persist();
  }

  pub fn record_scroll_ratio(mut self, ratio: f64) {
    if !ratio.is_finite() {
      return;
    }
    let clamped = ratio.clamp(0.0, 1.0);
    if ((self.scroll_ratio)() - clamped).abs() < 0.005 {
      return;
    }
    self.scroll_ratio.set(clamped);
    self.persist();
  }

  pub fn go_to_href(self, raw_href: &str) {
    let (path, fragment) = match raw_href.split_once('#') {
      Some((p, f)) => (p, if f.is_empty() { None } else { Some(f.to_string()) }),
      None => (raw_href, None),
    };
    let target_idx = self.book.read().chapter_index_by_href(path);
    if let Some(idx) = target_idx {
      self.go_to_chapter(idx, fragment);
    }
  }

  pub fn add_annotation(mut self, annotation: Annotation) -> String {
    let id = annotation.id.clone();
    self.annotations.write().push(annotation);
    self.selected_annotation_id.set(Some(id.clone()));
    self.persist();
    id
  }

  pub fn update_annotation_color(mut self, id: &str, color: HighlightColor) {
    {
      let mut list = self.annotations.write();
      if let Some(ann) = list.iter_mut().find(|a| a.id == id) {
        ann.color = color;
        ann.touch();
      }
    }
    self.persist();
  }

  pub fn update_annotation_style(mut self, id: &str, style: TextAnnotationStyle) {
    {
      let mut list = self.annotations.write();
      if let Some(ann) = list.iter_mut().find(|a| a.id == id) {
        ann.style = style;
        ann.touch();
      }
    }
    self.persist();
  }

  pub fn update_annotation_note(mut self, id: &str, note: String) {
    {
      let mut list = self.annotations.write();
      if let Some(ann) = list.iter_mut().find(|a| a.id == id) {
        ann.note = note;
        ann.touch();
      }
    }
    self.persist();
  }

  pub fn delete_annotation(mut self, id: &str) {
    self.annotations.write().retain(|a| a.id != id);
    if self.selected_annotation_id.read().as_deref() == Some(id) {
      self.selected_annotation_id.set(None);
    }
    self.persist();
    self.notify("已删除标注");
  }

  pub fn jump_to_annotation(mut self, id: &str) {
    let target = self
      .annotations
      .read()
      .iter()
      .find(|a| a.id == id)
      .map(|a| (a.chapter_href.clone(), a.id.clone()));
    let Some((href, ann_id)) = target else {
      return;
    };
    if let Some(idx) = self.book.read().chapter_index_by_href(&href) {
      self.chapter_index.set(idx);
    }
    self.pending_fragment.set(None);
    self.scroll_to_match.set(None);
    self.selected_annotation_id.set(Some(ann_id.clone()));
    self.scroll_to_annotation.set(Some(ann_id));
  }

  pub fn jump_to_search_hit(mut self, chapter_index: usize, query: String, occurrence: usize) {
    let max_idx = self.book.read().chapters.len().saturating_sub(1);
    let clamped = chapter_index.min(max_idx);
    self.pending_fragment.set(None);
    self.scroll_to_annotation.set(None);
    self.chapter_index.set(clamped);
    self.scroll_to_match.set(Some((query, occurrence)));
    self.persist();
  }

  pub fn persist(self) {
    let book = self.book.read();
    let payload = BookAnnotationFile {
      schema_version: BookAnnotationFile::CURRENT_SCHEMA,
      book_id: book.metadata.id.clone(),
      book_title: book.metadata.title.clone(),
      last_chapter_index: (self.chapter_index)(),
      last_scroll_ratio: (self.scroll_ratio)(),
      annotations: self.annotations.read().clone(),
    };
    let _ = self.store.read().save(&payload);
  }

  pub fn notify(mut self, msg: impl Into<String>) {
    let next_seq = (self.toast_seq)().wrapping_add(1);
    self.toast_seq.set(next_seq);
    self.status_banner.set(Some(msg.into()));
    spawn(async move {
      tokio::time::sleep(Duration::from_secs(3)).await;
      if (self.toast_seq)() == next_seq {
        self.status_banner.set(None);
      }
    });
  }
}

pub fn use_reader_state() -> ReaderState {
  use_context::<ReaderState>()
}
