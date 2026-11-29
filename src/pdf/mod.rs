//! Lightweight PDF document backing: stable content fingerprint, HTTP Range
//! byte-slice streaming, and embedded offline PDF.js + compressed CMap lookup.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use crate::epub::{BookMetadata, TocItem};

/// URL prefix served by the desktop custom asset handler for PDF.js and active PDF bytes.
pub const PDF_ASSET_PREFIX: &str = "/pdf-res";

/// Embedded offline PDF.js (legacy build for wide WKWebView / WebView2 / WebKitGTK compatibility).
pub const PDF_JS_MJS: &[u8] = include_bytes!("../../assets/pdfjs/pdf.min.mjs");
pub const PDF_WORKER_MJS: &[u8] = include_bytes!("../../assets/pdfjs/pdf.worker.min.mjs");
const PDF_CMAPS_ZIP: &[u8] = include_bytes!("../../assets/pdfjs/cmaps.zip");

/// Hard upper bound for a single HTTP Range slice so one request never allocates unbounded memory.
const MAX_RANGE_CHUNK_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug)]
pub enum PdfError {
  Io(io::Error),
  InvalidFormat(String),
}

impl fmt::Display for PdfError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Io(err) => write!(f, "IO error: {err}"),
      Self::InvalidFormat(msg) => write!(f, "Invalid PDF: {msg}"),
    }
  }
}

impl std::error::Error for PdfError {}

impl From<io::Error> for PdfError {
  fn from(value: io::Error) -> Self {
    Self::Io(value)
  }
}

/// On-disk PDF document with lazy range-based byte streaming and dynamically populated outline.
#[derive(Debug, Clone)]
pub struct PdfDoc {
  pub metadata: BookMetadata,
  pub path: PathBuf,
  pub file_size: u64,
  pub page_count: usize,
  pub toc: Vec<TocItem>,
}

impl PdfDoc {
  /// Opens a local `.pdf` file, validates its `%PDF-` signature, and computes a
  /// path-independent stable fingerprint for annotation persistence.
  pub fn from_path(path: &Path) -> Result<Self, PdfError> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() {
      return Err(PdfError::InvalidFormat("PDF 路径不是常规文件".to_string()));
    }
    let file_size = meta.len();
    if file_size < 8 {
      return Err(PdfError::InvalidFormat("PDF 文件过小或已损坏".to_string()));
    }

    let mut file = File::open(path)?;
    let header_len = file_size.min(1024) as usize;
    let mut header = vec![0u8; header_len];
    file.read_exact(&mut header)?;
    if !header.windows(5).any(|w| w == b"%PDF-") {
      return Err(PdfError::InvalidFormat("缺少 %PDF- 文件头标识".to_string()));
    }

    let id = compute_pdf_fingerprint(&mut file, file_size)?;
    let title = path
      .file_stem()
      .and_then(|s| s.to_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .unwrap_or("Untitled PDF")
      .to_string();

    Ok(Self {
      metadata: BookMetadata {
        id,
        legacy_id: None,
        title,
        authors: Vec::new(),
        language: String::new(),
        cover_href: None,
      },
      path: path.to_path_buf(),
      file_size,
      page_count: 1,
      toc: Vec::new(),
    })
  }

  /// Returns an updated clone with the real page count, outline, and optional metadata
  /// reported by PDF.js after parsing the document header and catalog.
  pub fn with_loaded_info(
    &self,
    page_count: usize,
    title: Option<String>,
    authors: Vec<String>,
    toc: Vec<TocItem>,
  ) -> Self {
    let mut next = self.clone();
    next.page_count = page_count.max(1);
    if let Some(t) = title.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
      next.metadata.title = t;
    }
    if !authors.is_empty() {
      next.metadata.authors = authors;
    }
    next.toc = toc;
    next
  }

  /// Reads an inclusive byte range `[start, end_inclusive]` from the backing PDF file.
  pub fn read_range(&self, start: u64, end_inclusive: u64) -> io::Result<Vec<u8>> {
    if self.file_size == 0 || start >= self.file_size || start > end_inclusive {
      return Ok(Vec::new());
    }
    let clamped_end = end_inclusive.min(self.file_size - 1);
    let len = (clamped_end - start + 1).min(MAX_RANGE_CHUNK_BYTES);
    let mut file = File::open(&self.path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity(len as usize);
    file.take(len).read_to_end(&mut buf)?;
    Ok(buf)
  }

  /// Reads the entire PDF file into memory (used only when the client omits `Range`).
  pub fn read_all(&self) -> io::Result<Vec<u8>> {
    fs::read(&self.path)
  }
}

/// Formats a 1-based PDF page number into a canonical section href (`page-12`).
pub fn pdf_page_href(page_1based: usize) -> String {
  format!("page-{}", page_1based.max(1))
}

/// Parses a canonical PDF page href (`page-12`) back into a 1-based page number.
pub fn parse_pdf_page_href(href: &str) -> Option<usize> {
  let clean = href.split('#').next().unwrap_or(href).trim();
  clean
    .strip_prefix("page-")
    .and_then(|n| n.parse::<usize>().ok())
    .filter(|&p| p >= 1)
}

/// Parses a single HTTP `Range` header (`bytes=start-end`, `bytes=start-`, or `bytes=-suffix`)
/// against `total_len`, returning an inclusive `(start, end)` tuple.
pub fn parse_http_range(header: &str, total_len: u64) -> Option<(u64, u64)> {
  if total_len == 0 {
    return None;
  }
  let spec = header.trim().strip_prefix("bytes=")?;
  let first_range = spec.split(',').next()?.trim();
  let (start_str, end_str) = first_range.split_once('-')?;
  let start_str = start_str.trim();
  let end_str = end_str.trim();

  if start_str.is_empty() {
    let suffix = end_str.parse::<u64>().ok()?;
    if suffix == 0 {
      return None;
    }
    let start = total_len.saturating_sub(suffix);
    return Some((start, total_len - 1));
  }

  let start = start_str.parse::<u64>().ok()?;
  if start >= total_len {
    return None;
  }

  let end = if end_str.is_empty() {
    (start + MAX_RANGE_CHUNK_BYTES - 1).min(total_len - 1)
  } else {
    let parsed_end = end_str.parse::<u64>().ok()?;
    if parsed_end < start {
      return None;
    }
    parsed_end.min(total_len - 1)
  };
  Some((start, end))
}

/// Reads a single packed `.bcmap` file from the embedded `assets/pdfjs/cmaps.zip`.
pub fn read_cmap(name: &str) -> Option<Vec<u8>> {
  let trimmed = name.trim_start_matches('/');
  if trimmed.is_empty()
    || trimmed.contains("..")
    || trimmed.contains('/')
    || trimmed.contains('\\')
  {
    return None;
  }
  let mut archive = ZipArchive::new(Cursor::new(PDF_CMAPS_ZIP)).ok()?;
  let mut entry = archive.by_name(trimmed).ok()?;
  let mut buf = Vec::with_capacity(entry.size() as usize);
  entry.read_to_end(&mut buf).ok()?;
  Some(buf)
}

/// Computes a stable path-independent FNV-1a fingerprint from file size + head 64 KB + tail 64 KB.
fn compute_pdf_fingerprint(file: &mut File, file_size: u64) -> io::Result<String> {
  const SAMPLE_BYTES: u64 = 64 * 1024;
  let mut hash: u64 = 0xcbf29ce484222325;
  let mix = |h: &mut u64, bytes: &[u8]| {
    for &b in bytes {
      *h ^= u64::from(b);
      *h = h.wrapping_mul(0x100000001b3);
    }
  };

  mix(&mut hash, b"pdf-v1:");
  mix(&mut hash, &file_size.to_le_bytes());

  file.seek(SeekFrom::Start(0))?;
  let head_len = file_size.min(SAMPLE_BYTES) as usize;
  let mut head = vec![0u8; head_len];
  file.read_exact(&mut head)?;
  mix(&mut hash, &head);

  if file_size > SAMPLE_BYTES {
    let tail_start = file_size.saturating_sub(SAMPLE_BYTES);
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail = Vec::with_capacity(SAMPLE_BYTES as usize);
    file.read_to_end(&mut tail)?;
    mix(&mut hash, &tail);
  }

  Ok(format!("pdf-{hash:016x}"))
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::env;

  #[test]
  fn parse_http_range_handles_explicit_open_and_suffix_ranges() {
    assert_eq!(parse_http_range("bytes=0-1023", 4096), Some((0, 1023)));
    assert_eq!(parse_http_range("bytes=100-9999", 500), Some((100, 499)));
    assert_eq!(parse_http_range("bytes=400-", 500), Some((400, 499)));
    assert_eq!(parse_http_range("bytes=-100", 500), Some((400, 499)));
    assert_eq!(parse_http_range("bytes=500-600", 500), None);
    assert_eq!(parse_http_range("bytes=300-200", 500), None);
    assert_eq!(parse_http_range("items=0-10", 500), None);
  }

  #[test]
  fn pdf_page_href_roundtrips_and_strips_fragments() {
    assert_eq!(pdf_page_href(1), "page-1");
    assert_eq!(pdf_page_href(42), "page-42");
    assert_eq!(parse_pdf_page_href("page-42"), Some(42));
    assert_eq!(parse_pdf_page_href("page-7#dest"), Some(7));
    assert_eq!(parse_pdf_page_href("page-0"), None);
    assert_eq!(parse_pdf_page_href("ch01.xhtml"), None);
  }

  #[test]
  fn read_cmap_loads_cjk_bcmap_and_rejects_traversal() {
    let cjk = read_cmap("UniGB-UTF16-H.bcmap").expect("Chinese CMap should exist in cmaps.zip");
    assert!(!cjk.is_empty());
    assert!(read_cmap("../Cargo.toml").is_none());
    assert!(read_cmap("sub/UniGB-UTF16-H.bcmap").is_none());
  }

  #[test]
  fn pdf_doc_validates_header_fingerprints_stably_and_reads_ranges() {
    let base = env::temp_dir().join(format!("folio-pdf-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).expect("create temp dir");

    let content = b"%PDF-1.7\n% sample pdf payload for range and fingerprint testing\n%%EOF\n";
    let path_a = base.join("Design-Doc.pdf");
    let path_b = base.join("Moved-Copy.pdf");
    fs::write(&path_a, content).expect("write pdf a");
    fs::write(&path_b, content).expect("write pdf b");

    let doc_a = PdfDoc::from_path(&path_a).expect("open pdf a");
    let doc_b = PdfDoc::from_path(&path_b).expect("open pdf b");
    assert_eq!(doc_a.metadata.id, doc_b.metadata.id);
    assert!(doc_a.metadata.id.starts_with("pdf-"));
    assert_eq!(doc_a.metadata.title, "Design-Doc");
    assert_eq!(doc_a.file_size, content.len() as u64);

    let slice = doc_a.read_range(0, 7).expect("read range");
    assert_eq!(slice, b"%PDF-1.7");

    let bad = base.join("not-a-pdf.pdf");
    fs::write(&bad, b"hello world not pdf").expect("write invalid pdf");
    assert!(PdfDoc::from_path(&bad).is_err());

    let _ = fs::remove_dir_all(&base);
  }
}
