//! Extracts EPUB chapter stylesheets (`<link rel="stylesheet">` and `<style>`) and scopes
//! every selector under a container selector (e.g. `.epub-chapter-body.epub-original-css`)
//! so publisher styles render faithfully without leaking into the surrounding application UI.

use super::sanitize::{percent_encode_path, resolve_archive_href};

/// Returns `(resolved_linked_css_paths, inline_style_blocks)` found in a chapter's raw XHTML.
pub fn extract_chapter_css_sources(
  raw_xhtml: &str,
  chapter_href: &str,
) -> (Vec<String>, Vec<String>) {
  let mut linked_paths = Vec::new();
  let mut inline_blocks = Vec::new();

  let lower = raw_xhtml.to_ascii_lowercase();
  let mut cursor = 0;

  while cursor < raw_xhtml.len() {
    let Some(rel_lt) = raw_xhtml[cursor..].find('<') else {
      break;
    };
    let start = cursor + rel_lt;
    if raw_xhtml[start..].starts_with("<!--") {
      if let Some(end) = raw_xhtml[start + 4..].find("-->") {
        cursor = start + 4 + end + 3;
        continue;
      }
      break;
    }

    let Some(rel_gt) = raw_xhtml[start..].find('>') else {
      break;
    };
    let tag_end = start + rel_gt;
    let tag_lower = &lower[start + 1..tag_end];
    let tag_raw = &raw_xhtml[start + 1..tag_end];

    if tag_lower.starts_with("link")
      && tag_lower
        .as_bytes()
        .get(4)
        .is_some_and(|b| b.is_ascii_whitespace())
    {
      if let Some(rel_val) = extract_attr(tag_raw, "rel")
        && rel_val
          .split_whitespace()
          .any(|w| w.eq_ignore_ascii_case("stylesheet"))
        && let Some(href) = extract_attr(tag_raw, "href")
      {
        let trimmed = href.trim();
        if !trimmed.is_empty()
          && !trimmed.starts_with("http://")
          && !trimmed.starts_with("https://")
        {
          let (resolved, _) = resolve_archive_href(chapter_href, trimmed);
          if !linked_paths.contains(&resolved) {
            linked_paths.push(resolved);
          }
        }
      }
      cursor = tag_end + 1;
      continue;
    }

    if tag_lower.starts_with("style")
      && tag_lower
        .as_bytes()
        .get(5)
        .is_none_or(|b| b.is_ascii_whitespace() || *b == b'/')
    {
      if !tag_raw.trim_end().ends_with('/') {
        let content_start = tag_end + 1;
        if let Some(close_rel) = lower[content_start..].find("</style") {
          let block = raw_xhtml[content_start..content_start + close_rel].trim();
          if !block.is_empty() {
            inline_blocks.push(block.to_string());
          }
          if let Some(close_gt) = raw_xhtml[content_start + close_rel..].find('>') {
            cursor = content_start + close_rel + close_gt + 1;
            continue;
          }
        }
      }
      cursor = tag_end + 1;
      continue;
    }

    cursor = tag_end + 1;
  }

  (linked_paths, inline_blocks)
}

/// Scopes an EPUB CSS stylesheet under `scope_selector` and rewrites relative `url(...)` paths.
pub fn scope_css(
  raw_css: &str,
  base_file: &str,
  asset_prefix: &str,
  scope_selector: &str,
) -> String {
  let no_comments = strip_css_comments(raw_css);
  let rewritten_urls = rewrite_css_urls(&no_comments, base_file, asset_prefix);
  scope_css_block(&rewritten_urls, scope_selector)
}

fn scope_css_block(css: &str, scope_selector: &str) -> String {
  let mut out = String::with_capacity(css.len());
  let bytes = css.as_bytes();
  let mut i = 0;

  while i < bytes.len() {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    if i >= bytes.len() {
      break;
    }

    // Find next `{` or `;` outside quotes.
    let prelude_start = i;
    let mut quote: Option<u8> = None;
    let mut found_brace = false;
    while i < bytes.len() {
      let b = bytes[i];
      if let Some(q) = quote {
        if b == b'\\' && i + 1 < bytes.len() {
          i += 2;
          continue;
        }
        if b == q {
          quote = None;
        }
      } else if b == b'"' || b == b'\'' {
        quote = Some(b);
      } else if b == b'{' {
        found_brace = true;
        break;
      } else if b == b';' {
        break;
      }
      i += 1;
    }

    let prelude = css[prelude_start..i].trim();
    if !found_brace {
      // Statement without block (e.g. @charset, @import, @namespace) -> skip safely.
      i = (i + 1).min(bytes.len());
      continue;
    }

    // Consume `{` and match its closing `}`.
    let body_start = i + 1;
    let Some(body_end) = find_matching_brace(css, body_start) else {
      break;
    };
    let body = &css[body_start..body_end];
    i = body_end + 1;

    if prelude.is_empty() {
      continue;
    }

    if prelude.starts_with('@') {
      let lower_prelude = prelude.to_ascii_lowercase();
      if lower_prelude.starts_with("@media") || lower_prelude.starts_with("@supports") {
        let inner = scope_css_block(body, scope_selector);
        if !inner.trim().is_empty() {
          out.push_str(prelude);
          out.push_str(" {\n");
          out.push_str(&inner);
          out.push_str("}\n");
        }
      } else if lower_prelude.starts_with("@font-face")
        || lower_prelude.starts_with("@keyframes")
        || lower_prelude.starts_with("@-webkit-keyframes")
      {
        if !contains_dangerous_css(body) {
          out.push_str(prelude);
          out.push_str(" {");
          out.push_str(body);
          out.push_str("}\n");
        }
      }
      // Drop @page and other print/global at-rules.
      continue;
    }

    if contains_dangerous_css(body) {
      continue;
    }

    let scoped_selectors = scope_selector_list(prelude, scope_selector);
    if !scoped_selectors.is_empty() {
      out.push_str(&scoped_selectors);
      out.push_str(" {");
      out.push_str(body);
      out.push_str("}\n");
    }
  }

  out
}

fn scope_selector_list(prelude: &str, scope_selector: &str) -> String {
  let mut scoped = Vec::new();
  for raw_sel in split_top_level_commas(prelude) {
    let sel = raw_sel.trim();
    if sel.is_empty() {
      continue;
    }
    let rewritten = scope_single_selector(sel, scope_selector);
    if !rewritten.is_empty() {
      scoped.push(rewritten);
    }
  }
  scoped.join(", ")
}

fn scope_single_selector(sel: &str, scope_selector: &str) -> String {
  let lower = sel.to_ascii_lowercase();
  if matches!(lower.as_str(), "html" | "body" | ":root" | "html body" | "html > body") {
    return scope_selector.to_string();
  }
  if let Some(rest) = strip_root_prefix(sel, &lower) {
    let trimmed = rest.trim_start();
    if trimmed.is_empty() {
      return scope_selector.to_string();
    }
    if trimmed.starts_with('.') || trimmed.starts_with('#') || trimmed.starts_with(':') || trimmed.starts_with('[') {
      return format!("{scope_selector}{trimmed}");
    }
    return format!("{scope_selector} {trimmed}");
  }
  format!("{scope_selector} {sel}")
}

fn strip_root_prefix<'a>(sel: &'a str, lower: &str) -> Option<&'a str> {
  for prefix in ["html body", "html > body", "html", "body", ":root"] {
    if let Some(rest_lower) = lower.strip_prefix(prefix) {
      let boundary = rest_lower.as_bytes().first().copied();
      if boundary.is_none_or(|b| matches!(b, b' ' | b'\t' | b'\n' | b'>' | b'+' | b'~' | b'.' | b'#' | b':' | b'[')) {
        return Some(&sel[prefix.len()..]);
      }
    }
  }
  None
}

fn split_top_level_commas(input: &str) -> Vec<&str> {
  let mut parts = Vec::new();
  let bytes = input.as_bytes();
  let mut start = 0;
  let mut depth_paren = 0usize;
  let mut depth_bracket = 0usize;
  let mut quote: Option<u8> = None;
  let mut i = 0;

  while i < bytes.len() {
    let b = bytes[i];
    if let Some(q) = quote {
      if b == b'\\' && i + 1 < bytes.len() {
        i += 2;
        continue;
      }
      if b == q {
        quote = None;
      }
    } else {
      match b {
        b'"' | b'\'' => quote = Some(b),
        b'(' => depth_paren += 1,
        b')' => depth_paren = depth_paren.saturating_sub(1),
        b'[' => depth_bracket += 1,
        b']' => depth_bracket = depth_bracket.saturating_sub(1),
        b',' if depth_paren == 0 && depth_bracket == 0 => {
          parts.push(&input[start..i]);
          start = i + 1;
        }
        _ => {}
      }
    }
    i += 1;
  }
  parts.push(&input[start..]);
  parts
}

fn find_matching_brace(css: &str, start: usize) -> Option<usize> {
  let bytes = css.as_bytes();
  let mut depth = 1usize;
  let mut quote: Option<u8> = None;
  let mut i = start;

  while i < bytes.len() {
    let b = bytes[i];
    if let Some(q) = quote {
      if b == b'\\' && i + 1 < bytes.len() {
        i += 2;
        continue;
      }
      if b == q {
        quote = None;
      }
    } else {
      match b {
        b'"' | b'\'' => quote = Some(b),
        b'{' => depth += 1,
        b'}' => {
          depth -= 1;
          if depth == 0 {
            return Some(i);
          }
        }
        _ => {}
      }
    }
    i += 1;
  }
  None
}

fn strip_css_comments(css: &str) -> String {
  let mut out = String::with_capacity(css.len());
  let mut rest = css;
  while let Some(start) = rest.find("/*") {
    out.push_str(&rest[..start]);
    rest = &rest[start + 2..];
    if let Some(end) = rest.find("*/") {
      rest = &rest[end + 2..];
    } else {
      return out;
    }
  }
  out.push_str(rest);
  out
}

fn rewrite_css_urls(css: &str, base_file: &str, asset_prefix: &str) -> String {
  if !css.contains("url(") && !css.contains("URL(") {
    return css.to_string();
  }
  let mut out = String::with_capacity(css.len());
  let lower = css.to_ascii_lowercase();
  let mut i = 0;

  while i < css.len() {
    let Some(rel) = lower[i..].find("url(") else {
      out.push_str(&css[i..]);
      break;
    };
    let pos = i + rel;
    out.push_str(&css[i..pos]);
    let arg_start = pos + 4;
    let Some(close_rel) = css[arg_start..].find(')') else {
      out.push_str(&css[pos..]);
      break;
    };
    let raw_arg = css[arg_start..arg_start + close_rel].trim();
    let unquoted = raw_arg
      .trim_matches('"')
      .trim_matches('\'')
      .trim();
    let unquoted_lower = unquoted.to_ascii_lowercase();

    if unquoted.is_empty()
      || unquoted_lower.starts_with("javascript:")
      || unquoted_lower.starts_with("vbscript:")
    {
      out.push_str("url()");
    } else if unquoted_lower.starts_with("data:")
      || unquoted_lower.starts_with("http://")
      || unquoted_lower.starts_with("https://")
      || unquoted.starts_with('#')
    {
      out.push_str(&css[pos..arg_start + close_rel + 1]);
    } else {
      let (resolved, _) = resolve_archive_href(base_file, unquoted);
      let prefix = asset_prefix.trim_end_matches('/');
      out.push_str("url(\"");
      out.push_str(prefix);
      out.push('/');
      out.push_str(&percent_encode_path(&resolved));
      out.push_str("\")");
    }
    i = arg_start + close_rel + 1;
  }

  out
}

fn contains_dangerous_css(body: &str) -> bool {
  let lower = body.to_ascii_lowercase();
  lower.contains("javascript:") || lower.contains("expression(") || lower.contains("vbscript:")
}

fn extract_attr<'a>(tag_raw: &'a str, target_name: &str) -> Option<&'a str> {
  let bytes = tag_raw.as_bytes();
  let mut i = 0;
  // Skip tag name
  while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
    i += 1;
  }
  while i < bytes.len() {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
      i += 1;
    }
    let name_start = i;
    while i < bytes.len()
      && !bytes[i].is_ascii_whitespace()
      && bytes[i] != b'='
      && bytes[i] != b'/'
    {
      i += 1;
    }
    let name = &tag_raw[name_start..i];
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
        let val = &tag_raw[val_start..i];
        if i < bytes.len() {
          i += 1;
        }
        val
      } else {
        let val_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
          i += 1;
        }
        &tag_raw[val_start..i]
      }
    } else {
      ""
    };
    if name.eq_ignore_ascii_case(target_name) {
      return Some(value);
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn extracts_linked_and_inline_chapter_css() {
    let html = r#"<html><head>
      <link href="../Styles/book.css" rel="stylesheet" type="text/css"/>
      <style>.tip { border-left: 3px solid #2563eb; }</style>
    </head><body><p>Hi</p></body></html>"#;

    let (links, inline) = extract_chapter_css_sources(html, "OEBPS/Text/ch1.xhtml");
    assert_eq!(links, vec!["OEBPS/Styles/book.css"]);
    assert_eq!(inline.len(), 1);
    assert!(inline[0].contains(".tip"));
  }

  #[test]
  fn scopes_selectors_media_and_rewrites_urls_safely() {
    let raw = r#"
      /* comment */
      @import "evil.css";
      body { font-family: serif; background: url(../Images/paper.png); }
      p.indent, blockquote { text-indent: 2em; }
      @media (min-width: 600px) {
        .callout { padding: 12px; }
      }
      @page { margin: 2cm; }
    "#;

    let scoped = scope_css(
      raw,
      "OEBPS/Styles/book.css",
      "/epub-res",
      ".epub-chapter-body.epub-original-css",
    );

    assert!(!scoped.contains("@import"));
    assert!(!scoped.contains("@page"));
    assert!(scoped.contains(r#"url("/epub-res/OEBPS/Images/paper.png")"#));
    assert!(scoped.contains(".epub-chapter-body.epub-original-css {"));
    assert!(scoped.contains(
      ".epub-chapter-body.epub-original-css p.indent, .epub-chapter-body.epub-original-css blockquote"
    ));
    assert!(scoped.contains("@media (min-width: 600px)"));
    assert!(scoped.contains(".epub-chapter-body.epub-original-css .callout"));
  }
}
