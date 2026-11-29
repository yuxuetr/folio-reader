//! Core annotation data structures supporting Mac Preview highlights,
//! solid/wavy underlines, inline text boxes, note callouts, and area boxes.

pub mod palette;
pub mod store;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use palette::HighlightColor;

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Visual style applied to text-range annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextAnnotationStyle {
  /// Translucent Mac Preview background highlight.
  #[default]
  Highlight,
  /// Crisp colored solid underline.
  Underline,
  /// Crisp SVG wavy underline.
  WavyUnderline,
  /// Rounded inline bordered box around the selected phrase.
  InlineBox,
}

impl TextAnnotationStyle {
  pub const ALL: [Self; 4] = [
    Self::Highlight,
    Self::Underline,
    Self::WavyUnderline,
    Self::InlineBox,
  ];

  pub fn as_key(self) -> &'static str {
    match self {
      Self::Highlight => "highlight",
      Self::Underline => "underline",
      Self::WavyUnderline => "wavy",
      Self::InlineBox => "box",
    }
  }

  pub fn label_zh(self) -> &'static str {
    match self {
      Self::Highlight => "高亮",
      Self::Underline => "下划线",
      Self::WavyUnderline => "波浪线",
      Self::InlineBox => "文字框",
    }
  }
}

/// Normalized rectangle in `[0.0, 1.0]` page coordinates for fixed-layout PDF annotations.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormalizedRect {
  pub x: f64,
  pub y: f64,
  pub width: f64,
  pub height: f64,
}

impl NormalizedRect {
  pub fn clamped(self) -> Self {
    let x = self.x.clamp(0.0, 0.995);
    let y = self.y.clamp(0.0, 0.995);
    let width = self.width.clamp(0.002, 1.0 - x);
    let height = self.height.clamp(0.002, 1.0 - y);
    Self { x, y, width, height }
  }
}

/// Anchoring target for either a text selection or a dragged rectangular area box.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnnotationTarget {
  TextRange {
    /// UTF-16 start offset within the chapter's concatenated text nodes.
    start_offset: usize,
    /// UTF-16 end offset within the chapter's concatenated text nodes.
    end_offset: usize,
    /// Exact selected quote (W3C TextQuoteSelector).
    exact: String,
    /// Short text immediately preceding the selection for drift recovery.
    prefix: String,
    /// Short text immediately following the selection for drift recovery.
    suffix: String,
  },
  AreaBox {
    /// Nearest `data-epub-block` element index that anchors vertical position on reflow.
    block_index: usize,
    /// Normalized horizontal origin relative to chapter content width [0.0, 1.0].
    x_ratio: f64,
    /// Vertical offset in pixels relative to the anchored block's top edge.
    y_offset_px: f64,
    /// Normalized box width relative to chapter content width [0.0, 1.0].
    width_ratio: f64,
    /// Box height in pixels (minimum clamped on render).
    height_px: f64,
    /// Optional snippet extracted from elements covered by the box.
    snippet: String,
  },
  PdfText {
    /// 1-based PDF page number.
    page: usize,
    /// Normalized `[0.0, 1.0]` multi-line selection rectangles relative to page dimensions.
    rects: Vec<NormalizedRect>,
    /// Exact selected quote text.
    exact: String,
  },
  PdfArea {
    /// 1-based PDF page number.
    page: usize,
    /// Normalized `[0.0, 1.0]` area box rectangle relative to page dimensions.
    rect: NormalizedRect,
    /// Optional snippet extracted from covered PDF TextLayer spans.
    snippet: String,
  },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
  pub id: String,
  pub book_id: String,
  pub chapter_href: String,
  pub chapter_title: String,
  pub color: HighlightColor,
  pub style: TextAnnotationStyle,
  pub target: AnnotationTarget,
  pub note: String,
  pub created_at: i64,
  pub updated_at: i64,
}

impl Annotation {
  #[allow(clippy::too_many_arguments)]
  pub fn new_text(
    book_id: String,
    chapter_href: String,
    chapter_title: String,
    color: HighlightColor,
    style: TextAnnotationStyle,
    start_offset: usize,
    end_offset: usize,
    exact: String,
    prefix: String,
    suffix: String,
    note: String,
  ) -> Self {
    let now = unix_timestamp_secs();
    Self {
      id: next_annotation_id(now),
      book_id,
      chapter_href,
      chapter_title,
      color,
      style,
      target: AnnotationTarget::TextRange {
        start_offset,
        end_offset,
        exact,
        prefix,
        suffix,
      },
      note,
      created_at: now,
      updated_at: now,
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub fn new_area_box(
    book_id: String,
    chapter_href: String,
    chapter_title: String,
    color: HighlightColor,
    block_index: usize,
    x_ratio: f64,
    y_offset_px: f64,
    width_ratio: f64,
    height_px: f64,
    snippet: String,
    note: String,
  ) -> Self {
    let now = unix_timestamp_secs();
    Self {
      id: next_annotation_id(now),
      book_id,
      chapter_href,
      chapter_title,
      color,
      style: TextAnnotationStyle::InlineBox,
      target: AnnotationTarget::AreaBox {
        block_index,
        x_ratio: x_ratio.clamp(0.0, 0.98),
        y_offset_px,
        width_ratio: width_ratio.clamp(0.02, 1.0),
        height_px: height_px.max(24.0),
        snippet,
      },
      note,
      created_at: now,
      updated_at: now,
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub fn new_pdf_text(
    book_id: String,
    page: usize,
    color: HighlightColor,
    style: TextAnnotationStyle,
    rects: Vec<NormalizedRect>,
    exact: String,
    note: String,
  ) -> Self {
    let now = unix_timestamp_secs();
    let page = page.max(1);
    Self {
      id: next_annotation_id(now),
      book_id,
      chapter_href: format!("page-{page}"),
      chapter_title: format!("第 {page} 页"),
      color,
      style,
      target: AnnotationTarget::PdfText {
        page,
        rects: rects.into_iter().map(NormalizedRect::clamped).collect(),
        exact,
      },
      note,
      created_at: now,
      updated_at: now,
    }
  }

  pub fn new_pdf_area(
    book_id: String,
    page: usize,
    color: HighlightColor,
    rect: NormalizedRect,
    snippet: String,
    note: String,
  ) -> Self {
    let now = unix_timestamp_secs();
    let page = page.max(1);
    Self {
      id: next_annotation_id(now),
      book_id,
      chapter_href: format!("page-{page}"),
      chapter_title: format!("第 {page} 页"),
      color,
      style: TextAnnotationStyle::InlineBox,
      target: AnnotationTarget::PdfArea {
        page,
        rect: rect.clamped(),
        snippet,
      },
      note,
      created_at: now,
      updated_at: now,
    }
  }

  pub fn is_area_box(&self) -> bool {
    matches!(
      self.target,
      AnnotationTarget::AreaBox { .. } | AnnotationTarget::PdfArea { .. }
    )
  }

  pub fn pdf_page(&self) -> Option<usize> {
    match &self.target {
      AnnotationTarget::PdfText { page, .. } | AnnotationTarget::PdfArea { page, .. } => {
        Some(*page)
      }
      _ => None,
    }
  }

  pub fn display_excerpt(&self) -> &str {
    match &self.target {
      AnnotationTarget::TextRange { exact, .. } | AnnotationTarget::PdfText { exact, .. } => {
        exact.as_str()
      }
      AnnotationTarget::AreaBox { snippet, .. } | AnnotationTarget::PdfArea { snippet, .. } => {
        if snippet.trim().is_empty() {
          "[区域标注框]"
        } else {
          snippet.as_str()
        }
      }
    }
  }

  pub fn kind_label_zh(&self) -> &'static str {
    if self.is_area_box() {
      "区域框选"
    } else {
      self.style.label_zh()
    }
  }

  pub fn touch(&mut self) {
    self.updated_at = unix_timestamp_secs();
  }
}

pub fn unix_timestamp_secs() -> i64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_secs() as i64)
    .unwrap_or(0)
}

fn next_annotation_id(now: i64) -> String {
  let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
  format!("ann-{now}-{seq}")
}
