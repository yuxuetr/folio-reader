//! EPUB book data model, file loading, full-text search, and built-in bilingual demo book.

pub mod css_scope;
pub mod highlight;
pub mod parser;
pub mod sanitize;

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs::File;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Deserialize;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub use parser::EPUB_ASSET_PREFIX;

/// Errors produced while opening or parsing an EPUB archive.
#[derive(Debug)]
pub enum EpubError {
  Io(std::io::Error),
  Zip(zip::result::ZipError),
  Xml(roxmltree::Error),
  InvalidStructure(String),
  ChapterNotFound(String),
}

impl fmt::Display for EpubError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Io(err) => write!(f, "IO error: {err}"),
      Self::Zip(err) => write!(f, "EPUB archive error: {err}"),
      Self::Xml(err) => write!(f, "EPUB XML parse error: {err}"),
      Self::InvalidStructure(msg) => write!(f, "Invalid EPUB structure: {msg}"),
      Self::ChapterNotFound(path) => write!(f, "Missing EPUB resource: {path}"),
    }
  }
}

impl std::error::Error for EpubError {}

impl From<std::io::Error> for EpubError {
  fn from(err: std::io::Error) -> Self {
    Self::Io(err)
  }
}

impl From<zip::result::ZipError> for EpubError {
  fn from(err: zip::result::ZipError) -> Self {
    Self::Zip(err)
  }
}

impl From<roxmltree::Error> for EpubError {
  fn from(err: roxmltree::Error) -> Self {
    Self::Xml(err)
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookMetadata {
  pub id: String,
  /// Pre-v0.2 archive-length-based ID kept solely for transparent annotation migration.
  pub legacy_id: Option<String>,
  pub title: String,
  pub authors: Vec<String>,
  pub language: String,
  pub cover_href: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TocItem {
  pub id: String,
  pub label: String,
  pub href: String,
  #[serde(default)]
  pub fragment: Option<String>,
  #[serde(default)]
  pub children: Vec<TocItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineChapter {
  pub index: usize,
  pub href: String,
  pub title: String,
  pub sanitized_html: String,
  /// Normalized archive paths of external stylesheets linked by this chapter
  /// (resolved against `EpubBook::stylesheets` to avoid duplicating shared CSS).
  pub linked_css: Vec<String>,
  /// Scoped `<style>` blocks embedded inline within this specific chapter.
  pub inline_scoped_css: String,
  pub plain_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceData {
  pub mime_type: String,
  pub bytes: Vec<u8>,
}

/// Bounded FIFO resource cache so on-demand disk reads stay fast without
/// pinning hundreds of megabytes of unread EPUB images in memory.
const RESOURCE_CACHE_MAX_BYTES: usize = 16 * 1024 * 1024;
const RESOURCE_CACHE_MAX_ENTRIES: usize = 48;

#[derive(Default)]
pub(crate) struct ResourceCache {
  entries: HashMap<String, ResourceData>,
  order: VecDeque<String>,
  total_bytes: usize,
}

impl ResourceCache {
  fn get(&self, key: &str) -> Option<ResourceData> {
    self.entries.get(key).cloned()
  }

  fn insert(&mut self, key: String, data: ResourceData) {
    let size = data.bytes.len();
    if size > RESOURCE_CACHE_MAX_BYTES {
      return;
    }
    if let Some(old) = self.entries.remove(&key) {
      self.total_bytes = self.total_bytes.saturating_sub(old.bytes.len());
      self.order.retain(|k| k != &key);
    }
    while (self.total_bytes + size > RESOURCE_CACHE_MAX_BYTES
      || self.entries.len() >= RESOURCE_CACHE_MAX_ENTRIES)
      && let Some(evicted_key) = self.order.pop_front()
    {
      if let Some(evicted) = self.entries.remove(&evicted_key) {
        self.total_bytes = self.total_bytes.saturating_sub(evicted.bytes.len());
      }
    }
    self.total_bytes += size;
    self.order.push_back(key.clone());
    self.entries.insert(key, data);
  }
}

pub(crate) enum ResourceBacking {
  Memory(HashMap<String, ResourceData>),
  ZipFile {
    archive: Mutex<ZipArchive<File>>,
    mime_types: HashMap<String, String>,
    cache: Mutex<ResourceCache>,
  },
  Dir {
    root: PathBuf,
    mime_types: HashMap<String, String>,
    cache: Mutex<ResourceCache>,
  },
}

impl fmt::Debug for ResourceBacking {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Memory(map) => f.debug_tuple("Memory").field(&map.len()).finish(),
      Self::ZipFile { mime_types, .. } => f.debug_tuple("ZipFile").field(&mime_types.len()).finish(),
      Self::Dir { root, mime_types, .. } => f
        .debug_struct("Dir")
        .field("root", root)
        .field("entries", &mime_types.len())
        .finish(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
  pub chapter_index: usize,
  pub chapter_title: String,
  pub snippet_before: String,
  pub snippet_match: String,
  pub snippet_after: String,
  /// 0-based occurrence index of the query inside this chapter.
  pub occurrence_in_chapter: usize,
}

impl SearchHit {
  #[cfg(test)]
  pub fn full_snippet(&self) -> String {
    format!("{}{}{}", self.snippet_before, self.snippet_match, self.snippet_after)
  }
}

#[derive(Debug)]
pub struct EpubBook {
  pub metadata: BookMetadata,
  pub source_path: Option<PathBuf>,
  pub toc: Vec<TocItem>,
  pub chapters: Vec<SpineChapter>,
  /// Deduplicated scoped publisher stylesheets keyed by normalized archive path.
  pub stylesheets: HashMap<String, String>,
  pub(crate) resources: ResourceBacking,
}

impl EpubBook {
  /// Minimal empty fallback when demo book construction fails unexpectedly.
  pub fn empty_fallback() -> Self {
    Self {
      metadata: BookMetadata {
        id: "empty-book".to_string(),
        legacy_id: None,
        title: "Folio".to_string(),
        authors: Vec::new(),
        language: "zh-CN".to_string(),
        cover_href: None,
      },
      source_path: None,
      toc: Vec::new(),
      chapters: Vec::new(),
      stylesheets: HashMap::new(),
      resources: ResourceBacking::Memory(HashMap::new()),
    }
  }

  /// Loads and parses an `.epub` archive or Apple Books unpacked `.epub` directory from disk.
  /// Streams ZIP entries directly from disk and loads embedded media lazily on demand.
  pub fn from_path(path: &Path) -> Result<Self, EpubError> {
    let mut book = if path.is_dir() {
      parser::parse_epub_dir(path)?
    } else {
      parser::parse_epub_file(path)?
    };
    book.source_path = Some(path.to_path_buf());
    Ok(book)
  }

  /// Parses an `.epub` archive from in-memory bytes.
  pub fn from_bytes(bytes: &[u8]) -> Result<Self, EpubError> {
    parser::parse_epub_bytes(bytes)
  }

  /// Assembles the deduplicated scoped publisher CSS for a given chapter index.
  pub fn chapter_scoped_css(&self, chapter_idx: usize) -> String {
    let Some(ch) = self.chapters.get(chapter_idx) else {
      return String::new();
    };
    let mut out = String::new();
    for path in &ch.linked_css {
      if let Some(css) = self.stylesheets.get(path) {
        out.push_str(css);
      }
    }
    if !ch.inline_scoped_css.is_empty() {
      out.push_str(&ch.inline_scoped_css);
    }
    out
  }

  /// Resolves a normalized chapter archive href to its spine index.
  pub fn chapter_index_by_href(&self, href: &str) -> Option<usize> {
    let clean = href.split('#').next().unwrap_or(href);
    let normalized = sanitize::normalize_archive_path(clean);
    self
      .chapters
      .iter()
      .position(|ch| ch.href == normalized)
      .or_else(|| {
        let lower = normalized.to_ascii_lowercase();
        self
          .chapters
          .iter()
          .position(|ch| ch.href.to_ascii_lowercase() == lower)
      })
  }

  /// Looks up an embedded resource (image, SVG, font) by normalized archive path,
  /// reading lazily from disk with a bounded in-memory cache for file/directory books.
  pub fn resource(&self, raw_path: &str) -> Option<ResourceData> {
    let decoded = sanitize::percent_decode(raw_path);
    let normalized = sanitize::normalize_archive_path(&decoded);
    match &self.resources {
      ResourceBacking::Memory(map) => map
        .get(&normalized)
        .or_else(|| {
          let lower = normalized.to_ascii_lowercase();
          map
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase() == lower)
            .map(|(_, v)| v)
        })
        .cloned(),
      ResourceBacking::ZipFile {
        archive,
        mime_types,
        cache,
      } => {
        if let Ok(guard) = cache.lock()
          && let Some(hit) = guard.get(&normalized)
        {
          return Some(hit);
        }
        let bytes = archive
          .lock()
          .ok()
          .and_then(|mut zip| parser::read_zip_entry_bytes(&mut zip, &normalized).ok())?;
        let mime = lookup_mime(mime_types, &normalized);
        let data = ResourceData {
          mime_type: mime,
          bytes,
        };
        if let Ok(mut guard) = cache.lock() {
          guard.insert(normalized, data.clone());
        }
        Some(data)
      }
      ResourceBacking::Dir {
        root,
        mime_types,
        cache,
      } => {
        if let Ok(guard) = cache.lock()
          && let Some(hit) = guard.get(&normalized)
        {
          return Some(hit);
        }
        let bytes = parser::read_dir_entry_bytes(root, &normalized).ok()?;
        let mime = lookup_mime(mime_types, &normalized);
        let data = ResourceData {
          mime_type: mime,
          bytes,
        };
        if let Ok(mut guard) = cache.lock() {
          guard.insert(normalized, data.clone());
        }
        Some(data)
      }
    }
  }

  /// Searches plain text across all chapters and returns Unicode-safe context snippets
  /// with exact match spans and per-chapter occurrence indices.
  pub fn search(&self, query: &str, max_results: usize) -> Vec<SearchHit> {
    let trimmed = query.trim();
    if trimmed.is_empty() || max_results == 0 {
      return Vec::new();
    }
    let needle_lower = trimmed.to_lowercase();
    let mut hits = Vec::new();

    for ch in &self.chapters {
      let matches = find_case_insensitive_byte_ranges(&ch.plain_text, &needle_lower);
      for (occ, (start, end)) in matches.into_iter().enumerate() {
        let (before, matched, after) = extract_snippet_parts(&ch.plain_text, start, end);
        hits.push(SearchHit {
          chapter_index: ch.index,
          chapter_title: ch.title.clone(),
          snippet_before: before,
          snippet_match: matched,
          snippet_after: after,
          occurrence_in_chapter: occ,
        });
        if hits.len() >= max_results {
          return hits;
        }
      }
    }
    hits
  }

  /// Builds a valid, self-contained bilingual EPUB 3 sample book so users can try
  /// every annotation tool (Mac Preview 5-color highlights, underlines, wavy lines,
  /// inline boxes, note callouts, and area boxes) immediately upon launch.
  pub fn demo_book() -> Result<Self, EpubError> {
    let bytes = build_demo_epub_bytes()?;
    Self::from_bytes(&bytes)
  }
}

fn lookup_mime(mime_types: &HashMap<String, String>, normalized: &str) -> String {
  if let Some(m) = mime_types.get(normalized) {
    return m.clone();
  }
  let lower = normalized.to_ascii_lowercase();
  if let Some((_, m)) = mime_types
    .iter()
    .find(|(k, _)| k.to_ascii_lowercase() == lower)
  {
    return m.clone();
  }
  parser::guess_mime_from_path(normalized).to_string()
}

/// Splits `text` around the first case-insensitive match of `query` for safe UI highlighting.
pub fn split_highlight_parts(text: &str, query: &str) -> Option<(String, String, String)> {
  let trimmed = query.trim();
  if trimmed.is_empty() || text.is_empty() {
    return None;
  }
  let needle_lower = trimmed.to_lowercase();
  let (start, end) = find_case_insensitive_byte_ranges(text, &needle_lower)
    .into_iter()
    .next()?;
  Some((
    text[..start].to_string(),
    text[start..end].to_string(),
    text[end..].to_string(),
  ))
}

/// Finds all non-overlapping case-insensitive byte ranges `(start, end)` in `text`
/// matching `needle_lower`, remaining accurate even when Unicode `to_lowercase()`
/// expands or contracts UTF-8 byte lengths (e.g. `İ` -> `i\u{307}`).
fn find_case_insensitive_byte_ranges(text: &str, needle_lower: &str) -> Vec<(usize, usize)> {
  if needle_lower.is_empty() || text.is_empty() {
    return Vec::new();
  }
  let hay_lower = text.to_lowercase();
  let mut ranges = Vec::new();

  // Fast path: when byte lengths match (true for virtually all ASCII and CJK text),
  // lowercase byte offsets map 1:1 to original text offsets if both sit on char boundaries.
  if hay_lower.len() == text.len() {
    let mut from = 0;
    while let Some(rel) = hay_lower[from..].find(needle_lower) {
      let start = from + rel;
      let end = start + needle_lower.len();
      if text.is_char_boundary(start) && text.is_char_boundary(end) {
        ranges.push((start, end));
        from = end.max(start + 1);
      } else {
        ranges.clear();
        break;
      }
    }
    if !ranges.is_empty() || !hay_lower.contains(needle_lower) {
      return ranges;
    }
  }

  // General Unicode path: build a byte-offset map from each byte of `hay_lower`
  // back to the corresponding original `text` char start/end byte indices.
  let mut lower_buf = String::with_capacity(text.len());
  let mut lower_to_orig_start: Vec<usize> = Vec::with_capacity(text.len());
  let mut lower_to_orig_end: Vec<usize> = Vec::with_capacity(text.len());
  for (orig_start, ch) in text.char_indices() {
    let orig_end = orig_start + ch.len_utf8();
    for lc in ch.to_lowercase() {
      let mut tmp = [0u8; 4];
      let encoded = lc.encode_utf8(&mut tmp);
      lower_buf.push_str(encoded);
      for _ in 0..encoded.len() {
        lower_to_orig_start.push(orig_start);
        lower_to_orig_end.push(orig_end);
      }
    }
  }

  let mut from = 0;
  while let Some(rel) = lower_buf[from..].find(needle_lower) {
    let start_l = from + rel;
    let end_l = start_l + needle_lower.len();
    if let (Some(&orig_s), Some(&orig_e)) = (
      lower_to_orig_start.get(start_l),
      lower_to_orig_end.get(end_l.saturating_sub(1)),
    ) && orig_s < orig_e
    {
      ranges.push((orig_s, orig_e));
    }
    from = end_l.max(start_l + 1);
  }
  ranges
}

fn extract_snippet_parts(text: &str, match_start: usize, match_end: usize) -> (String, String, String) {
  let clamped_start = match_start.min(text.len());
  let clamped_end = match_end.clamp(clamped_start, text.len());

  let mut win_start = clamped_start.saturating_sub(48);
  while win_start > 0 && !text.is_char_boundary(win_start) {
    win_start -= 1;
  }
  let mut win_end = (clamped_end + 64).min(text.len());
  while win_end < text.len() && !text.is_char_boundary(win_end) {
    win_end += 1;
  }

  let prefix = if win_start > 0 { "…" } else { "" };
  let suffix = if win_end < text.len() { "…" } else { "" };
  let before = format!("{prefix}{}", text[win_start..clamped_start].trim_start());
  let matched = text[clamped_start..clamped_end].to_string();
  let after = format!("{}{suffix}", text[clamped_end..win_end].trim_end());
  (before, matched, after)
}

fn build_demo_epub_bytes() -> Result<Vec<u8>, EpubError> {
  let mut cursor = Cursor::new(Vec::new());
  {
    let mut zip = ZipWriter::new(&mut cursor);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;

    zip.start_file("META-INF/container.xml", deflated)?;
    zip.write_all(
      br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
    )?;

    zip.start_file("OEBPS/content.opf", deflated)?;
    zip.write_all(
      r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="pub-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="pub-id">urn:epub-reader:demo:rust-reading-craft-v1</dc:identifier>
    <dc:title>深度阅读与批注之道 · The Craft of Active Reading</dc:title>
    <dc:creator>EPUB Reader Studio</dc:creator>
    <dc:language>zh-CN</dc:language>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ch1" href="Text/ch01.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="Text/ch02.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch3" href="Text/ch03.xhtml" media-type="application/xhtml+xml"/>
    <item id="fig1" href="Images/reading-loop.svg" media-type="image/svg+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
    <itemref idref="ch3"/>
  </spine>
</package>"#
        .as_bytes(),
    )?;

    zip.start_file("OEBPS/nav.xhtml", deflated)?;
    zip.write_all(
      r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
  <head><title>目录</title></head>
  <body>
    <nav epub:type="toc">
      <h1>目录</h1>
      <ol>
        <li>
          <a href="Text/ch01.xhtml">第一章 · 为什么我们需要批注式阅读</a>
          <ol>
            <li><a href="Text/ch01.xhtml#preview-palette">1.1 Mac Preview 五色语义体系</a></li>
            <li><a href="Text/ch01.xhtml#active-dialogue">1.2 与作者对话的三种标记</a></li>
          </ol>
        </li>
        <li>
          <a href="Text/ch02.xhtml">第二章 · 图表、引用与跨段结构</a>
          <ol>
            <li><a href="Text/ch02.xhtml#diagram-box">2.1 区域框选：为插图与表格做批注</a></li>
          </ol>
        </li>
        <li><a href="Text/ch03.xhtml">第三章 · Rust 与 Dioxus UI 的双向打磨</a></li>
      </ol>
    </nav>
  </body>
</html>"#
        .as_bytes(),
    )?;

    zip.start_file("OEBPS/Text/ch01.xhtml", deflated)?;
    zip.write_all(
      r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head><title>第一章 · 为什么我们需要批注式阅读</title></head>
  <body>
    <h1>第一章 · 为什么我们需要批注式阅读</h1>
    <p>真正的深度阅读从来不是单向浏览，而是一场<strong>有来有往的思维对话</strong>。当你拿起一支荧光笔、在关键论点下画出波浪线，或者在页边写下一句反驳与联想，文本便从静态的字符变成了属于你自己的知识网络。</p>
    <p><em>Active reading</em> turns a linear book into a living workspace. Select any phrase in this paragraph to summon the floating Mac Preview annotation bar: switch effortlessly between <strong>Highlight</strong>, <strong>Solid Underline</strong>, <strong>Wavy Underline</strong>, and <strong>Inline Box</strong>, or attach a margin note.</p>

    <h2 id="preview-palette">1.1 Mac Preview 五色语义体系</h2>
    <p>macOS 预览（Preview）经典的五色荧光体系之所以历久弥新，在于每种颜色都柔和耐看、对比度克制，并且极易建立个人记忆映射：</p>
    <ul>
      <li><strong>黄色（Yellow）</strong>：核心观点、关键定义与首要结论。</li>
      <li><strong>绿色（Green）</strong>：可落地的方法论、代码示例与实证数据。</li>
      <li><strong>蓝色（Blue）</strong>：结构脉络、概念对照与延伸参考。</li>
      <li><strong>粉色（Pink）</strong>：存疑之处、反例或值得进一步查证的问题。</li>
      <li><strong>紫色（Purple）</strong>：灵感火花、金句摘录与跨领域类比。</li>
    </ul>

    <h2 id="active-dialogue">1.2 与作者对话的三种标记</h2>
    <blockquote>
      “划线是为了记住作者说了什么；波浪线是为了标记精妙或存疑的转折；而批注框则是你自己的声音。”
    </blockquote>
    <p>即使你的选区跨越了 <em>斜体强调</em>、<strong>加粗词组</strong> 甚至 <a href="ch02.xhtml">章节内部跳转链接</a>，底层基于 W3C TextQuoteSelector 与 UTF-16 文本偏移的锚点机制依然能够精准回放，调整字号、行高或切换暗黑护眼模式都不会让标注发生漂移。</p>
  </body>
</html>"#
        .as_bytes(),
    )?;

    zip.start_file("OEBPS/Text/ch02.xhtml", deflated)?;
    zip.write_all(
      r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head><title>第二章 · 图表、引用与跨段结构</title></head>
  <body>
    <h1>第二章 · 图表、引用与跨段结构</h1>
    <p>技术书籍、论文与设计读物往往不仅包含纯文字，还有架构图、流程图、公式块以及对照表格。文字划选无法覆盖图片中的某一块区域，此时就可以切换顶部工具栏的<strong>「区域框选」</strong>模式，直接用鼠标拖拽画出彩色标注框并附上批注。</p>

    <h2 id="diagram-box">2.1 区域框选：为插图与表格做批注</h2>
    <figure>
      <img src="../Images/reading-loop.svg" alt="Active Reading Feedback Loop Diagram"/>
      <figcaption>图 2-1：从 EPUB 解析、选区锚定到持久化与 Markdown 导出的阅读批注闭环（试试开启「区域框选」在图上拖拽画框）。</figcaption>
    </figure>

    <table>
      <thead>
        <tr>
          <th>标注形态</th>
          <th>典型用途</th>
          <th>锚定机制</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <td>Mac Preview 高亮背景色</td>
          <td>核心句与概念速览</td>
          <td>TextPosition + TextQuoteSelector</td>
        </tr>
        <tr>
          <td>实线下划线 / 波浪线</td>
          <td>重点论证、关键转折、疑难语句</td>
          <td>跨节点 TextNode 切片</td>
        </tr>
        <tr>
          <td>行内文字外框</td>
          <td>术语、公式与关键指标高亮</td>
          <td>圆角边框 + 柔和底色</td>
        </tr>
        <tr>
          <td>区域矩形标注框</td>
          <td>插图局部、表格单元格、代码块批注</td>
          <td>锚定块索引 + 归一化相对坐标</td>
        </tr>
      </tbody>
    </table>

    <p>点击右侧批注列表中的任意条目，阅读区会自动滚动并闪烁定位到对应高亮或矩形框；点击右上角导出按钮，即可将整本书的摘录与批注一键导出为结构化 Markdown 笔记。</p>
  </body>
</html>"#
        .as_bytes(),
    )?;

    zip.start_file("OEBPS/Text/ch03.xhtml", deflated)?;
    zip.write_all(
      r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head><title>第三章 · Rust 与 Dioxus UI 的双向打磨</title></head>
  <body>
    <h1>第三章 · Rust 与 Dioxus UI 的双向打磨</h1>
    <p>优秀的组件库不是在真空中设计出来的，而是在真实的高密度桌面应用里打磨出来的。本阅读器通过 <code>dxui</code> 源码拷贝模式引入 <strong>dioxus-shadcn</strong> 组件，并将阅读器实战中暴露出的三类典型交互需求直接沉淀为可回迁的改进：</p>
    <ol>
      <li><strong>虚拟矩形锚定（FB-reader-01）</strong>：让 <code>PopoverContent</code> 与 <code>anchored_overlay</code> 支持 <code>anchor_rect</code> 与打开态动态重定位，服务划词悬浮工具栏与批注气泡。</li>
      <li><strong>目录树导航解耦（FB-reader-02）</strong>：在 <code>TreeItem</code> 中区分点击箭头展开/折叠与点击标题跳转章节。</li>
      <li><strong>分栏拖拽提交与观察器守卫（FB-reader-03）</strong>：为 <code>ResizableHandle</code> 补齐 <code>on_resize_commit</code> 与 <code>MutationObserver</code> 节点移除短路优化。</li>
    </ol>
    <p>下面是一个 Rust 示例代码块——代码块已内置零依赖语法高亮，且依然支持在代码中直接划词高亮、加波浪线或添加批注：</p>
    <pre><code class="language-rust">#[derive(Debug, Clone)]
pub struct TextAnchor {
  pub start_offset: usize,
  pub end_offset: usize,
  pub exact: String,
}

pub fn summarize(anchor: &amp;TextAnchor) -&gt; String {
  // Exact UTF-16 offsets survive font-size &amp; theme changes
  let len = anchor.end_offset.saturating_sub(anchor.start_offset);
  format!("{} ({} chars)", anchor.exact, len)
}</code></pre>
    <p>随时在项目根目录执行 <code>dxui diff</code>，即可查看每一处相对上游模板的精准差异，将验证成熟的改动无缝回迁到 <code>~/arch/dioxus-ui</code>。</p>
  </body>
</html>"#
        .as_bytes(),
    )?;

    zip.start_file("OEBPS/Images/reading-loop.svg", deflated)?;
    zip.write_all(
      r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 220" width="720" height="220">
  <rect x="4" y="4" width="712" height="212" rx="14" fill="#f8fafc" stroke="#cbd5e1" stroke-width="1.5"/>
  <rect x="28" y="64" width="144" height="84" rx="10" fill="#fef3c7" stroke="#d97706" stroke-width="1.5"/>
  <text x="100" y="99" text-anchor="middle" font-family="system-ui, sans-serif" font-size="14" font-weight="600" fill="#78350f">1. EPUB Parser</text>
  <text x="100" y="122" text-anchor="middle" font-family="system-ui, sans-serif" font-size="11" fill="#92400e">ZIP · OPF · TOC · Assets</text>

  <line x1="172" y1="106" x2="210" y2="106" stroke="#64748b" stroke-width="2"/>
  <polygon points="210,101 220,106 210,111" fill="#64748b"/>

  <rect x="220" y="64" width="150" height="84" rx="10" fill="#dcfce7" stroke="#16a34a" stroke-width="1.5"/>
  <text x="295" y="99" text-anchor="middle" font-family="system-ui, sans-serif" font-size="14" font-weight="600" fill="#14532d">2. Reader Viewport</text>
  <text x="295" y="122" text-anchor="middle" font-family="system-ui, sans-serif" font-size="11" fill="#166534">Selection · Range · SVG</text>

  <line x1="370" y1="106" x2="408" y2="106" stroke="#64748b" stroke-width="2"/>
  <polygon points="408,101 418,106 408,111" fill="#64748b"/>

  <rect x="418" y="64" width="140" height="84" rx="10" fill="#dbeafe" stroke="#2563eb" stroke-width="1.5"/>
  <text x="488" y="99" text-anchor="middle" font-family="system-ui, sans-serif" font-size="14" font-weight="600" fill="#1e3a8a">3. Annotations</text>
  <text x="488" y="122" text-anchor="middle" font-family="system-ui, sans-serif" font-size="11" fill="#1d4ed8">5 Colors · Box · Notes</text>

  <line x1="558" y1="106" x2="588" y2="106" stroke="#64748b" stroke-width="2"/>
  <polygon points="588,101 598,106 588,111" fill="#64748b"/>

  <rect x="598" y="64" width="96" height="84" rx="10" fill="#f3e8ff" stroke="#9333ea" stroke-width="1.5"/>
  <text x="646" y="99" text-anchor="middle" font-family="system-ui, sans-serif" font-size="14" font-weight="600" fill="#581c87">4. Store</text>
  <text x="646" y="122" text-anchor="middle" font-family="system-ui, sans-serif" font-size="11" fill="#6b21a8">JSON · MD</text>
</svg>"##
        .as_bytes(),
    )?;

    zip.finish()?;
  }
  Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
  use std::fs;

  use super::*;

  #[test]
  fn demo_book_parses_with_nested_toc_chapters_and_resources() {
    let book = EpubBook::demo_book().expect("demo EPUB should parse");

    assert!(book.metadata.title.contains("深度阅读"));
    assert_eq!(book.metadata.authors, vec!["EPUB Reader Studio"]);
    assert_eq!(book.chapters.len(), 3);
    assert_eq!(book.toc.len(), 3);
    assert_eq!(book.toc[0].children.len(), 2);
    assert_eq!(book.toc[0].children[0].fragment.as_deref(), Some("preview-palette"));

    // Embedded SVG image is loaded and rewritten in chapter 2.
    assert!(book.resource("OEBPS/Images/reading-loop.svg").is_some());
    assert!(
      book.chapters[1]
        .sanitized_html
        .contains("/epub-res/OEBPS/Images/reading-loop.svg")
    );

    // Internal link in chapter 1 is rewritten to data-epub-href.
    assert!(
      book.chapters[0]
        .sanitized_html
        .contains(r#"data-epub-href="OEBPS/Text/ch02.xhtml""#)
    );
  }

  #[test]
  fn parses_epub2_ncx_fallback() {
    let mut cursor = Cursor::new(Vec::new());
    {
      let mut zip = ZipWriter::new(&mut cursor);
      let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
      zip.start_file("META-INF/container.xml", opts).unwrap();
      zip
        .write_all(
          br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#,
        )
        .unwrap();
      zip.start_file("book.opf", opts).unwrap();
      zip
        .write_all(
          br#"<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
            <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
              <dc:title>EPUB 2 Classic</dc:title>
              <dc:identifier>id-epub2</dc:identifier>
            </metadata>
            <manifest>
              <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
              <item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/>
            </manifest>
            <spine toc="ncx"><itemref idref="c1"/></spine>
          </package>"#,
        )
        .unwrap();
      zip.start_file("toc.ncx", opts).unwrap();
      zip
        .write_all(
          br#"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/">
            <navMap>
              <navPoint id="p1">
                <navLabel><text>Part One</text></navLabel>
                <content src="c1.xhtml"/>
              </navPoint>
            </navMap>
          </ncx>"#,
        )
        .unwrap();
      zip.start_file("c1.xhtml", opts).unwrap();
      zip
        .write_all(b"<html><body><p>Hello EPUB 2 world!</p></body></html>")
        .unwrap();
      zip.finish().unwrap();
    }

    let book = EpubBook::from_bytes(&cursor.into_inner()).expect("EPUB 2 should parse");
    assert_eq!(book.metadata.title, "EPUB 2 Classic");
    assert_eq!(book.toc.len(), 1);
    assert_eq!(book.toc[0].label, "Part One");
    assert_eq!(book.chapters[0].title, "Part One");

    let hits = book.search("epub 2", 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].snippet_match, "EPUB 2");
    assert_eq!(hits[0].occurrence_in_chapter, 0);
    assert!(hits[0].full_snippet().contains("Hello EPUB 2 world!"));
  }

  #[test]
  fn search_and_highlight_handle_unicode_case_expansion_safely() {
    // Turkish dotted capital 'İ' (2 bytes) lowercases to 'i' + combining dot (3 bytes).
    let text = "Visit İstanbul and learn Rust ownership in RUST today.";
    let parts = split_highlight_parts(text, "rust").expect("should match rust");
    assert_eq!(parts.0, "Visit İstanbul and learn ");
    assert_eq!(parts.1, "Rust");
    assert_eq!(parts.2, " ownership in RUST today.");

    let ranges = find_case_insensitive_byte_ranges(text, "rust");
    assert_eq!(ranges.len(), 2);
    assert_eq!(&text[ranges[0].0..ranges[0].1], "Rust");
    assert_eq!(&text[ranges[1].0..ranges[1].1], "RUST");
  }

  #[test]
  fn parses_apple_books_unpacked_epub_directory() {
    let dir = std::env::temp_dir().join(format!("folio-dir-epub-test-{}.epub", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("META-INF")).unwrap();
    fs::create_dir_all(dir.join("OEBPS/Text")).unwrap();
    fs::write(
      dir.join("META-INF/container.xml"),
      r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#,
    )
    .unwrap();
    fs::write(
      dir.join("OEBPS/content.opf"),
      r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
        <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
          <dc:title>Apple Books Package</dc:title>
          <dc:identifier>id-apple-pkg</dc:identifier>
        </metadata>
        <manifest>
          <item id="c1" href="Text/ch1.xhtml" media-type="application/xhtml+xml"/>
        </manifest>
        <spine><itemref idref="c1"/></spine>
      </package>"#,
    )
    .unwrap();
    fs::write(
      dir.join("OEBPS/Text/ch1.xhtml"),
      "<html><body><h1>Unpacked</h1><p>Works from directory!</p></body></html>",
    )
    .unwrap();

    let book = EpubBook::from_path(&dir).expect("directory EPUB should parse");
    assert_eq!(book.metadata.title, "Apple Books Package");
    assert_eq!(book.chapters.len(), 1);
    assert!(book.chapters[0].plain_text.contains("Works from directory!"));

    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn streams_zip_from_disk_lazily_and_deduplicates_shared_css() {
    let epub_path = std::env::temp_dir().join(format!("folio-lazy-zip-test-{}.epub", std::process::id()));
    let _ = fs::remove_file(&epub_path);

    let mut cursor = Cursor::new(Vec::new());
    {
      let mut zip = ZipWriter::new(&mut cursor);
      let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
      zip.start_file("META-INF/container.xml", opts).unwrap();
      zip
        .write_all(br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#)
        .unwrap();
      zip.start_file("OEBPS/content.opf", opts).unwrap();
      zip
        .write_all(
          br#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
            <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
              <dc:title>Lazy Zip Test</dc:title>
              <dc:identifier>id-lazy-zip</dc:identifier>
            </metadata>
            <manifest>
              <item id="css" href="Styles/shared.css" media-type="text/css"/>
              <item id="img" href="Images/dot.svg" media-type="image/svg+xml"/>
              <item id="c1" href="Text/c1.xhtml" media-type="application/xhtml+xml"/>
              <item id="c2" href="Text/c2.xhtml" media-type="application/xhtml+xml"/>
            </manifest>
            <spine><itemref idref="c1"/><itemref idref="c2"/></spine>
          </package>"#,
        )
        .unwrap();
      zip.start_file("OEBPS/Styles/shared.css", opts).unwrap();
      zip.write_all(b"p { line-height: 1.8; }").unwrap();
      zip.start_file("OEBPS/Images/dot.svg", opts).unwrap();
      zip.write_all(b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
      zip.start_file("OEBPS/Text/c1.xhtml", opts).unwrap();
      zip
        .write_all(br#"<html><head><link rel="stylesheet" href="../Styles/shared.css"/></head><body><p>One</p></body></html>"#)
        .unwrap();
      zip.start_file("OEBPS/Text/c2.xhtml", opts).unwrap();
      zip
        .write_all(br#"<html><head><link rel="stylesheet" href="../Styles/shared.css"/></head><body><p>Two</p></body></html>"#)
        .unwrap();
      zip.finish().unwrap();
    }
    fs::write(&epub_path, cursor.into_inner()).unwrap();

    let book = EpubBook::from_path(&epub_path).expect("lazy zip EPUB should parse");
    // Shared stylesheet parsed and stored only once.
    assert_eq!(book.stylesheets.len(), 1);
    assert!(book.chapter_scoped_css(0).contains("line-height: 1.8"));
    assert_eq!(book.chapter_scoped_css(0), book.chapter_scoped_css(1));

    // Lazy resource lookup serves on demand and caches cleanly.
    let img = book
      .resource("OEBPS/Images/dot.svg")
      .expect("resource should load lazily from zip");
    assert_eq!(img.mime_type, "image/svg+xml");
    assert!(img.bytes.starts_with(b"<svg"));

    let _ = fs::remove_file(&epub_path);
  }

  #[test]
  fn book_id_is_stable_across_zip_and_moved_apple_books_dirs() {
    let base = std::env::temp_dir().join(format!("folio-stable-id-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);

    let dir_a = base.join("a.epub");
    let dir_b = base.join("much-longer-folder-name-moved.epub");
    for dir in [&dir_a, &dir_b] {
      fs::create_dir_all(dir.join("META-INF")).unwrap();
      fs::create_dir_all(dir.join("OEBPS/Text")).unwrap();
      fs::write(
        dir.join("META-INF/container.xml"),
        r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#,
      )
      .unwrap();
      fs::write(
        dir.join("OEBPS/content.opf"),
        r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
          <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
            <dc:title>Stable ID Book</dc:title>
            <dc:identifier>urn:isbn:9780000000001</dc:identifier>
          </metadata>
          <manifest>
            <item id="c1" href="Text/ch1.xhtml" media-type="application/xhtml+xml"/>
          </manifest>
          <spine><itemref idref="c1"/></spine>
        </package>"#,
      )
      .unwrap();
      fs::write(
        dir.join("OEBPS/Text/ch1.xhtml"),
        "<html><body><p>Hello</p></body></html>",
      )
      .unwrap();
    }

    let mut cursor = Cursor::new(Vec::new());
    {
      let mut zip = ZipWriter::new(&mut cursor);
      let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
      zip.start_file("META-INF/container.xml", opts).unwrap();
      zip
        .write_all(br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#)
        .unwrap();
      zip.start_file("OEBPS/content.opf", opts).unwrap();
      zip
        .write_all(
          br#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
            <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
              <dc:title>Stable ID Book</dc:title>
              <dc:identifier>urn:isbn:9780000000001</dc:identifier>
            </metadata>
            <manifest>
              <item id="c1" href="Text/ch1.xhtml" media-type="application/xhtml+xml"/>
            </manifest>
            <spine><itemref idref="c1"/></spine>
          </package>"#,
        )
        .unwrap();
      zip.start_file("OEBPS/Text/ch1.xhtml", opts).unwrap();
      zip
        .write_all(b"<html><body><p>Hello</p></body></html>")
        .unwrap();
      zip.finish().unwrap();
    }

    let book_a = EpubBook::from_path(&dir_a).unwrap();
    let book_b = EpubBook::from_path(&dir_b).unwrap();
    let book_zip = EpubBook::from_bytes(&cursor.into_inner()).unwrap();

    assert_eq!(book_a.metadata.id, book_b.metadata.id);
    assert_eq!(book_a.metadata.id, book_zip.metadata.id);

    let _ = fs::remove_dir_all(&base);
  }
}
