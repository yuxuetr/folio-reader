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

  /// Loads persisted annotations for a book, returning an empty container if not yet saved.
  pub fn load(&self, book_id: &str, book_title: &str) -> io::Result<BookAnnotationFile> {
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
        _ => return Ok(BookAnnotationFile::empty(book_id, book_title)),
      }
    };
    let raw = fs::read_to_string(&effective)?;
    serde_json::from_str::<BookAnnotationFile>(&raw)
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
}
