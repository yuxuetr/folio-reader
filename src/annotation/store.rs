//! Local atomic JSON persistence per book and Markdown notes export.

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Annotation;

/// Versioned on-disk container for a single book's annotations and last reading position.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BookAnnotationFile {
  pub schema_version: u32,
  pub book_id: String,
  pub book_title: String,
  pub last_chapter_index: usize,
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
  /// Default user data directory: `~/.local/share/folio-reader/annotations`
  /// (transparently falls back to legacy `~/.local/share/epub-reader/annotations` on read).
  pub fn default_location() -> Self {
    let home = env::var_os("HOME")
      .map(PathBuf::from)
      .unwrap_or_else(|| PathBuf::from("."));
    let base = home
      .join(".local")
      .join("share")
      .join("folio-reader")
      .join("annotations");
    Self { base_dir: base }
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
      let legacy = env::var_os("HOME")
        .map(PathBuf::from)
        .map(|h| {
          let file_name = path.file_name().unwrap_or_default();
          h.join(".local")
            .join("share")
            .join("epub-reader")
            .join("annotations")
            .join(file_name)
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

/// Renders all annotations of a book into a structured Markdown notebook grouped by chapter.
pub fn export_markdown(book_title: &str, authors: &[String], annotations: &[Annotation]) -> String {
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

  // Group by chapter title in deterministic order.
  let mut grouped: BTreeMap<&str, Vec<&Annotation>> = BTreeMap::new();
  for ann in annotations {
    grouped
      .entry(ann.chapter_title.as_str())
      .or_default()
      .push(ann);
  }

  for (chapter_title, items) in grouped {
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

    let md = export_markdown("Test Book", &["Alice".to_string()], &loaded.annotations);
    assert!(md.contains("# Test Book"));
    assert!(md.contains("## 第一章"));
    assert!(md.contains("波浪线"));
    assert!(md.contains("区域框选"));
    assert!(md.contains("重点复习此架构图"));

    let _ = fs::remove_dir_all(&temp_dir);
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
}
