//! Local atomic JSON persistence per book and Markdown notes export.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Annotation, AnnotationTarget};

/// Versioned on-disk container for a single book's annotations and last reading position.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BookAnnotationFile {
  pub schema_version: u32,
  pub book_id: String,
  pub book_title: String,
  pub last_chapter_index: usize,
  /// Normalized scroll progress within `last_chapter_index` in `[0.0, 1.0]`.
  #[serde(default)]
  pub last_scroll_ratio: f64,
  pub annotations: Vec<Annotation>,
}

impl BookAnnotationFile {
  pub const CURRENT_SCHEMA: u32 = 1;

  pub fn empty(book_id: &str, book_title: &str) -> Self {
    Self {
      schema_version: Self::CURRENT_SCHEMA,
      book_id: book_id.to_string(),
      book_title: book_title.to_string(),
      last_chapter_index: 0,
      last_scroll_ratio: 0.0,
      annotations: Vec::new(),
    }
  }
}

/// Manages reading and atomic writing of per-book annotation files.
#[derive(Debug, Clone)]
pub struct AnnotationStore {
  base_dir: PathBuf,
}

impl AnnotationStore {
  /// Default user data directory (`<app_data_dir>/annotations`), with transparent
  /// read fallback to legacy `~/.local/share/epub-reader/annotations`.
  pub fn default_location() -> Self {
    Self {
      base_dir: crate::prefs::app_data_dir().join("annotations"),
    }
  }

  #[cfg(test)]
  pub fn with_dir(base_dir: PathBuf) -> Self {
    Self { base_dir }
  }

  pub fn book_path(&self, book_id: &str) -> PathBuf {
    let safe_id: String = book_id
      .chars()
      .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
      .collect();
    self.base_dir.join(format!("{safe_id}.json"))
  }

  /// Loads persisted annotations for a book, checking `legacy_book_id` (pre-v0.2 ID)
  /// and legacy `~/.local/share/epub-reader/annotations` if the primary file is absent.
  pub fn load_with_legacy(
    &self,
    book_id: &str,
    legacy_book_id: Option<&str>,
    book_title: &str,
  ) -> io::Result<BookAnnotationFile> {
    if let Some(mut loaded) = self.try_load_single(book_id)? {
      loaded.book_id = book_id.to_string();
      return Ok(loaded);
    }
    if let Some(legacy_id) = legacy_book_id
      && let Some(mut loaded) = self.try_load_single(legacy_id)?
    {
      loaded.book_id = book_id.to_string();
      return Ok(loaded);
    }
    Ok(BookAnnotationFile::empty(book_id, book_title))
  }

  /// Loads persisted annotations for a book, returning an empty container if not yet saved.
  #[cfg(test)]
  pub fn load(&self, book_id: &str, book_title: &str) -> io::Result<BookAnnotationFile> {
    self.load_with_legacy(book_id, None, book_title)
  }

  fn try_load_single(&self, book_id: &str) -> io::Result<Option<BookAnnotationFile>> {
    let path = self.book_path(book_id);
    let effective = if path.exists() {
      path
    } else {
      let legacy = crate::prefs::legacy_app_data_dir().map(|dir| {
        let file_name = path.file_name().unwrap_or_default();
        dir.join("annotations").join(file_name)
      });
      match legacy {
        Some(p) if p.exists() => p,
        _ => return Ok(None),
      }
    };
    let raw = fs::read_to_string(&effective)?;
    serde_json::from_str::<BookAnnotationFile>(&raw)
      .map(Some)
      .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
  }

  /// Atomically persists a book's annotations via a temp file + rename.
  pub fn save(&self, data: &BookAnnotationFile) -> io::Result<PathBuf> {
    fs::create_dir_all(&self.base_dir)?;
    let target = self.book_path(&data.book_id);
    let tmp = target.with_extension("json.tmp");
    let serialized = serde_json::to_string_pretty(data)
      .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    fs::write(&tmp, serialized)?;
    fs::rename(&tmp, &target)?;
    Ok(target)
  }
}

/// Builds a filesystem-safe default Markdown filename from a book title.
pub fn sanitized_export_filename(book_title: &str) -> String {
  let cleaned: String = book_title
    .chars()
    .map(|c| {
      if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
        ' '
      } else {
        c
      }
    })
    .collect::<String>()
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
  let trimmed = cleaned.trim_matches('.');
  let stem: String = if trimmed.is_empty() {
    "folio-book".to_string()
  } else {
    trimmed.chars().take(64).collect()
  };
  format!("{stem}-notes.md")
}

/// Renders all annotations of a book into a structured Markdown notebook ordered by
/// book spine chapter sequence and in-chapter reading position.
pub fn export_markdown(
  book_title: &str,
  authors: &[String],
  chapter_order: &[String],
  annotations: &[Annotation],
) -> String {
  let mut out = String::new();
  let _ = writeln!(&mut out, "# {book_title}\n");
  if !authors.is_empty() {
    let _ = writeln!(&mut out, "- **作者**：{}", authors.join(", "));
  }
  let _ = writeln!(&mut out, "- **标注总数**：{}\n", annotations.len());

  if annotations.is_empty() {
    out.push_str("_暂无标注与笔记。_\n");
    return out;
  }

  // Map chapter_href -> spine index so chapters export in book reading order.
  let spine_rank: HashMap<&str, usize> = chapter_order
    .iter()
    .enumerate()
    .map(|(idx, href)| (href.as_str(), idx))
    .collect();

  // Group by chapter_href while retaining chapter title & deterministic fallback rank.
  let mut groups: Vec<(usize, &str, &str, Vec<&Annotation>)> = Vec::new();
  let mut href_to_group: HashMap<&str, usize> = HashMap::new();
  for ann in annotations {
    if let Some(&group_idx) = href_to_group.get(ann.chapter_href.as_str()) {
      groups[group_idx].3.push(ann);
    } else {
      let rank = spine_rank
        .get(ann.chapter_href.as_str())
        .copied()
        .unwrap_or(usize::MAX);
      let group_idx = groups.len();
      href_to_group.insert(ann.chapter_href.as_str(), group_idx);
      groups.push((
        rank,
        ann.chapter_href.as_str(),
        ann.chapter_title.as_str(),
        vec![ann],
      ));
    }
  }

  groups.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));

  for (_, _, chapter_title, mut items) in groups {
    items.sort_by_key(|a| annotation_reading_order_key(a));
    let _ = writeln!(&mut out, "## {chapter_title}\n");
    for ann in items {
      let _ = writeln!(
        &mut out,
        "- **[{} · {}]**",
        ann.kind_label_zh(),
        ann.color.label_full()
      );
      let excerpt = ann.display_excerpt().trim();
      if !excerpt.is_empty() {
        for line in excerpt.lines() {
          let _ = writeln!(&mut out, "  > {line}");
        }
      }
      let note = ann.note.trim();
      if !note.is_empty() {
        let _ = writeln!(&mut out, "\n  **批注**：{note}");
      }
      out.push('\n');
    }
  }

  out
}

fn annotation_reading_order_key(ann: &Annotation) -> (u8, usize, i64, i64) {
  match &ann.target {
    AnnotationTarget::TextRange {
      start_offset,
      end_offset,
      ..
    } => (0, *start_offset, *end_offset as i64, ann.created_at),
    AnnotationTarget::AreaBox {
      block_index,
      y_offset_px,
      ..
    } => (1, *block_index, *y_offset_px as i64, ann.created_at),
    AnnotationTarget::PdfText { page, rects, .. } => {
      let (y, x) = rects
        .first()
        .map(|r| ((r.y * 100_000.0) as i64, (r.x * 100_000.0) as i64))
        .unwrap_or((0, 0));
      (2, *page, y, x)
    }
    AnnotationTarget::PdfArea { page, rect, .. } => (
      2,
      *page,
      (rect.y * 100_000.0) as i64,
      (rect.x * 100_000.0) as i64,
    ),
  }
}

/// Writes exported Markdown to a user-selected file path.
pub fn write_markdown_file(path: &Path, markdown: &str) -> io::Result<()> {
  if let Some(parent) = path.parent()
    && !parent.as_os_str().is_empty()
  {
    fs::create_dir_all(parent)?;
  }
  fs::write(path, markdown)
}

#[cfg(test)]
mod tests {
  use std::env;

  use super::*;
  use crate::annotation::{HighlightColor, TextAnnotationStyle};

  #[test]
  fn store_roundtrips_text_and_area_annotations_atomically() {
    let temp_dir = env::temp_dir().join(format!("epub-reader-store-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    let store = AnnotationStore::with_dir(temp_dir.clone());

    let mut file = BookAnnotationFile::empty("book-abc123", "Test Book");
    file.last_chapter_index = 2;
    file.annotations.push(Annotation::new_text(
      "book-abc123".to_string(),
      "OEBPS/ch1.xhtml".to_string(),
      "第一章".to_string(),
      HighlightColor::Yellow,
      TextAnnotationStyle::WavyUnderline,
      10,
      24,
      "核心论点与实证".to_string(),
      "前置".to_string(),
      "后置".to_string(),
      "这里非常关键".to_string(),
    ));
    file.annotations.push(Annotation::new_area_box(
      "book-abc123".to_string(),
      "OEBPS/ch2.xhtml".to_string(),
      "第二章".to_string(),
      HighlightColor::Purple,
      4,
      0.12,
      18.0,
      0.65,
      120.0,
      "图 2-1 阅读闭环".to_string(),
      "重点复习此架构图".to_string(),
    ));

    let saved = store.save(&file).expect("save should succeed");
    assert!(saved.exists());
    assert!(!saved.with_extension("json.tmp").exists());

    let loaded = store
      .load("book-abc123", "Test Book")
      .expect("load should succeed");
    assert_eq!(loaded, file);

    let chapter_order = vec!["OEBPS/ch1.xhtml".to_string(), "OEBPS/ch2.xhtml".to_string()];
    let md = export_markdown(
      "Test Book",
      &["Alice".to_string()],
      &chapter_order,
      &loaded.annotations,
    );
    assert!(md.contains("# Test Book"));
    assert!(md.contains("## 第一章"));
    assert!(md.contains("波浪线"));
    assert!(md.contains("区域框选"));
    assert!(md.contains("重点复习此架构图"));

    let _ = fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn export_markdown_follows_spine_order_and_in_chapter_offsets() {
    let ch10 = Annotation::new_text(
      "b1".into(),
      "ch10.xhtml".into(),
      "Chapter 10".into(),
      HighlightColor::Blue,
      TextAnnotationStyle::Highlight,
      5,
      10,
      "Later chapter".into(),
      String::new(),
      String::new(),
      String::new(),
    );
    let ch2_late = Annotation::new_text(
      "b1".into(),
      "ch2.xhtml".into(),
      "Chapter 2".into(),
      HighlightColor::Yellow,
      TextAnnotationStyle::Highlight,
      200,
      220,
      "Second paragraph".into(),
      String::new(),
      String::new(),
      String::new(),
    );
    let ch2_early = Annotation::new_text(
      "b1".into(),
      "ch2.xhtml".into(),
      "Chapter 2".into(),
      HighlightColor::Green,
      TextAnnotationStyle::Highlight,
      10,
      30,
      "First paragraph".into(),
      String::new(),
      String::new(),
      String::new(),
    );

    let spine = vec!["ch2.xhtml".to_string(), "ch10.xhtml".to_string()];
    let md = export_markdown("Rust: In Action / 2nd?", &[], &spine, &[ch10, ch2_late, ch2_early]);

    let pos_ch2 = md.find("## Chapter 2").expect("ch2 heading");
    let pos_ch10 = md.find("## Chapter 10").expect("ch10 heading");
    assert!(pos_ch2 < pos_ch10, "Chapter 2 must precede Chapter 10 in spine order");

    let pos_first = md.find("First paragraph").expect("first quote");
    let pos_second = md.find("Second paragraph").expect("second quote");
    assert!(pos_first < pos_second, "Earlier offset must precede later offset");

    assert_eq!(
      sanitized_export_filename("Rust: In Action / 2nd?"),
      "Rust In Action 2nd-notes.md"
    );
  }

  #[test]
  fn load_with_legacy_migrates_pre_v02_book_id() {
    let temp_dir = env::temp_dir().join(format!("folio-legacy-id-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    let store = AnnotationStore::with_dir(temp_dir.clone());

    let mut legacy = BookAnnotationFile::empty("book-old-legacy", "Legacy Book");
    legacy.last_chapter_index = 3;
    store.save(&legacy).expect("save legacy");

    let migrated = store
      .load_with_legacy("book-new-stable", Some("book-old-legacy"), "Legacy Book")
      .expect("load with legacy");
    assert_eq!(migrated.book_id, "book-new-stable");
    assert_eq!(migrated.last_chapter_index, 3);

    let _ = fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn store_roundtrips_pdf_annotations_and_exports_in_page_order() {
    use crate::annotation::NormalizedRect;

    let temp_dir = env::temp_dir().join(format!("folio-pdf-ann-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    let store = AnnotationStore::with_dir(temp_dir.clone());

    let p5 = Annotation::new_pdf_text(
      "pdf-test".into(),
      5,
      HighlightColor::Blue,
      TextAnnotationStyle::WavyUnderline,
      vec![NormalizedRect {
        x: 0.1,
        y: 0.2,
        width: 0.5,
        height: 0.03,
      }],
      "Page 5 quote".into(),
      "Important formula".into(),
    );
    let p2_bottom = Annotation::new_pdf_area(
      "pdf-test".into(),
      2,
      HighlightColor::Green,
      NormalizedRect {
        x: 0.15,
        y: 0.65,
        width: 0.7,
        height: 0.2,
      },
      "Figure 2 caption".into(),
      "Check diagram".into(),
    );
    let p2_top = Annotation::new_pdf_text(
      "pdf-test".into(),
      2,
      HighlightColor::Yellow,
      TextAnnotationStyle::Highlight,
      vec![NormalizedRect {
        x: 0.1,
        y: 0.12,
        width: 0.6,
        height: 0.025,
      }],
      "Page 2 intro".into(),
      String::new(),
    );

    let mut file = BookAnnotationFile::empty("pdf-test", "Systems Paper");
    file.last_chapter_index = 4;
    file.annotations = vec![p5, p2_bottom, p2_top];
    store.save(&file).expect("save pdf annotations");

    let loaded = store
      .load("pdf-test", "Systems Paper")
      .expect("reload pdf annotations");
    assert_eq!(loaded.annotations.len(), 3);
    assert_eq!(loaded.annotations[0].pdf_page(), Some(5));
    assert!(loaded.annotations[1].is_area_box());

    let page_order: Vec<String> = (1..=5).map(|p| format!("page-{p}")).collect();
    let md = export_markdown("Systems Paper", &[], &page_order, &loaded.annotations);
    let pos_p2 = md.find("## 第 2 页").expect("page 2 heading");
    let pos_p5 = md.find("## 第 5 页").expect("page 5 heading");
    assert!(pos_p2 < pos_p5, "Page 2 must precede Page 5");

    let pos_top = md.find("Page 2 intro").expect("p2 top quote");
    let pos_bottom = md.find("Figure 2 caption").expect("p2 bottom box");
    assert!(pos_top < pos_bottom, "Top annotation on page 2 must precede bottom area box");

    let _ = fs::remove_dir_all(&temp_dir);
  }
}
