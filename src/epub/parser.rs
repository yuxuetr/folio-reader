//! EPUB 2 & EPUB 3 archive parser (ZIP or Apple Books unpacked `.epub` directory
//! -> container.xml -> OPF -> nav.xhtml / toc.ncx).

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use roxmltree::{Document, Node};
use zip::ZipArchive;

use super::css_scope::{extract_chapter_css_sources, scope_css};
use super::sanitize::{normalize_archive_path, prepare_chapter_html, resolve_archive_href};
use super::{
  BookMetadata, EpubBook, EpubError, ResourceBacking, ResourceCache, ResourceData, SpineChapter,
  TocItem,
};

#[derive(Debug, Clone)]
struct ManifestItem {
  href: String,
  media_type: String,
  properties: String,
}

enum ArchiveSource<'a> {
  ZipBytes(ZipArchive<Cursor<&'a [u8]>>, usize),
  ZipFile(ZipArchive<File>, usize),
  Dir(PathBuf),
}

impl ArchiveSource<'_> {
  fn read_bytes(&mut self, path: &str) -> Result<Vec<u8>, EpubError> {
    let normalized = normalize_archive_path(path);
    match self {
      Self::ZipBytes(archive, _) => read_zip_entry_bytes(archive, &normalized),
      Self::ZipFile(archive, _) => read_zip_entry_bytes(archive, &normalized),
      Self::Dir(root) => read_dir_entry_bytes(root, &normalized),
    }
  }

  fn read_string(&mut self, path: &str) -> Result<String, EpubError> {
    let bytes = self.read_bytes(path)?;
    let text = String::from_utf8(bytes)
      .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned());
    Ok(text.trim_start_matches('\u{feff}').to_string())
  }

  fn size_hint(&self) -> usize {
    match self {
      Self::ZipBytes(_, len) | Self::ZipFile(_, len) => *len,
      Self::Dir(root) => root.to_string_lossy().len(),
    }
  }
}

/// Asset URL prefix served by the Dioxus Desktop custom asset handler.
pub const EPUB_ASSET_PREFIX: &str = "/epub-res";

/// Parses an EPUB 2/3 archive from raw ZIP bytes (loads resources into memory).
pub fn parse_epub_bytes(bytes: &[u8]) -> Result<EpubBook, EpubError> {
  let cursor = Cursor::new(bytes);
  let archive = ZipArchive::new(cursor)?;
  let source = ArchiveSource::ZipBytes(archive, bytes.len());
  parse_epub_source(source)
}

/// Parses an EPUB 2/3 archive directly from a disk file handle (streaming ZIP,
/// lazy on-demand resource loading with bounded cache).
pub fn parse_epub_file(path: &Path) -> Result<EpubBook, EpubError> {
  let file = File::open(path)?;
  let file_len = file.metadata().map(|m| m.len() as usize).unwrap_or(0);
  let archive = ZipArchive::new(file)?;
  let source = ArchiveSource::ZipFile(archive, file_len);
  parse_epub_source(source)
}

/// Parses an unpacked Apple Books-style `.epub` directory package from disk
/// (lazy on-demand resource loading with bounded cache).
pub fn parse_epub_dir(dir: &Path) -> Result<EpubBook, EpubError> {
  let source = ArchiveSource::Dir(dir.to_path_buf());
  parse_epub_source(source)
}

fn parse_epub_source(mut source: ArchiveSource<'_>) -> Result<EpubBook, EpubError> {
  let container_xml = source.read_string("META-INF/container.xml")?;
  let opf_path = parse_container_rootfile(&container_xml)?;
  let opf_xml = source.read_string(&opf_path)?;
  let opf_doc = Document::parse(&opf_xml)?;

  let mut title = String::new();
  let mut authors = Vec::new();
  let mut language = String::from("en");
  let mut identifier = String::new();
  let mut meta_cover_id: Option<String> = None;

  if let Some(meta_node) = find_child_by_local_name(opf_doc.root_element(), "metadata") {
    for child in meta_node.children().filter(|n| n.is_element()) {
      match child.tag_name().name() {
        "title" if title.is_empty() => {
          if let Some(t) = child.text() {
            title = t.trim().to_string();
          }
        }
        "creator" => {
          if let Some(a) = child.text() {
            let trimmed = a.trim();
            if !trimmed.is_empty() {
              authors.push(trimmed.to_string());
            }
          }
        }
        "language" => {
          if let Some(l) = child.text() {
            let trimmed = l.trim();
            if !trimmed.is_empty() {
              language = trimmed.to_string();
            }
          }
        }
        "identifier" if identifier.is_empty() => {
          if let Some(id) = child.text() {
            identifier = id.trim().to_string();
          }
        }
        "meta" if child.attribute("name") == Some("cover") => {
          if let Some(content) = child.attribute("content") {
            meta_cover_id = Some(content.trim().to_string());
          }
        }
        _ => {}
      }
    }
  }

  let mut manifest: HashMap<String, ManifestItem> = HashMap::new();
  let mut nav_href: Option<String> = None;
  let mut ncx_href: Option<String> = None;
  let mut cover_href: Option<String> = None;

  if let Some(manifest_node) = find_child_by_local_name(opf_doc.root_element(), "manifest") {
    for item in manifest_node.children().filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
      let Some(id) = item.attribute("id") else {
        continue;
      };
      let Some(raw_href) = item.attribute("href") else {
        continue;
      };
      let media_type = item.attribute("media-type").unwrap_or("").to_string();
      let properties = item.attribute("properties").unwrap_or("").to_string();
      let (resolved_href, _) = resolve_archive_href(&opf_path, raw_href);

      if properties.split_whitespace().any(|p| p == "nav") {
        nav_href = Some(resolved_href.clone());
      }
      if media_type == "application/x-dtbncx+xml" {
        ncx_href = Some(resolved_href.clone());
      }
      if properties.split_whitespace().any(|p| p == "cover-image") {
        cover_href = Some(resolved_href.clone());
      }

      manifest.insert(
        id.to_string(),
        ManifestItem {
          href: resolved_href,
          media_type,
          properties,
        },
      );
    }
  }

  if cover_href.is_none()
    && let Some(cover_id) = meta_cover_id
    && let Some(item) = manifest.get(&cover_id)
  {
    cover_href = Some(item.href.clone());
  }

  let spine_node = find_child_by_local_name(opf_doc.root_element(), "spine")
    .ok_or_else(|| EpubError::InvalidStructure("OPF is missing <spine>".to_string()))?;

  if ncx_href.is_none()
    && let Some(toc_id) = spine_node.attribute("toc")
    && let Some(item) = manifest.get(toc_id)
  {
    ncx_href = Some(item.href.clone());
  }

  let mut spine_items: Vec<ManifestItem> = Vec::new();
  for itemref in spine_node
    .children()
    .filter(|n| n.is_element() && n.tag_name().name() == "itemref")
  {
    let Some(idref) = itemref.attribute("idref") else {
      continue;
    };
    if let Some(item) = manifest.get(idref) {
      spine_items.push(item.clone());
    }
  }

  if spine_items.is_empty() {
    return Err(EpubError::InvalidStructure(
      "OPF <spine> contains no readable chapters".to_string(),
    ));
  }

  // Parse TOC: prefer EPUB 3 nav.xhtml, fall back to EPUB 2 toc.ncx.
  let mut toc = Vec::new();
  if let Some(ref href) = nav_href
    && let Ok(nav_xml) = source.read_string(href)
  {
    toc = parse_epub3_nav(&nav_xml, href);
  }
  if toc.is_empty()
    && let Some(ref href) = ncx_href
    && let Ok(ncx_xml) = source.read_string(href)
  {
    toc = parse_epub2_ncx(&ncx_xml, href);
  }

  // Build href -> TOC label lookup so chapters get clean titles.
  let mut toc_labels: HashMap<String, String> = HashMap::new();
  collect_toc_labels(&toc, &mut toc_labels);

  // Load spine chapters and deduplicate external stylesheet parsing/storage.
  let mut chapters = Vec::with_capacity(spine_items.len());
  let mut stylesheets: HashMap<String, String> = HashMap::new();
  for (index, item) in spine_items.iter().enumerate() {
    let raw_html = source.read_string(&item.href)?;
    let (linked_css_paths, inline_css_blocks) = extract_chapter_css_sources(&raw_html, &item.href);

    let mut linked_css = Vec::with_capacity(linked_css_paths.len());
    for css_path in linked_css_paths {
      if !stylesheets.contains_key(&css_path)
        && let Ok(css_raw) = source.read_string(&css_path)
      {
        let scoped = scope_css(
          &css_raw,
          &css_path,
          EPUB_ASSET_PREFIX,
          ".epub-chapter-body.epub-original-css",
        );
        stylesheets.insert(css_path.clone(), scoped);
      }
      if stylesheets.contains_key(&css_path) {
        linked_css.push(css_path);
      }
    }

    let mut inline_scoped_css = String::new();
    for block in inline_css_blocks {
      inline_scoped_css.push_str(&scope_css(
        &block,
        &item.href,
        EPUB_ASSET_PREFIX,
        ".epub-chapter-body.epub-original-css",
      ));
    }

    let prepared = prepare_chapter_html(&raw_html, &item.href, EPUB_ASSET_PREFIX);
    let chapter_title = toc_labels
      .get(&item.href)
      .cloned()
      .or(prepared.heading_title)
      .unwrap_or_else(|| format!("Chapter {}", index + 1));

    chapters.push(SpineChapter {
      index,
      href: item.href.clone(),
      title: chapter_title,
      sanitized_html: prepared.html,
      linked_css,
      inline_scoped_css,
      plain_text: prepared.plain_text,
    });
  }

  // If neither nav.xhtml nor toc.ncx yielded items, synthesize TOC from spine.
  if toc.is_empty() {
    toc = chapters
      .iter()
      .map(|ch| TocItem {
        id: format!("toc-spine-{}", ch.index),
        label: ch.title.clone(),
        href: ch.href.clone(),
        fragment: None,
        children: Vec::new(),
      })
      .collect();
  }

  if title.is_empty() {
    title = chapters
      .first()
      .map(|c| c.title.clone())
      .unwrap_or_else(|| "Untitled Book".to_string());
  }

  let book_id = compute_book_fingerprint(&identifier, &title, &chapters);
  let legacy_id = compute_legacy_book_fingerprint(&identifier, &title, chapters.len(), source.size_hint());
  let legacy_id = (legacy_id != book_id).then_some(legacy_id);
  let _ = manifest.values().map(|m| &m.properties);

  // Build resource backing: disk-backed ZIP/Dir books load media lazily on demand
  // with a bounded cache; in-memory byte buffers keep resources in RAM.
  let resources = match source {
    ArchiveSource::ZipBytes(mut archive, _) => {
      let mut map: HashMap<String, ResourceData> = HashMap::new();
      for item in manifest.values() {
        if is_skipped_manifest_resource(&item.media_type) {
          continue;
        }
        let normalized = normalize_archive_path(&item.href);
        if let Ok(data) = read_zip_entry_bytes(&mut archive, &normalized) {
          let mime = effective_mime(&item.media_type, &item.href);
          map.insert(
            item.href.clone(),
            ResourceData {
              mime_type: mime,
              bytes: data,
            },
          );
        }
      }
      ResourceBacking::Memory(map)
    }
    ArchiveSource::ZipFile(archive, _) => {
      let mime_types = build_mime_map(&manifest);
      ResourceBacking::ZipFile {
        archive: Mutex::new(archive),
        mime_types,
        cache: Mutex::new(ResourceCache::default()),
      }
    }
    ArchiveSource::Dir(root) => {
      let mime_types = build_mime_map(&manifest);
      ResourceBacking::Dir {
        root,
        mime_types,
        cache: Mutex::new(ResourceCache::default()),
      }
    }
  };

  Ok(EpubBook {
    metadata: BookMetadata {
      id: book_id,
      legacy_id,
      title,
      authors,
      language,
      cover_href,
    },
    source_path: None,
    toc,
    chapters,
    stylesheets,
    resources,
  })
}

fn is_skipped_manifest_resource(media_type: &str) -> bool {
  media_type == "application/xhtml+xml"
    || media_type == "text/html"
    || media_type == "application/x-dtbncx+xml"
}

fn effective_mime(media_type: &str, href: &str) -> String {
  if media_type.is_empty() {
    guess_mime_from_path(href).to_string()
  } else {
    media_type.to_string()
  }
}

fn build_mime_map(manifest: &HashMap<String, ManifestItem>) -> HashMap<String, String> {
  let mut mime_types = HashMap::new();
  for item in manifest.values() {
    if is_skipped_manifest_resource(&item.media_type) {
      continue;
    }
    mime_types.insert(item.href.clone(), effective_mime(&item.media_type, &item.href));
  }
  mime_types
}

fn parse_container_rootfile(container_xml: &str) -> Result<String, EpubError> {
  let doc = Document::parse(container_xml)?;
  for node in doc.descendants() {
    if node.is_element()
      && node.tag_name().name() == "rootfile"
      && let Some(full_path) = node.attribute("full-path")
    {
      return Ok(normalize_archive_path(full_path));
    }
  }
  Err(EpubError::InvalidStructure(
    "META-INF/container.xml is missing rootfile full-path".to_string(),
  ))
}

fn parse_epub3_nav(nav_xml: &str, nav_href: &str) -> Vec<TocItem> {
  let Ok(doc) = Document::parse(nav_xml) else {
    return Vec::new();
  };

  let toc_nav = doc
    .descendants()
    .find(|n| {
      n.is_element()
        && n.tag_name().name() == "nav"
        && n
          .attributes()
          .any(|a| a.name() == "type" && a.value().split_whitespace().any(|v| v == "toc"))
    })
    .or_else(|| {
      doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "nav")
    });

  let Some(nav) = toc_nav else {
    return Vec::new();
  };
  let Some(ol) = find_child_by_local_name(nav, "ol") else {
    return Vec::new();
  };

  let mut counter = 0usize;
  parse_nav_ol(ol, nav_href, &mut counter)
}

fn parse_nav_ol(ol: Node<'_, '_>, nav_href: &str, counter: &mut usize) -> Vec<TocItem> {
  let mut items = Vec::new();
  for li in ol
    .children()
    .filter(|n| n.is_element() && n.tag_name().name() == "li")
  {
    let anchor = find_child_by_local_name(li, "a");
    let span = find_child_by_local_name(li, "span");
    let label = anchor
      .or(span)
      .map(collect_element_text)
      .unwrap_or_default()
      .trim()
      .to_string();

    let (href, fragment) = anchor
      .and_then(|a| a.attribute("href"))
      .map(|raw| resolve_archive_href(nav_href, raw))
      .unwrap_or_else(|| (String::new(), None));

    let children = find_child_by_local_name(li, "ol")
      .map(|child_ol| parse_nav_ol(child_ol, nav_href, counter))
      .unwrap_or_default();

    if label.is_empty() && children.is_empty() {
      continue;
    }

    let id = format!("toc-nav-{counter}");
    *counter += 1;

    // If a parent grouping `<span>` has no href, inherit its first child's href.
    let resolved_href = if href.is_empty() {
      children.first().map(|c| c.href.clone()).unwrap_or_default()
    } else {
      href
    };

    items.push(TocItem {
      id,
      label,
      href: resolved_href,
      fragment,
      children,
    });
  }
  items
}

fn parse_epub2_ncx(ncx_xml: &str, ncx_href: &str) -> Vec<TocItem> {
  let Ok(doc) = Document::parse(ncx_xml) else {
    return Vec::new();
  };
  let Some(nav_map) = doc
    .descendants()
    .find(|n| n.is_element() && n.tag_name().name() == "navMap")
  else {
    return Vec::new();
  };

  let mut counter = 0usize;
  parse_ncx_points(nav_map, ncx_href, &mut counter)
}

fn parse_ncx_points(parent: Node<'_, '_>, ncx_href: &str, counter: &mut usize) -> Vec<TocItem> {
  let mut items = Vec::new();
  for point in parent
    .children()
    .filter(|n| n.is_element() && n.tag_name().name() == "navPoint")
  {
    let label = find_child_by_local_name(point, "navLabel")
      .and_then(|nl| find_child_by_local_name(nl, "text"))
      .map(collect_element_text)
      .unwrap_or_default()
      .trim()
      .to_string();

    let (href, fragment) = find_child_by_local_name(point, "content")
      .and_then(|c| c.attribute("src"))
      .map(|raw| resolve_archive_href(ncx_href, raw))
      .unwrap_or_else(|| (String::new(), None));

    let children = parse_ncx_points(point, ncx_href, counter);
    if label.is_empty() && children.is_empty() {
      continue;
    }

    let id = format!("toc-ncx-{counter}");
    *counter += 1;

    items.push(TocItem {
      id,
      label,
      href,
      fragment,
      children,
    });
  }
  items
}

fn find_child_by_local_name<'a, 'input>(
  node: Node<'a, 'input>,
  local_name: &str,
) -> Option<Node<'a, 'input>> {
  node
    .children()
    .find(|child| child.is_element() && child.tag_name().name() == local_name)
}

fn collect_element_text(node: Node<'_, '_>) -> String {
  let mut out = String::new();
  for desc in node.descendants().filter(|n| n.is_text()) {
    if let Some(text) = desc.text() {
      out.push_str(text);
    }
  }
  out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_toc_labels(items: &[TocItem], map: &mut HashMap<String, String>) {
  for item in items {
    if !item.href.is_empty() && !item.label.is_empty() {
      map.entry(item.href.clone()).or_insert_with(|| item.label.clone());
    }
    collect_toc_labels(&item.children, map);
  }
}

pub(crate) fn read_zip_entry_bytes<R: Read + Seek>(
  archive: &mut ZipArchive<R>,
  normalized: &str,
) -> Result<Vec<u8>, EpubError> {
  let target_name = if archive.index_for_name(normalized).is_some() {
    normalized.to_string()
  } else {
    let target_lower = normalized.to_ascii_lowercase();
    (0..archive.len())
      .filter_map(|idx| archive.name_for_index(idx).map(str::to_string))
      .find(|name| normalize_archive_path(name).to_ascii_lowercase() == target_lower)
      .ok_or_else(|| EpubError::ChapterNotFound(normalized.to_string()))?
  };

  let mut entry = archive
    .by_name(&target_name)
    .map_err(|_| EpubError::ChapterNotFound(normalized.to_string()))?;

  let mut buf = Vec::with_capacity(entry.size() as usize);
  entry.read_to_end(&mut buf)?;
  Ok(buf)
}

pub(crate) fn read_dir_entry_bytes(root: &Path, normalized: &str) -> Result<Vec<u8>, EpubError> {
  let candidate = root.join(normalized);
  if candidate.is_file() {
    return Ok(fs::read(candidate)?);
  }
  // Case-insensitive segment traversal for Apple Books unpacked `.epub` packages.
  let mut current = root.to_path_buf();
  for segment in normalized.split('/') {
    let direct = current.join(segment);
    if direct.exists() {
      current = direct;
      continue;
    }
    let target_lower = segment.to_ascii_lowercase();
    let matched = fs::read_dir(&current)
      .ok()
      .and_then(|entries| {
        entries.flatten().find(|entry| {
          entry
            .file_name()
            .to_string_lossy()
            .to_ascii_lowercase()
            == target_lower
        })
      })
      .map(|entry| entry.path())
      .ok_or_else(|| EpubError::ChapterNotFound(normalized.to_string()))?;
    current = matched;
  }
  if current.is_file() {
    Ok(fs::read(current)?)
  } else {
    Err(EpubError::ChapterNotFound(normalized.to_string()))
  }
}

fn compute_book_fingerprint(identifier: &str, title: &str, chapters: &[SpineChapter]) -> String {
  // Deterministic 64-bit FNV-1a hash independent of filesystem path or ZIP compression
  // so ZIP `.epub` and Apple Books unpacked `.epub` directories share the same ID.
  let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
  let prime: u64 = 0x0100_0000_01b3;
  let feed = |h: &mut u64, data: &[u8]| {
    for &b in data {
      *h ^= u64::from(b);
      *h = h.wrapping_mul(prime);
    }
  };
  feed(&mut hash, identifier.as_bytes());
  feed(&mut hash, b"|");
  feed(&mut hash, title.as_bytes());
  feed(&mut hash, b"|");
  feed(&mut hash, &chapters.len().to_le_bytes());
  for ch in chapters {
    feed(&mut hash, b"|");
    feed(&mut hash, ch.href.as_bytes());
  }
  format!("book-{hash:016x}")
}

fn compute_legacy_book_fingerprint(
  identifier: &str,
  title: &str,
  chapter_count: usize,
  archive_len: usize,
) -> String {
  let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
  let prime: u64 = 0x0100_0000_01b3;
  let feed = |h: &mut u64, data: &[u8]| {
    for &b in data {
      *h ^= u64::from(b);
      *h = h.wrapping_mul(prime);
    }
  };
  feed(&mut hash, identifier.as_bytes());
  feed(&mut hash, b"|");
  feed(&mut hash, title.as_bytes());
  feed(&mut hash, b"|");
  feed(&mut hash, &chapter_count.to_le_bytes());
  feed(&mut hash, &archive_len.to_le_bytes());
  format!("book-{hash:016x}")
}

pub(crate) fn guess_mime_from_path(path: &str) -> &'static str {
  let lower = path.to_ascii_lowercase();
  if lower.ends_with(".png") {
    "image/png"
  } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
    "image/jpeg"
  } else if lower.ends_with(".gif") {
    "image/gif"
  } else if lower.ends_with(".webp") {
    "image/webp"
  } else if lower.ends_with(".svg") {
    "image/svg+xml"
  } else if lower.ends_with(".css") {
    "text/css"
  } else if lower.ends_with(".woff2") {
    "font/woff2"
  } else if lower.ends_with(".woff") {
    "font/woff"
  } else if lower.ends_with(".ttf") {
    "font/ttf"
  } else if lower.ends_with(".otf") {
    "font/otf"
  } else {
    "application/octet-stream"
  }
}
