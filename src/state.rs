//! Shared reactive state for the EPUB reader workstation.

use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use dioxus::prelude::*;

use crate::annotation::store::{AnnotationStore, BookAnnotationFile};
use crate::annotation::{Annotation, HighlightColor, TextAnnotationStyle};
use crate::epub::{BookMetadata, EpubBook, SearchHit, TocItem};
use crate::pdf::{PdfDoc, parse_pdf_page_href, pdf_page_href};
use crate::prefs::{PdfZoomMode, PrefsStore, ReaderPrefs};

/// Unified open document: either a reflowable EPUB book or a fixed-layout PDF file.
#[derive(Debug, Clone)]
pub enum BookDocument {
  Epub(Arc<EpubBook>),
  Pdf(Arc<PdfDoc>),
}

impl BookDocument {
  pub fn from_path(path: &Path) -> Result<Self, String> {
    let is_pdf = path
      .extension()
      .and_then(|e| e.to_str())
      .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if is_pdf {
      PdfDoc::from_path(path)
        .map(|doc| Self::Pdf(Arc::new(doc)))
        .map_err(|err| err.to_string())
    } else {
      EpubBook::from_path(path)
        .map(|book| Self::Epub(Arc::new(book)))
        .map_err(|err| err.to_string())
    }
  }

  pub fn is_pdf(&self) -> bool {
    matches!(self, Self::Pdf(_))
  }

  pub fn as_epub(&self) -> Option<&Arc<EpubBook>> {
    match self {
      Self::Epub(book) => Some(book),
      Self::Pdf(_) => None,
    }
  }

  pub fn as_pdf(&self) -> Option<&Arc<PdfDoc>> {
    match self {
      Self::Pdf(doc) => Some(doc),
      Self::Epub(_) => None,
    }
  }

  pub fn metadata(&self) -> &BookMetadata {
    match self {
      Self::Epub(book) => &book.metadata,
      Self::Pdf(doc) => &doc.metadata,
    }
  }

  pub fn source_path(&self) -> Option<&Path> {
    match self {
      Self::Epub(book) => book.source_path.as_deref(),
      Self::Pdf(doc) => Some(doc.path.as_path()),
    }
  }

  /// Returns the title for the native OS window title bar: the currently opened
  /// file name (e.g. `Metal_by_Tutorials.pdf` / `book.epub`), falling back to
  /// the document title or app name for in-memory/demo books.
  pub fn window_title(&self) -> String {
    if let Some(name) = self
      .source_path()
      .and_then(|p| p.file_name())
      .and_then(|n| n.to_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      return name.to_string();
    }
    let title = self.metadata().title.trim();
    if !title.is_empty() {
      return title.to_string();
    }
    "Folio".to_string()
  }

  pub fn toc(&self) -> &[TocItem] {
    match self {
      Self::Epub(book) => &book.toc,
      Self::Pdf(doc) => &doc.toc,
    }
  }

  pub fn section_count(&self) -> usize {
    match self {
      Self::Epub(book) => book.chapters.len(),
      Self::Pdf(doc) => doc.page_count.max(1),
    }
  }

  pub fn section_href(&self, index: usize) -> String {
    match self {
      Self::Epub(book) => book
        .chapters
        .get(index)
        .map(|c| c.href.clone())
        .unwrap_or_default(),
      Self::Pdf(_) => pdf_page_href(index + 1),
    }
  }

  pub fn section_title(&self, index: usize) -> String {
    match self {
      Self::Epub(book) => book
        .chapters
        .get(index)
        .map(|c| c.title.clone())
        .unwrap_or_else(|| "无章节内容".to_string()),
      Self::Pdf(_) => format!("第 {} 页", index + 1),
    }
  }

  pub fn section_index_by_href(&self, href: &str) -> Option<usize> {
    match self {
      Self::Epub(book) => book.chapter_index_by_href(href),
      Self::Pdf(doc) => parse_pdf_page_href(href)
        .map(|p| p.saturating_sub(1).min(doc.page_count.saturating_sub(1))),
    }
  }

  pub fn section_order(&self) -> Vec<String> {
    match self {
      Self::Epub(book) => book.chapters.iter().map(|c| c.href.clone()).collect(),
      Self::Pdf(doc) => (1..=doc.page_count.max(1)).map(pdf_page_href).collect(),
    }
  }

  pub fn search_epub(&self, query: &str, max_hits: usize) -> Vec<SearchHit> {
    match self {
      Self::Epub(book) => book.search(query, max_hits),
      Self::Pdf(_) => Vec::new(),
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderToolMode {
  Select,
  AreaBox,
}

/// Shared backing store for the desktop custom asset handlers (`/epub-res/...` & `/pdf-res/...`).
pub type SharedBookHandle = Arc<RwLock<BookDocument>>;

/// Application-wide reader state provided through Dioxus context.
#[derive(Clone, Copy)]
pub struct ReaderState {
  pub book: Signal<BookDocument>,
  pub is_loading_book: Signal<bool>,
  pub loading_seq: Signal<u64>,
  pub chapter_index: Signal<usize>,
  /// Incremented on explicit chapter/page navigation (TOC click, prev/next, jump)
  /// so the PDF viewport scrolls programmatically without fighting passive scroll updates.
  pub pdf_nav_seq: Signal<u64>,
  pub scroll_ratio: Signal<f64>,
  /// One-shot scroll ratio to restore right after loading a book's saved chapter.
  pub restore_scroll_ratio: Signal<Option<f64>>,
  pub pending_fragment: Signal<Option<String>>,
  pub scroll_to_annotation: Signal<Option<String>>,
  /// Pending `(query, occurrence_in_chapter)` to scroll & highlight in the reader viewport.
  pub scroll_to_match: Signal<Option<(String, usize)>>,
  /// Latest asynchronous full-text search hits returned by the PDF.js worker.
  pub pdf_search_hits: Signal<Vec<SearchHit>>,
  pub pdf_searching: Signal<bool>,
  pub annotations: Signal<Vec<Annotation>>,
  pub active_tool: Signal<ReaderToolMode>,
  pub default_color: Signal<HighlightColor>,
  pub default_style: Signal<TextAnnotationStyle>,
  pub prefs: Signal<ReaderPrefs>,
  pub selected_annotation_id: Signal<Option<String>>,
  /// Holds the most recently deleted annotation `(original_index, annotation)` for Toast Undo.
  pub last_deleted_annotation: Signal<Option<(usize, Annotation)>>,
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
  pub fn provide(initial_book: BookDocument, shared_book: SharedBookHandle) -> Self {
    let store = AnnotationStore::default_location();
    let prefs_store = PrefsStore::default_location();
    let initial_prefs = prefs_store.load();

    let meta = initial_book.metadata();
    let loaded = store
      .load_with_legacy(&meta.id, meta.legacy_id.as_deref(), &meta.title)
      .unwrap_or_else(|_| BookAnnotationFile::empty(&meta.id, &meta.title));
    let initial_chapter = if initial_book.is_pdf() {
      // PDF page count is confirmed asynchronously by PDF.js once loaded.
      loaded.last_chapter_index
    } else {
      loaded
        .last_chapter_index
        .min(initial_book.section_count().saturating_sub(1))
    };
    let initial_scroll = loaded.last_scroll_ratio.clamp(0.0, 1.0);
    let initial_restore = (initial_scroll > 0.005).then_some(initial_scroll);

    let initial_show_toc = initial_prefs.show_toc;
    let initial_show_inspector = initial_prefs.show_inspector;
    let initial_left_size = initial_prefs.left_panel_size.clamp(14.0, 34.0);
    let initial_right_size = initial_prefs.right_panel_size.clamp(18.0, 40.0);

    let state = Self {
      book: use_signal(|| initial_book),
      is_loading_book: use_signal(|| false),
      loading_seq: use_signal(|| 0),
      chapter_index: use_signal(|| initial_chapter),
      pdf_nav_seq: use_signal(|| 0),
      scroll_ratio: use_signal(|| initial_scroll),
      restore_scroll_ratio: use_signal(|| initial_restore),
      pending_fragment: use_signal(|| None),
      scroll_to_annotation: use_signal(|| None),
      scroll_to_match: use_signal(|| None),
      pdf_search_hits: use_signal(Vec::new),
      pdf_searching: use_signal(|| false),
      annotations: use_signal(|| loaded.annotations),
      active_tool: use_signal(|| ReaderToolMode::Select),
      default_color: use_signal(|| HighlightColor::Yellow),
      default_style: use_signal(|| TextAnnotationStyle::Highlight),
      prefs: use_signal(|| initial_prefs),
      selected_annotation_id: use_signal(|| None),
      last_deleted_annotation: use_signal(|| None),
      status_banner: use_signal(|| None),
      toast_seq: use_signal(|| 0),
      command_open: use_signal(|| false),
      show_toc: use_signal(|| initial_show_toc),
      show_inspector: use_signal(|| initial_show_inspector),
      left_panel_size: use_signal(|| initial_left_size),
      right_panel_size: use_signal(|| initial_right_size),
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
    if let Err(err) = self.prefs_store.read().save(&snapshot) {
      self.notify(format!("保存偏好设置失败：{err}"));
    }
  }

  pub fn open_file_picker(self) {
    let mut dialog = rfd::FileDialog::new()
      .add_filter("EPUB / PDF 文档", &["epub", "EPUB", "pdf", "PDF"])
      .add_filter("EPUB 电子书", &["epub", "EPUB"])
      .add_filter("PDF 文档", &["pdf", "PDF"]);
    if let Some(dir) = self.prefs.read().preferred_open_dir() {
      dialog = dialog.set_directory(dir);
    }
    if let Some(path) = dialog.pick_file() {
      self.open_book_from_path(&path);
    }
  }

  pub fn toggle_toc(mut self) {
    let next = !(self.show_toc)();
    self.show_toc.set(next);
    self.update_prefs(|p| p.show_toc = next);
  }

  pub fn toggle_inspector(mut self) {
    let next = !(self.show_inspector)();
    self.show_inspector.set(next);
    self.update_prefs(|p| p.show_inspector = next);
  }

  pub fn commit_left_panel_size(mut self, size: f64) {
    let clamped = size.clamp(14.0, 34.0);
    self.left_panel_size.set(clamped);
    self.update_prefs(|p| p.left_panel_size = clamped);
  }

  pub fn commit_right_panel_size(mut self, size: f64) {
    let clamped = size.clamp(18.0, 40.0);
    self.right_panel_size.set(clamped);
    self.update_prefs(|p| p.right_panel_size = clamped);
  }

  pub fn adjust_font_size(self, delta: f64) {
    if self.book.read().is_pdf() {
      let step = if delta >= 0.0 { 0.15 } else { -0.15 };
      let mut next_scale = 1.0;
      self.update_prefs(|p| {
        p.pdf_zoom_mode = PdfZoomMode::Custom;
        p.pdf_scale = (p.pdf_scale + step).clamp(0.5, 3.0);
        next_scale = p.pdf_scale;
      });
      self.notify(format!("PDF 缩放：{}%", (next_scale * 100.0).round() as i32));
      return;
    }
    let mut next_size = 18.0;
    self.update_prefs(|p| {
      p.font_size_px = (p.font_size_px + delta).clamp(14.0, 28.0);
      next_size = p.font_size_px;
    });
    self.notify(format!("正文字号：{} px", next_size as i32));
  }

  pub fn reset_font_size(self) {
    if self.book.read().is_pdf() {
      self.update_prefs(|p| {
        p.pdf_zoom_mode = PdfZoomMode::FitWidth;
        p.pdf_scale = 1.0;
      });
      self.notify("PDF 已恢复适应宽度");
      return;
    }
    self.update_prefs(|p| p.font_size_px = 18.0);
    self.notify("正文字号已恢复默认 (18 px)");
  }

  /// Opens an EPUB or PDF file asynchronously on a blocking worker thread
  /// so large files never stall the UI thread.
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
      let result = tokio::task::spawn_blocking(move || BookDocument::from_path(&parse_path)).await;
      // Ignore stale completions if the user triggered another open while this one ran.
      if (self.loading_seq)() != seq {
        return;
      }
      self.is_loading_book.set(false);
      match result {
        Ok(Ok(doc)) => {
          let title = doc.metadata().title.clone();
          let authors = doc.metadata().authors.join(", ");
          let path_str = path_owned.to_string_lossy().to_string();
          self.update_prefs(|p| p.record_recent_book(title, authors, path_str));
          self.load_book(doc);
        }
        Ok(Err(err)) => self.notify(format!("打开文档失败：{err}")),
        Err(join_err) => self.notify(format!("解析任务异常：{join_err}")),
      }
    });
  }

  pub fn load_demo_book(self) {
    match EpubBook::demo_book() {
      Ok(book) => {
        self.update_prefs(|p| p.last_book_path = None);
        self.load_book(BookDocument::Epub(Arc::new(book)));
      }
      Err(err) => self.notify(format!("加载示例书失败：{err}")),
    }
  }

  pub fn load_book(mut self, new_book: BookDocument) {
    if let Ok(mut guard) = self.shared_book.read().write() {
      *guard = new_book.clone();
    }
    let meta = new_book.metadata();
    let is_pdf = new_book.is_pdf();
    let loaded = self
      .store
      .read()
      .load_with_legacy(&meta.id, meta.legacy_id.as_deref(), &meta.title)
      .unwrap_or_else(|_| BookAnnotationFile::empty(&meta.id, &meta.title));
    let chapter = if is_pdf {
      loaded.last_chapter_index
    } else {
      loaded
        .last_chapter_index
        .min(new_book.section_count().saturating_sub(1))
    };
    let saved_scroll = loaded.last_scroll_ratio.clamp(0.0, 1.0);

    self.book.set(new_book);
    self.chapter_index.set(chapter);
    self.scroll_ratio.set(saved_scroll);
    self.restore_scroll_ratio.set((saved_scroll > 0.005).then_some(saved_scroll));
    self.pending_fragment.set(None);
    self.scroll_to_annotation.set(None);
    self.scroll_to_match.set(None);
    self.pdf_search_hits.set(Vec::new());
    self.pdf_searching.set(false);
    self.selected_annotation_id.set(None);
    self.last_deleted_annotation.set(None);
    self.annotations.set(loaded.annotations);
    self.notify(if is_pdf { "已加载 PDF 文档" } else { "已加载电子书" });
  }

  /// Updates the active `PdfDoc` once PDF.js resolves its exact page count, outline, and metadata.
  pub fn update_pdf_loaded_info(
    mut self,
    book_id: &str,
    page_count: usize,
    title: Option<String>,
    authors: Vec<String>,
    toc: Vec<TocItem>,
  ) {
    let updated = {
      let current = self.book.read();
      match &*current {
        BookDocument::Pdf(pdf) if pdf.metadata.id == book_id => {
          Some(BookDocument::Pdf(Arc::new(pdf.with_loaded_info(
            page_count, title, authors, toc,
          ))))
        }
        _ => None,
      }
    };
    if let Some(doc) = updated {
      let clamped_page = (self.chapter_index)().min(doc.section_count().saturating_sub(1));
      if let Ok(mut guard) = self.shared_book.read().write() {
        *guard = doc.clone();
      }
      self.book.set(doc);
      if (self.chapter_index)() != clamped_page {
        self.chapter_index.set(clamped_page);
      }
    }
  }

  pub fn go_to_chapter(mut self, index: usize, fragment: Option<String>) {
    let max_idx = self.book.read().section_count().saturating_sub(1);
    let clamped = index.min(max_idx);
    self.chapter_index.set(clamped);
    self.pdf_nav_seq.set((self.pdf_nav_seq)().wrapping_add(1));
    self.scroll_ratio.set(0.0);
    self.restore_scroll_ratio.set(None);
    self.pending_fragment.set(fragment);
    self.persist();
  }

  /// Updates the current visible PDF page passively from scroll tracking without
  /// triggering programmatic scroll-into-view.
  pub fn record_pdf_visible_page(mut self, page_1based: usize) {
    let max_idx = self.book.read().section_count().saturating_sub(1);
    let idx = page_1based.saturating_sub(1).min(max_idx);
    if (self.chapter_index)() == idx {
      return;
    }
    self.chapter_index.set(idx);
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
    let target_idx = self.book.read().section_index_by_href(path);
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
    let removed = {
      let mut list = self.annotations.write();
      list
        .iter()
        .position(|a| a.id == id)
        .map(|idx| (idx, list.remove(idx)))
    };
    if let Some((idx, ann)) = removed {
      if self.selected_annotation_id.read().as_deref() == Some(id) {
        self.selected_annotation_id.set(None);
      }
      self.last_deleted_annotation.set(Some((idx, ann)));
      self.persist();
      self.notify_with_duration("已删除标注", Duration::from_secs(4), true);
    }
  }

  pub fn undo_delete_annotation(mut self) {
    let maybe_deleted = self.last_deleted_annotation.write().take();
    if let Some((idx, ann)) = maybe_deleted {
      let restored_id = ann.id.clone();
      {
        let mut list = self.annotations.write();
        let insert_at = idx.min(list.len());
        list.insert(insert_at, ann);
      }
      self.selected_annotation_id.set(Some(restored_id));
      self.persist();
      self.notify("已恢复标注");
    }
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
    if let Some(idx) = self.book.read().section_index_by_href(&href) {
      self.chapter_index.set(idx);
    }
    self.pending_fragment.set(None);
    self.scroll_to_match.set(None);
    self.selected_annotation_id.set(Some(ann_id.clone()));
    self.scroll_to_annotation.set(Some(ann_id));
  }

  pub fn jump_to_search_hit(mut self, chapter_index: usize, query: String, occurrence: usize) {
    let max_idx = self.book.read().section_count().saturating_sub(1);
    let clamped = chapter_index.min(max_idx);
    self.pending_fragment.set(None);
    self.scroll_to_annotation.set(None);
    self.chapter_index.set(clamped);
    self.scroll_to_match.set(Some((query, occurrence)));
    self.persist();
  }

  pub fn persist(self) {
    let book = self.book.read();
    let meta = book.metadata();
    let payload = BookAnnotationFile {
      schema_version: BookAnnotationFile::CURRENT_SCHEMA,
      book_id: meta.id.clone(),
      book_title: meta.title.clone(),
      last_chapter_index: (self.chapter_index)(),
      last_scroll_ratio: (self.scroll_ratio)(),
      annotations: self.annotations.read().clone(),
    };
    if let Err(err) = self.store.read().save(&payload) {
      self.notify(format!("保存标注失败：{err}"));
    }
  }

  pub fn notify(self, msg: impl Into<String>) {
    self.notify_with_duration(msg, Duration::from_secs(3), false);
  }

  fn notify_with_duration(mut self, msg: impl Into<String>, duration: Duration, keep_undo: bool) {
    if !keep_undo {
      self.last_deleted_annotation.set(None);
    }
    let next_seq = (self.toast_seq)().wrapping_add(1);
    self.toast_seq.set(next_seq);
    self.status_banner.set(Some(msg.into()));
    spawn(async move {
      tokio::time::sleep(duration).await;
      if (self.toast_seq)() == next_seq {
        self.status_banner.set(None);
        if keep_undo {
          self.last_deleted_annotation.set(None);
        }
      }
    });
  }
}

pub fn use_reader_state() -> ReaderState {
  use_context::<ReaderState>()
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;
  use std::path::PathBuf;

  #[test]
  fn window_title_uses_opened_filename_and_falls_back_to_book_title() {
    let base = std::env::temp_dir().join(format!("folio-title-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).expect("create temp dir");

    let pdf_path = base.join("Metal_by_Tutorials_v5.0.0.pdf");
    fs::write(&pdf_path, b"%PDF-1.7\n%mock body").expect("write mock pdf");
    let pdf_doc = BookDocument::from_path(&pdf_path).expect("load mock pdf");
    assert_eq!(pdf_doc.window_title(), "Metal_by_Tutorials_v5.0.0.pdf");

    let mut epub = EpubBook::empty_fallback();
    epub.source_path = Some(PathBuf::from("/books/The_Rust_Book.epub"));
    let epub_doc = BookDocument::Epub(Arc::new(epub));
    assert_eq!(epub_doc.window_title(), "The_Rust_Book.epub");

    let demo = BookDocument::Epub(Arc::new(EpubBook::demo_book().expect("demo book")));
    assert_eq!(demo.window_title(), demo.metadata().title);

    let _ = fs::remove_dir_all(&base);
  }
}
