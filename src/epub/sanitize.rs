//! XHTML body extraction, sanitization, relative resource/link rewriting,
//! block indexing (for area-box anchoring), and plain-text extraction.

use std::fmt::Write;

use super::highlight::highlight_pre_blocks;

/// Result of preparing a raw EPUB XHTML chapter for safe rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedChapter {
  pub html: String,
  pub plain_text: String,
  pub heading_title: Option<String>,
}

const DROPPED_CONTAINERS: &[&str] = &[
  "script", "style", "iframe", "object", "embed", "noscript", "head", "meta", "link", "base",
  "form",
];

const BLOCK_TAGS: &[&str] = &[
  "p", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "figure", "pre", "table", "ul", "ol",
  "div",
];

/// Resolves a relative URI against an archive file path (e.g. `OEBPS/Text/ch1.xhtml`
/// + `../Images/fig.png#top` -> `("OEBPS/Images/fig.png", Some("top"))`).
pub fn resolve_archive_href(base_file: &str, raw_href: &str) -> (String, Option<String>) {
  let trimmed = raw_href.trim();
  let (path_part, fragment) = match trimmed.split_once('#') {
    Some((p, f)) => (p, if f.is_empty() { None } else { Some(f.to_string()) }),
    None => (trimmed, None),
  };

  if path_part.is_empty() {
    return (normalize_archive_path(base_file), fragment);
  }

  let decoded = percent_decode(path_part);
  let combined = if let Some(stripped) = decoded.strip_prefix('/') {
    stripped.to_string()
  } else if let Some((dir, _)) = base_file.rsplit_once('/') {
    format!("{dir}/{decoded}")
  } else {
    decoded
  };

  (normalize_archive_path(&combined), fragment)
}

/// Normalizes POSIX-style ZIP entry paths, resolving `.` and `..` segments.
pub fn normalize_archive_path(raw: &str) -> String {
  let replaced = raw.replace('\\', "/");
  let mut segments: Vec<&str> = Vec::new();
  for segment in replaced.split('/') {
    match segment {
      "" | "." => {}
      ".." => {
        segments.pop();
      }
      other => segments.push(other),
    }
  }
  segments.join("/")
}

/// Decodes `%XX` sequences in archive hrefs (common for spaces and CJK filenames).
pub fn percent_decode(input: &str) -> String {
  let bytes = input.as_bytes();
  let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%'
      && i + 2 < bytes.len()
      && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
    {
      out.push((hi << 4) | lo);
      i += 3;
      continue;
    }
    out.push(bytes[i]);
    i += 1;
  }
  String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

/// Encodes archive paths safely for `/epub-res/<path>` URLs while preserving `/`.
pub fn percent_encode_path(path: &str) -> String {
  let mut encoded = String::with_capacity(path.len());
  for &b in path.as_bytes() {
    if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
      encoded.push(b as char);
    } else {
      let _ = write!(&mut encoded, "%{b:02X}");
    }
  }
  encoded
}

fn hex_val(b: u8) -> Option<u8> {
  match b {
    b'0'..=b'9' => Some(b - b'0'),
    b'a'..=b'f' => Some(b - b'a' + 10),
    b'A'..=b'F' => Some(b - b'A' + 10),
    _ => None,
  }
}

/// Extracts `<body>` inner HTML, strips active content, rewrites resource & chapter links,
/// stamps `data-epub-block` indices, and collects plain text + first heading title.
pub fn prepare_chapter_html(
  raw_xhtml: &str,
  chapter_href: &str,
  asset_prefix: &str,
) -> PreparedChapter {
  let body_slice = extract_body_inner(raw_xhtml);
  let mut out = String::with_capacity(body_slice.len());
  let mut plain = String::with_capacity(body_slice.len() / 2);
  let mut heading_title: Option<String> = None;
  let mut capturing_heading = false;
  let mut heading_buf = String::new();

  let mut skip_tag: Option<String> = None;
  let mut block_counter: usize = 0;

  let bytes = body_slice.as_bytes();
  let mut i = 0;

  while i < bytes.len() {
    if bytes[i] == b'<' {
      // HTML comment
      if body_slice[i..].starts_with("<!--") {
        if let Some(end_offset) = body_slice[i + 4..].find("-->") {
          i += 4 + end_offset + 3;
          continue;
        }
        break;
      }
      // XML processing instruction or DOCTYPE
      if body_slice[i..].starts_with("<?") || body_slice[i..].starts_with("<!") {
        if let Some(end_offset) = body_slice[i..].find('>') {
          i += end_offset + 1;
          continue;
        }
        break;
      }

      let Some(tag_end_rel) = find_tag_end(&body_slice[i..]) else {
        break;
      };
      let tag_raw = &body_slice[i + 1..i + tag_end_rel];
      i += tag_end_rel + 1;

      let trimmed = tag_raw.trim();
      if trimmed.is_empty() {
        continue;
      }

      if let Some(rest) = trimmed.strip_prefix('/') {
        let close_name = read_tag_name(rest).to_ascii_lowercase();
        if let Some(active_skip) = skip_tag.as_deref() {
          if active_skip == close_name {
            skip_tag = None;
          }
          continue;
        }

        if capturing_heading && matches!(close_name.as_str(), "h1" | "h2" | "h3") {
          capturing_heading = false;
          let candidate = heading_buf.trim().to_string();
          if !candidate.is_empty() && heading_title.is_none() {
            heading_title = Some(candidate);
          }
          heading_buf.clear();
        }

        if BLOCK_TAGS.contains(&close_name.as_str()) {
          push_plain_break(&mut plain);
        }

        if !matches!(close_name.as_str(), "html" | "body") {
          let _ = write!(&mut out, "</{close_name}>");
        }
        continue;
      }

      let self_closing = trimmed.ends_with('/');
      let inner = if self_closing {
        trimmed.trim_end_matches('/').trim_end()
      } else {
        trimmed
      };
      let tag_name = read_tag_name(inner).to_ascii_lowercase();
      if tag_name.is_empty() {
        continue;
      }

      if skip_tag.is_some() {
        continue;
      }

      if DROPPED_CONTAINERS.contains(&tag_name.as_str()) {
        if !self_closing && !is_void_tag(&tag_name) {
          skip_tag = Some(tag_name);
        }
        continue;
      }

      if matches!(tag_name.as_str(), "html" | "body") {
        continue;
      }

      if tag_name == "br" {
        plain.push('\n');
      }

      if heading_title.is_none() && matches!(tag_name.as_str(), "h1" | "h2" | "h3") && !self_closing
      {
        capturing_heading = true;
        heading_buf.clear();
      }

      let attr_str = inner[tag_name.len()..].trim();
      let attrs = parse_attributes(attr_str);

      out.push('<');
      out.push_str(&tag_name);

      if BLOCK_TAGS.contains(&tag_name.as_str()) && !self_closing {
        let _ = write!(&mut out, r#" data-epub-block="{block_counter}""#);
        block_counter += 1;
      }

      let mut rewritten_external_link = false;
      for (name, value) in attrs {
        let lower_name = name.to_ascii_lowercase();
        if lower_name.starts_with("on") || lower_name == "srcdoc" || lower_name == "data-epub-block"
        {
          continue;
        }

        if (tag_name == "img" && lower_name == "src")
          || (tag_name == "image" && matches!(lower_name.as_str(), "href" | "xlink:href"))
          || (tag_name == "source" && lower_name == "src")
        {
          if let Some(rewritten) = rewrite_resource_url(&value, chapter_href, asset_prefix) {
            let _ = write!(&mut out, r#" {lower_name}="{}""#, escape_attr(&rewritten));
          }
          continue;
        }

        if tag_name == "a" && lower_name == "href" {
          let href_trimmed = value.trim();
          if is_dangerous_scheme(href_trimmed) {
            continue;
          }
          if href_trimmed.starts_with("http://")
            || href_trimmed.starts_with("https://")
            || href_trimmed.starts_with("mailto:")
          {
            let _ = write!(&mut out, r#" href="{}""#, escape_attr(href_trimmed));
            rewritten_external_link = true;
          } else {
            let (target_path, fragment) = resolve_archive_href(chapter_href, href_trimmed);
            let full_target = match fragment {
              Some(frag) => format!("{target_path}#{frag}"),
              None => target_path,
            };
            let _ = write!(
              &mut out,
              r##" href="#" data-epub-href="{}""##,
              escape_attr(&full_target)
            );
          }
          continue;
        }

        if lower_name == "style" && is_dangerous_css(&value) {
          continue;
        }

        let _ = write!(&mut out, r#" {lower_name}="{}""#, escape_attr(&value));
      }

      if rewritten_external_link {
        out.push_str(r#" target="_blank" rel="noopener noreferrer""#);
      }

      if self_closing && !is_void_tag(&tag_name) {
        // Expand self-closing non-void HTML tags (e.g. `<div/>` or `<span/>` in XHTML)
        // so HTML5 parser does not swallow subsequent siblings.
        if is_svg_tag(&tag_name) {
          out.push_str(" />");
        } else {
          let _ = write!(&mut out, "></{tag_name}>");
        }
      } else {
        out.push('>');
      }
    } else {
      let next_lt = body_slice[i..].find('<').map_or(bytes.len(), |pos| i + pos);
      let text_chunk = &body_slice[i..next_lt];
      i = next_lt;

      if skip_tag.is_some() {
        continue;
      }

      out.push_str(text_chunk);
      let decoded = decode_basic_entities(text_chunk);
      if capturing_heading {
        heading_buf.push_str(&decoded);
      }
      append_normalized_plain(&mut plain, &decoded);
    }
  }

  PreparedChapter {
    html: highlight_pre_blocks(&out),
    plain_text: plain.trim().to_string(),
    heading_title,
  }
}

fn extract_body_inner(raw: &str) -> &str {
  let lower = raw.to_ascii_lowercase();
  let Some(body_start) = lower.find("<body") else {
    return raw;
  };
  let Some(open_end_rel) = raw[body_start..].find('>') else {
    return raw;
  };
  let content_start = body_start + open_end_rel + 1;
  let content_end = lower[content_start..]
    .rfind("</body>")
    .map_or(raw.len(), |rel| content_start + rel);
  &raw[content_start..content_end]
}

fn find_tag_end(slice: &str) -> Option<usize> {
  let bytes = slice.as_bytes();
  let mut quote: Option<u8> = None;
  let mut i = 1;
  while i < bytes.len() {
    let b = bytes[i];
    if let Some(q) = quote {
      if b == q {
        quote = None;
      }
    } else if b == b'"' || b == b'\'' {
      quote = Some(b);
    } else if b == b'>' {
      return Some(i);
    }
    i += 1;
  }
  None
}

fn read_tag_name(s: &str) -> &str {
  let end = s
    .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
    .unwrap_or(s.len());
  &s[..end]
}

fn parse_attributes(input: &str) -> Vec<(String, String)> {
  let mut attrs = Vec::new();
  let bytes = input.as_bytes();
  let mut i = 0;

  while i < bytes.len() {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    if i >= bytes.len() {
      break;
    }

    let name_start = i;
    while i < bytes.len()
      && !bytes[i].is_ascii_whitespace()
      && bytes[i] != b'='
      && bytes[i] != b'/'
    {
      i += 1;
    }
    let name = &input[name_start..i];
    if name.is_empty() {
      i += 1;
      continue;
    }

    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
      i += 1;
    }

    let value = if i < bytes.len() && bytes[i] == b'=' {
      i += 1;
      while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
      }
      if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
        let q = bytes[i];
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != q {
          i += 1;
        }
        let val = decode_basic_entities(&input[val_start..i]);
        if i < bytes.len() {
          i += 1;
        }
        val
      } else {
        let val_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
          i += 1;
        }
        decode_basic_entities(&input[val_start..i])
      }
    } else {
      String::new()
    };

    attrs.push((name.to_string(), value));
  }

  attrs
}

fn rewrite_resource_url(raw: &str, chapter_href: &str, asset_prefix: &str) -> Option<String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() || is_dangerous_scheme(trimmed) {
    return None;
  }
  if trimmed.starts_with("data:")
    || trimmed.starts_with("http://")
    || trimmed.starts_with("https://")
  {
    return Some(trimmed.to_string());
  }
  let (resolved, _) = resolve_archive_href(chapter_href, trimmed);
  let prefix = asset_prefix.trim_end_matches('/');
  Some(format!("{prefix}/{}", percent_encode_path(&resolved)))
}

fn is_dangerous_scheme(url: &str) -> bool {
  let normalized: String = url
    .chars()
    .filter(|c| !c.is_ascii_whitespace() && !c.is_control())
    .collect::<String>()
    .to_ascii_lowercase();
  normalized.starts_with("javascript:") || normalized.starts_with("vbscript:")
}

fn is_dangerous_css(style: &str) -> bool {
  let lower = style.to_ascii_lowercase();
  lower.contains("javascript:") || lower.contains("expression(") || lower.contains("@import")
}

fn is_void_tag(tag: &str) -> bool {
  matches!(
    tag,
    "area" | "base" | "br" | "col" | "hr" | "img" | "input" | "link" | "meta" | "source" | "wbr"
  )
}

fn is_svg_tag(tag: &str) -> bool {
  matches!(
    tag,
    "svg" | "path" | "circle" | "rect" | "line" | "polyline" | "polygon" | "ellipse" | "image"
      | "use" | "stop" | "defs" | "g" | "text" | "tspan"
  )
}

fn escape_attr(value: &str) -> String {
  let mut escaped = String::with_capacity(value.len());
  for ch in value.chars() {
    match ch {
      '&' => escaped.push_str("&amp;"),
      '"' => escaped.push_str("&quot;"),
      '<' => escaped.push_str("&lt;"),
      '>' => escaped.push_str("&gt;"),
      other => escaped.push(other),
    }
  }
  escaped
}

pub fn decode_basic_entities(input: &str) -> String {
  if !input.contains('&') {
    return input.to_string();
  }
  let mut out = String::with_capacity(input.len());
  let mut rest = input;
  while let Some(amp) = rest.find('&') {
    out.push_str(&rest[..amp]);
    rest = &rest[amp + 1..];
    if let Some(semi) = rest.find(';') {
      let entity = &rest[..semi];
      if let Some(decoded) = decode_entity(entity) {
        out.push_str(&decoded);
        rest = &rest[semi + 1..];
        continue;
      }
    }
    out.push('&');
  }
  out.push_str(rest);
  out
}

fn decode_entity(entity: &str) -> Option<String> {
  match entity {
    "amp" => Some("&".to_string()),
    "lt" => Some("<".to_string()),
    "gt" => Some(">".to_string()),
    "quot" => Some("\"".to_string()),
    "apos" => Some("'".to_string()),
    "nbsp" | "ensp" | "emsp" | "thinsp" => Some(" ".to_string()),
    "shy" | "zwj" | "zwnj" => Some(String::new()),
    "mdash" => Some("\u{2014}".to_string()),
    "ndash" => Some("\u{2013}".to_string()),
    "hellip" => Some("\u{2026}".to_string()),
    "ldquo" => Some("\u{201C}".to_string()),
    "rdquo" => Some("\u{201D}".to_string()),
    "lsquo" => Some("\u{2018}".to_string()),
    "rsquo" => Some("\u{2019}".to_string()),
    "sbquo" => Some("\u{201A}".to_string()),
    "bdquo" => Some("\u{201E}".to_string()),
    "laquo" => Some("\u{00AB}".to_string()),
    "raquo" => Some("\u{00BB}".to_string()),
    "copy" => Some("\u{00A9}".to_string()),
    "reg" => Some("\u{00AE}".to_string()),
    "trade" => Some("\u{2122}".to_string()),
    "deg" => Some("\u{00B0}".to_string()),
    "plusmn" => Some("\u{00B1}".to_string()),
    "times" => Some("\u{00D7}".to_string()),
    "divide" => Some("\u{00F7}".to_string()),
    "middot" => Some("\u{00B7}".to_string()),
    "bull" => Some("\u{2022}".to_string()),
    "sect" => Some("\u{00A7}".to_string()),
    "para" => Some("\u{00B6}".to_string()),
    "larr" => Some("\u{2190}".to_string()),
    "uarr" => Some("\u{2191}".to_string()),
    "rarr" => Some("\u{2192}".to_string()),
    "darr" => Some("\u{2193}".to_string()),
    "harr" => Some("\u{2194}".to_string()),
    "le" => Some("\u{2264}".to_string()),
    "ge" => Some("\u{2265}".to_string()),
    "ne" => Some("\u{2260}".to_string()),
    "asymp" => Some("\u{2248}".to_string()),
    "infin" => Some("\u{221E}".to_string()),
    "euro" => Some("\u{20AC}".to_string()),
    "pound" => Some("\u{00A3}".to_string()),
    "yen" => Some("\u{00A5}".to_string()),
    "cent" => Some("\u{00A2}".to_string()),
    other if other.starts_with("#x") || other.starts_with("#X") => {
      u32::from_str_radix(&other[2..], 16)
        .ok()
        .and_then(char::from_u32)
        .map(|c| c.to_string())
    }
    other if other.starts_with('#') => other[1..]
      .parse::<u32>()
      .ok()
      .and_then(char::from_u32)
      .map(|c| c.to_string()),
    _ => None,
  }
}

fn append_normalized_plain(plain: &mut String, text: &str) {
  for ch in text.chars() {
    if ch.is_whitespace() {
      if !plain.ends_with(' ') && !plain.ends_with('\n') && !plain.is_empty() {
        plain.push(' ');
      }
    } else {
      plain.push(ch);
    }
  }
}

fn push_plain_break(plain: &mut String) {
  if !plain.is_empty() && !plain.ends_with('\n') {
    plain.push('\n');
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn resolves_relative_paths_and_fragments() {
    assert_eq!(
      resolve_archive_href("OEBPS/Text/ch01.xhtml", "../Images/fig%201.png#top"),
      ("OEBPS/Images/fig 1.png".to_string(), Some("top".to_string()))
    );
    assert_eq!(
      resolve_archive_href("OEBPS/Text/ch01.xhtml", "#sec-2"),
      ("OEBPS/Text/ch01.xhtml".to_string(), Some("sec-2".to_string()))
    );
  }

  #[test]
  fn strips_scripts_handlers_and_rewrites_assets_and_links() {
    let raw = r#"<?xml version="1.0"?>
      <html>
        <head><title>Ignored</title><script>alert(1)</script></head>
        <body>
          <h1 onclick="evil()">Chapter One</h1>
          <p>Read <a href="ch02.xhtml#intro">next</a> or <a href="javascript:alert(1)">bad</a>.</p>
          <p><img src="../Images/cover art.png" onerror="boom()" alt="Cover"/></p>
          <script>window.pwn = true;</script>
        </body>
      </html>"#;

    let prepared = prepare_chapter_html(raw, "OEBPS/Text/ch01.xhtml", "/epub-res");

    assert!(!prepared.html.contains("alert(1)"));
    assert!(!prepared.html.contains("onclick"));
    assert!(!prepared.html.contains("onerror"));
    assert!(!prepared.html.contains("javascript:"));
    assert!(prepared.html.contains(r#"data-epub-block="0""#));
    assert!(prepared.html.contains(r#"data-epub-href="OEBPS/Text/ch02.xhtml#intro""#));
    assert!(prepared.html.contains(r#"src="/epub-res/OEBPS/Images/cover%20art.png""#));
    assert_eq!(prepared.heading_title.as_deref(), Some("Chapter One"));
    assert!(prepared.plain_text.contains("Chapter One"));
    assert!(prepared.plain_text.contains("Read next or bad."));
  }

  #[test]
  fn expands_self_closing_non_void_xhtml_tags() {
    let raw = r#"<body><div class="spacer"/><p>Visible text</p></body>"#;
    let prepared = prepare_chapter_html(raw, "ch1.xhtml", "/epub-res");
    assert!(prepared.html.contains(r#"<div class="spacer"></div>"#));
    assert!(prepared.html.contains("Visible text"));
  }

  #[test]
  fn decodes_extended_typography_html_entities() {
    let decoded = decode_basic_entities("Rust&rsquo;s &lsquo;ownership&rsquo; &rarr; O(n &times; m) &copy; 2026&trade;");
    assert_eq!(decoded, "Rust’s ‘ownership’ → O(n × m) © 2026™");
  }
}
