//! EPUB book data model, file loading, full-text search, and built-in bilingual demo book.

pub mod css_scope;
pub mod highlight;
pub mod parser;
pub mod sanitize;

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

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
  pub title: String,
  pub authors: Vec<String>,
  pub language: String,
  pub cover_href: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocItem {
  pub id: String,
  pub label: String,
  pub href: String,
  pub fragment: Option<String>,
  pub children: Vec<TocItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineChapter {
  pub index: usize,
  pub href: String,
  pub title: String,
  pub raw_html: String,
  pub sanitized_html: String,
  pub scoped_css: String,
  pub plain_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceData {
  pub mime_type: String,
  pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
  pub chapter_index: usize,
  pub chapter_title: String,
  pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpubBook {
  pub metadata: BookMetadata,
  pub toc: Vec<TocItem>,
  pub chapters: Vec<SpineChapter>,
  pub resources: HashMap<String, ResourceData>,
}

impl EpubBook {
  /// Loads and parses an `.epub` archive or Apple Books unpacked `.epub` directory from disk.
  pub fn from_path(path: &Path) -> Result<Self, EpubError> {
    if path.is_dir() {
      return parser::parse_epub_dir(path);
    }
    let bytes = fs::read(path)?;
    Self::from_bytes(&bytes)
  }

  /// Parses an `.epub` archive from in-memory bytes.
  pub fn from_bytes(bytes: &[u8]) -> Result<Self, EpubError> {
    parser::parse_epub_bytes(bytes)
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

  /// Looks up an embedded resource (image, SVG, font) by normalized archive path.
  pub fn resource(&self, raw_path: &str) -> Option<&ResourceData> {
    let decoded = sanitize::percent_decode(raw_path);
    let normalized = sanitize::normalize_archive_path(&decoded);
    self.resources.get(&normalized).or_else(|| {
      let lower = normalized.to_ascii_lowercase();
      self
        .resources
        .iter()
        .find(|(k, _)| k.to_ascii_lowercase() == lower)
        .map(|(_, v)| v)
    })
  }

  /// Searches plain text across all chapters and returns context snippets.
  pub fn search(&self, query: &str, max_results: usize) -> Vec<SearchHit> {
    let trimmed = query.trim();
    if trimmed.is_empty() || max_results == 0 {
      return Vec::new();
    }
    let needle = trimmed.to_lowercase();
    let mut hits = Vec::new();

    for ch in &self.chapters {
      let hay_lower = ch.plain_text.to_lowercase();
      let mut search_from = 0;
      while let Some(rel) = hay_lower[search_from..].find(&needle) {
        let match_byte = search_from + rel;
        let snippet = extract_snippet(&ch.plain_text, match_byte, needle.len());
        hits.push(SearchHit {
          chapter_index: ch.index,
          chapter_title: ch.title.clone(),
          snippet,
        });
        if hits.len() >= max_results {
          return hits;
        }
        search_from = match_byte + needle.len().max(1);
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

fn extract_snippet(text: &str, byte_index: usize, needle_len: usize) -> String {
  // Snap safely to UTF-8 char boundaries around `byte_index`.
  let clamped = byte_index.min(text.len());
  let mut start = clamped.saturating_sub(48);
  while start > 0 && !text.is_char_boundary(start) {
    start -= 1;
  }
  let mut end = (clamped + needle_len + 64).min(text.len());
  while end < text.len() && !text.is_char_boundary(end) {
    end += 1;
  }
  let prefix = if start > 0 { "…" } else { "" };
  let suffix = if end < text.len() { "…" } else { "" };
  format!("{prefix}{}{suffix}", text[start..end].trim())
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
    assert!(hits[0].snippet.contains("Hello EPUB 2 world!"));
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
}
