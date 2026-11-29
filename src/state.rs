//! Shared reactive state for the EPUB reader workstation.

use std::sync::{Arc, RwLock};

use dioxus::prelude::*;

use crate::annotation::store::{AnnotationStore, BookAnnotationFile};
use crate::annotation::{Annotation, HighlightColor, TextAnnotationStyle};
use crate::epub::EpubBook;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderTheme {
  Light,
  Sepia,
  Dark,
}

impl ReaderTheme {
  pub fn root_class(self) -> &'static str {
    match self {
      Self::Light => "theme-light",
      Self::Sepia => "theme-sepia",
      Self::Dark => "dark theme-dark",
    }
  }

  pub fn label_zh(self) -> &'static str {
    match self {
      Self::Light => "明亮",
      Self::Sepia => "护眼纸",
      Self::Dark => "暗黑",
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderFont {
  Serif,
  Sans,
  Mono,
}

impl ReaderFont {
  pub fn css_value(self) -> &'static str {
    match self {
      Self::Serif => r#""Songti SC", "Noto Serif CJK SC", "Iowan Old Style", Georgia, serif"#,
      Self::Sans => r#"-apple-system, BlinkMacSystemFont, "PingFang SC", "Helvetica Neue", sans-serif"#,
      Self::Mono => r#""SF Mono", ui-monospace, "JetBrains Mono", Menlo, monospace"#,
    }
  }

  pub fn key(self) -> &'static str {
    match self {
      Self::Serif => "serif",
      Self::Sans => "sans",
      Self::Mono => "mono",
    }
  }

  pub fn from_key(key: &str) -> Self {
    match key {
      "sans" => Self::Sans,
      "mono" => Self::Mono,
      _ => Self::Serif,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderToolMode {
  Select,
  AreaBox,
}

/// Shared backing store for the desktop custom asset handler (`/epub-res/...`).
pub type SharedBookHandle = Arc<RwLock<EpubBook>>;

/// Application-wide reader state provided through Dioxus context.
#[derive(Clone, Copy)]
pub struct ReaderState {
  pub book: Signal<EpubBook>,
  pub chapter_index: Signal<usize>,
  pub pending_fragment: Signal<Option<String>>,
  pub scroll_to_annotation: Signal<Option<String>>,
  pub annotations: Signal<Vec<Annotation>>,
  pub active_tool: Signal<ReaderToolMode>,
  pub default_color: Signal<HighlightColor>,
  pub default_style: Signal<TextAnnotationStyle>,
  pub theme: Signal<ReaderTheme>,
  pub font_family: Signal<ReaderFont>,
  pub font_size_px: Signal<f64>,
  pub line_height: Signal<f64>,
  pub max_width_px: Signal<f64>,
  pub selected_annotation_id: Signal<Option<String>>,
  pub status_banner: Signal<Option<String>>,
  pub command_open: Signal<bool>,
  pub show_toc: Signal<bool>,
  pub show_inspector: Signal<bool>,
  pub left_panel_size: Signal<f64>,
  pub right_panel_size: Signal<f64>,
  pub shared_book: CopyValue<SharedBookHandle>,
  pub store: CopyValue<AnnotationStore>,
}

impl ReaderState {
  pub fn provide(initial_book: EpubBook, shared_book: SharedBookHandle) -> Self {
    let store = AnnotationStore::default_location();
    let loaded = store
      .load(&initial_book.metadata.id, &initial_book.metadata.title)
      .unwrap_or_else(|_| {
        BookAnnotationFile::empty(&initial_book.metadata.id, &initial_book.metadata.title)
      });
    let initial_chapter = loaded
      .last_chapter_index
      .min(initial_book.chapters.len().saturating_sub(1));

    let state = Self {
      book: use_signal(|| initial_book),
      chapter_index: use_signal(|| initial_chapter),
      pending_fragment: use_signal(|| None),
      scroll_to_annotation: use_signal(|| None),
      annotations: use_signal(|| loaded.annotations),
      active_tool: use_signal(|| ReaderToolMode::Select),
      default_color: use_signal(|| HighlightColor::Yellow),
      default_style: use_signal(|| TextAnnotationStyle::Highlight),
      theme: use_signal(|| ReaderTheme::Light),
      font_family: use_signal(|| ReaderFont::Serif),
      font_size_px: use_signal(|| 18.0),
      line_height: use_signal(|| 1.75),
      max_width_px: use_signal(|| 740.0),
      selected_annotation_id: use_signal(|| None),
      status_banner: use_signal(|| None),
      command_open: use_signal(|| false),
      show_toc: use_signal(|| true),
      show_inspector: use_signal(|| true),
      left_panel_size: use_signal(|| 20.0),
      right_panel_size: use_signal(|| 25.0),
      shared_book: use_hook(|| CopyValue::new(shared_book)),
      store: use_hook(|| CopyValue::new(store)),
    };
    use_context_provider(|| state);
    state
  }

  pub fn load_book(mut self, new_book: EpubBook) {
    if let Ok(mut guard) = self.shared_book.read().write() {
      *guard = new_book.clone();
    }
    let loaded = self
      .store
      .read()
      .load(&new_book.metadata.id, &new_book.metadata.title)
      .unwrap_or_else(|_| {
        BookAnnotationFile::empty(&new_book.metadata.id, &new_book.metadata.title)
      });
    let chapter = loaded
      .last_chapter_index
      .min(new_book.chapters.len().saturating_sub(1));

    self.book.set(new_book);
    self.chapter_index.set(chapter);
    self.pending_fragment.set(None);
    self.scroll_to_annotation.set(None);
    self.selected_annotation_id.set(None);
    self.annotations.set(loaded.annotations);
    self.notify("已加载电子书");
  }

  pub fn go_to_chapter(mut self, index: usize, fragment: Option<String>) {
    let max_idx = self.book.read().chapters.len().saturating_sub(1);
    let clamped = index.min(max_idx);
    self.chapter_index.set(clamped);
    self.pending_fragment.set(fragment);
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
    self.selected_annotation_id.set(Some(ann_id.clone()));
    self.scroll_to_annotation.set(Some(ann_id));
  }

  pub fn persist(self) {
    let book = self.book.read();
    let payload = BookAnnotationFile {
      schema_version: BookAnnotationFile::CURRENT_SCHEMA,
      book_id: book.metadata.id.clone(),
      book_title: book.metadata.title.clone(),
      last_chapter_index: (self.chapter_index)(),
      annotations: self.annotations.read().clone(),
    };
    let _ = self.store.read().save(&payload);
  }

  pub fn notify(mut self, msg: impl Into<String>) {
    self.status_banner.set(Some(msg.into()));
  }
}

pub fn use_reader_state() -> ReaderState {
  use_context::<ReaderState>()
}
