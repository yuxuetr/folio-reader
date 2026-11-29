//! Zero-dependency, annotation-offset-safe syntax highlighter for EPUB `<pre>` code blocks.
//!
//! Preserves exact text characters inside `<code>` so UTF-16 annotation offsets remain
//! completely unaffected, while emitting semantic `.tok-*` spans and a CSS-only
//! `data-lang-label` badge.

use std::fmt::Write;

use super::sanitize::decode_basic_entities;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeLang {
  Rust,
  Python,
  JsTs,
  Go,
  CCpp,
  Sql,
  Json,
  Toml,
  Shell,
  Markup,
  Plain,
}

impl CodeLang {
  pub fn key(self) -> &'static str {
    match self {
      Self::Rust => "rust",
      Self::Python => "python",
      Self::JsTs => "javascript",
      Self::Go => "go",
      Self::CCpp => "cpp",
      Self::Sql => "sql",
      Self::Json => "json",
      Self::Toml => "toml",
      Self::Shell => "shell",
      Self::Markup => "html",
      Self::Plain => "code",
    }
  }

  pub fn label(self) -> &'static str {
    match self {
      Self::Rust => "Rust",
      Self::Python => "Python",
      Self::JsTs => "JS / TS",
      Self::Go => "Go",
      Self::CCpp => "C / C++",
      Self::Sql => "SQL",
      Self::Json => "JSON",
      Self::Toml => "TOML",
      Self::Shell => "Shell",
      Self::Markup => "HTML / XML",
      Self::Plain => "Code",
    }
  }
}

/// Scans sanitized chapter HTML and upgrades `<pre>...</pre>` blocks with syntax highlighting.
pub fn highlight_pre_blocks(html: &str) -> String {
  let lower = html.to_ascii_lowercase();
  if !lower.contains("<pre") {
    return html.to_string();
  }

  let mut out = String::with_capacity(html.len() + 256);
  let mut cursor = 0;

  while cursor < html.len() {
    let Some(rel_open) = lower[cursor..].find("<pre") else {
      out.push_str(&html[cursor..]);
      break;
    };
    let pre_start = cursor + rel_open;
    // Ensure `<pre` is a real tag name (not `<prefix`).
    if lower
      .as_bytes()
      .get(pre_start + 4)
      .is_some_and(|b| !b.is_ascii_whitespace() && *b != b'>' && *b != b'/')
    {
      out.push_str(&html[cursor..pre_start + 4]);
      cursor = pre_start + 4;
      continue;
    }

    out.push_str(&html[cursor..pre_start]);

    let Some(open_gt_rel) = html[pre_start..].find('>') else {
      out.push_str(&html[pre_start..]);
      break;
    };
    let open_end = pre_start + open_gt_rel + 1;
    let open_tag = &html[pre_start..open_end];

    let Some(close_rel) = lower[open_end..].find("</pre>") else {
      out.push_str(&html[pre_start..]);
      break;
    };
    let close_start = open_end + close_rel;
    let inner_html = &html[open_end..close_start];
    cursor = close_start + 6;

    // Preserve `data-epub-block` attribute from the original `<pre>` tag for Area Box anchoring.
    let block_attr = extract_data_epub_block(open_tag);
    let hint_text = format!("{open_tag} {}", extract_leading_code_tag(inner_html));
    let raw_code = strip_tags_and_decode(inner_html);

    if raw_code.trim().is_empty() {
      out.push_str(&html[pre_start..cursor]);
      continue;
    }

    let lang = detect_language(&hint_text, &raw_code);
    let highlighted = highlight_code(&raw_code, lang);

    out.push_str("<pre");
    if let Some(blk) = block_attr {
      let _ = write!(&mut out, r#" data-epub-block="{blk}""#);
    }
    let _ = write!(
      &mut out,
      r#" class="epub-code-block" data-lang="{}" data-lang-label="{}"><code class="epub-code">{highlighted}</code></pre>"#,
      lang.key(),
      lang.label()
    );
  }

  out
}

/// Detects language from explicit class/data-lang hints or lightweight code heuristics.
pub fn detect_language(tag_hints: &str, code: &str) -> CodeLang {
  let hints_lower = tag_hints.to_ascii_lowercase();
  for (patterns, lang) in [
    (&["language-rust", "lang-rust", "language-rs", "brush: rust"][..], CodeLang::Rust),
    (&["language-python", "lang-python", "language-py", "brush: py"][..], CodeLang::Python),
    (
      &[
        "language-javascript",
        "language-js",
        "language-typescript",
        "language-ts",
        "lang-js",
        "lang-ts",
      ][..],
      CodeLang::JsTs,
    ),
    (&["language-go", "lang-go", "language-golang"][..], CodeLang::Go),
    (&["language-cpp", "language-c++", "language-c", "lang-cpp"][..], CodeLang::CCpp),
    (&["language-sql", "lang-sql"][..], CodeLang::Sql),
    (&["language-json", "lang-json"][..], CodeLang::Json),
    (&["language-toml", "lang-toml"][..], CodeLang::Toml),
    (&["language-bash", "language-sh", "language-shell", "language-zsh"][..], CodeLang::Shell),
    (&["language-html", "language-xml", "language-svg"][..], CodeLang::Markup),
  ] {
    if patterns.iter().any(|p| hints_lower.contains(p)) {
      return lang;
    }
  }

  let trimmed = code.trim();
  if (trimmed.starts_with('{') || trimmed.starts_with('[')) && trimmed.contains("\":") {
    return CodeLang::Json;
  }
  if trimmed.starts_with('<') && (trimmed.contains("</") || trimmed.contains("/>")) {
    return CodeLang::Markup;
  }
  if trimmed.starts_with("#!/") || trimmed.starts_with("$ ") || trimmed.contains("\n$ ") {
    return CodeLang::Shell;
  }

  let mut scores = [
    (CodeLang::Rust, 0i32),
    (CodeLang::Python, 0),
    (CodeLang::JsTs, 0),
    (CodeLang::Go, 0),
    (CodeLang::CCpp, 0),
    (CodeLang::Sql, 0),
    (CodeLang::Toml, 0),
    (CodeLang::Shell, 0),
  ];

  let rust_markers = [
    "fn ", "let mut ", "impl ", "pub struct ", "pub enum ", "pub fn ", "match ", "println!",
    "vec!", "Result<", "Option<", "#[derive", "&str", "::new", "-> ", "use std::",
  ];
  let py_markers = [
    "def ", "async def ", "elif ", "self.", "import ", "from ", "print(", "None", "True", "False",
    "__init__", "->",
  ];
  let js_markers = [
    "const ", "function ", "=>", "console.log", "export ", "interface ", "async ", "await ",
    "===", "document.",
  ];
  let go_markers = ["func ", "package ", ":=", "fmt.", "chan ", "go ", "defer "];
  let cpp_markers = ["#include", "std::", "int main(", "printf(", "nullptr", "sizeof("];
  let sql_markers = ["SELECT ", "FROM ", "WHERE ", "INSERT INTO", "CREATE TABLE", "GROUP BY"];
  let toml_markers = ["[dependencies]", "[package]", "[workspace]", "version = \""];
  let sh_markers = ["cargo ", "npm ", "git ", "curl ", "export ", "mkdir ", "cd "];

  let count_hits = |markers: &[&str]| -> i32 {
    markers
      .iter()
      .filter(|m| code.contains(**m))
      .count() as i32
  };
  let upper = code.to_ascii_uppercase();

  scores[0].1 = count_hits(&rust_markers) * 2;
  scores[1].1 = count_hits(&py_markers) * 2;
  scores[2].1 = count_hits(&js_markers) * 2;
  scores[3].1 = count_hits(&go_markers) * 2;
  scores[4].1 = count_hits(&cpp_markers) * 2;
  scores[5].1 = sql_markers.iter().filter(|m| upper.contains(*m)).count() as i32 * 2;
  scores[6].1 = count_hits(&toml_markers) * 2;
  scores[7].1 = count_hits(&sh_markers);

  scores
    .into_iter()
    .max_by_key(|(_, score)| *score)
    .filter(|(_, score)| *score >= 2)
    .map_or(CodeLang::Plain, |(lang, _)| lang)
}

/// Tokenizes `code` into HTML `<span>` segments while keeping every single character intact.
pub fn highlight_code(code: &str, lang: CodeLang) -> String {
  if lang == CodeLang::Markup {
    return highlight_markup(code);
  }

  let bytes = code.as_bytes();
  let mut out = String::with_capacity(code.len() + code.len() / 2);
  let mut i = 0;

  let has_hash_comment = matches!(lang, CodeLang::Python | CodeLang::Shell | CodeLang::Toml);
  let has_slash_comment = matches!(
    lang,
    CodeLang::Rust | CodeLang::JsTs | CodeLang::Go | CodeLang::CCpp | CodeLang::Plain
  );
  let has_dash_comment = lang == CodeLang::Sql;

  while i < bytes.len() {
    let b = bytes[i];

    // Line comments: `//`, `#`, `--`
    if (has_slash_comment && b == b'/' && bytes.get(i + 1) == Some(&b'/'))
      || (has_dash_comment && b == b'-' && bytes.get(i + 1) == Some(&b'-'))
      || (has_hash_comment && b == b'#')
    {
      let start = i;
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      push_span(&mut out, "tok-cm", &code[start..i]);
      continue;
    }

    // Block comments: `/* ... */`
    if has_slash_comment && b == b'/' && bytes.get(i + 1) == Some(&b'*') {
      let start = i;
      i += 2;
      while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
        i += 1;
      }
      i = (i + 2).min(bytes.len());
      push_span(&mut out, "tok-cm", &code[start..i]);
      continue;
    }

    // Rust attributes `#[...]` / `#![...]` or C/C++ preprocessor `#include ...`
    if b == b'#' && matches!(lang, CodeLang::Rust | CodeLang::CCpp) {
      let start = i;
      if lang == CodeLang::Rust
        && (bytes.get(i + 1) == Some(&b'[')
          || (bytes.get(i + 1) == Some(&b'!') && bytes.get(i + 2) == Some(&b'[')))
      {
        let mut depth = 0usize;
        while i < bytes.len() {
          if bytes[i] == b'[' {
            depth += 1;
          } else if bytes[i] == b']' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
              i += 1;
              break;
            }
          }
          i += 1;
        }
        push_span(&mut out, "tok-mac", &code[start..i]);
        continue;
      }
      if lang == CodeLang::CCpp {
        while i < bytes.len() && bytes[i] != b'\n' {
          i += 1;
        }
        push_span(&mut out, "tok-mac", &code[start..i]);
        continue;
      }
    }

    // Python decorators `@foo`
    if b == b'@' && lang == CodeLang::Python {
      let start = i;
      i += 1;
      while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
      {
        i += 1;
      }
      push_span(&mut out, "tok-mac", &code[start..i]);
      continue;
    }

    // TOML section headers `[dependencies]`
    if b == b'[' && lang == CodeLang::Toml && (i == 0 || bytes[i - 1] == b'\n') {
      let start = i;
      while i < bytes.len() && bytes[i] != b']' && bytes[i] != b'\n' {
        i += 1;
      }
      if i < bytes.len() && bytes[i] == b']' {
        i += 1;
      }
      push_span(&mut out, "tok-ty", &code[start..i]);
      continue;
    }

    // Strings: `"..."`, `'...'`, `` `...` ``
    if b == b'"' || b == b'`' || (b == b'\'' && !is_rust_lifetime(code, i, lang)) {
      let start = i;
      let quote = b;
      // Triple-quoted Python strings
      if lang == CodeLang::Python && bytes.get(i + 1) == Some(&quote) && bytes.get(i + 2) == Some(&quote)
      {
        i += 3;
        while i + 2 < bytes.len()
          && !(bytes[i] == quote && bytes[i + 1] == quote && bytes[i + 2] == quote)
        {
          i += 1;
        }
        i = (i + 3).min(bytes.len());
      } else {
        i += 1;
        while i < bytes.len() {
          if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
          }
          if bytes[i] == quote {
            i += 1;
            break;
          }
          if bytes[i] == b'\n' && quote != b'`' {
            break;
          }
          i += 1;
        }
      }
      // Distinguish JSON keys (`"key":`) from string values.
      let token = &code[start..i];
      let cls = if lang == CodeLang::Json && next_non_ws(bytes, i) == Some(b':') {
        "tok-key"
      } else {
        "tok-str"
      };
      push_span(&mut out, cls, token);
      continue;
    }

    // Rust lifetimes `'a` / `'static`
    if b == b'\'' && lang == CodeLang::Rust && is_rust_lifetime(code, i, lang) {
      let start = i;
      i += 1;
      while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
      }
      push_span(&mut out, "tok-mac", &code[start..i]);
      continue;
    }

    // Numbers
    if b.is_ascii_digit()
      && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
    {
      let start = i;
      i += 1;
      while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
      {
        i += 1;
      }
      push_span(&mut out, "tok-num", &code[start..i]);
      continue;
    }

    // Identifiers, keywords, types, macros, function calls
    if b.is_ascii_alphabetic() || b == b'_' {
      let start = i;
      i += 1;
      while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
      }
      // Rust macro invocation `println!`
      if lang == CodeLang::Rust && bytes.get(i) == Some(&b'!') {
        i += 1;
        push_span(&mut out, "tok-mac", &code[start..i]);
        continue;
      }

      let word = &code[start..i];
      let cls = classify_word(word, lang, next_non_ws(bytes, i));
      if let Some(c) = cls {
        push_span(&mut out, c, word);
      } else {
        push_escaped(&mut out, word);
      }
      continue;
    }

    // Copy any other UTF-8 character verbatim with HTML escaping.
    let ch = code[i..].chars().next().unwrap_or(' ');
    let ch_len = ch.len_utf8();
    push_escaped(&mut out, &code[i..i + ch_len]);
    i += ch_len;
  }

  out
}

fn highlight_markup(code: &str) -> String {
  let mut out = String::with_capacity(code.len() + code.len() / 2);
  let bytes = code.as_bytes();
  let mut i = 0;

  while i < bytes.len() {
    if code[i..].starts_with("<!--") {
      let start = i;
      let end = code[i + 4..]
        .find("-->")
        .map_or(bytes.len(), |rel| i + 4 + rel + 3);
      push_span(&mut out, "tok-cm", &code[start..end]);
      i = end;
      continue;
    }
    if bytes[i] == b'<' {
      let start = i;
      if let Some(rel_end) = code[i..].find('>') {
        let end = i + rel_end + 1;
        push_span(&mut out, "tok-kw", &code[start..end]);
        i = end;
        continue;
      }
    }
    let ch = code[i..].chars().next().unwrap_or(' ');
    let ch_len = ch.len_utf8();
    push_escaped(&mut out, &code[i..i + ch_len]);
    i += ch_len;
  }
  out
}

fn is_rust_lifetime(code: &str, quote_pos: usize, lang: CodeLang) -> bool {
  if lang != CodeLang::Rust {
    return false;
  }
  let rest = &code[quote_pos + 1..];
  let mut chars = rest.chars();
  let Some(first) = chars.next() else {
    return false;
  };
  if !(first.is_ascii_alphabetic() || first == '_') {
    return false;
  }
  // If closed immediately by `'`, it's a char literal like `'a'`, not a lifetime.
  chars.next() != Some('\'')
}

fn next_non_ws(bytes: &[u8], mut i: usize) -> Option<u8> {
  while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
    i += 1;
  }
  bytes.get(i).copied()
}

fn classify_word(word: &str, lang: CodeLang, next_byte: Option<u8>) -> Option<&'static str> {
  if lang == CodeLang::Toml && next_byte == Some(b'=') {
    return Some("tok-key");
  }

  let is_lit = match lang {
    CodeLang::Rust => matches!(word, "true" | "false" | "Some" | "None" | "Ok" | "Err"),
    CodeLang::Python => matches!(word, "True" | "False" | "None"),
    CodeLang::JsTs => matches!(word, "true" | "false" | "null" | "undefined" | "NaN"),
    CodeLang::Go => matches!(word, "true" | "false" | "nil" | "iota"),
    CodeLang::CCpp => matches!(word, "true" | "false" | "NULL" | "nullptr"),
    CodeLang::Json | CodeLang::Toml => matches!(word, "true" | "false" | "null"),
    CodeLang::Sql => word.eq_ignore_ascii_case("NULL")
      || word.eq_ignore_ascii_case("TRUE")
      || word.eq_ignore_ascii_case("FALSE"),
    _ => matches!(word, "true" | "false" | "null" | "None"),
  };
  if is_lit {
    return Some("tok-lit");
  }

  let is_kw = match lang {
    CodeLang::Rust => matches!(
      word,
      "as" | "async" | "await" | "break" | "const" | "continue" | "crate" | "dyn" | "else"
        | "enum" | "extern" | "fn" | "for" | "if" | "impl" | "in" | "let" | "loop" | "match"
        | "mod" | "move" | "mut" | "pub" | "ref" | "return" | "self" | "Self" | "static"
        | "struct" | "super" | "trait" | "type" | "unsafe" | "use" | "where" | "while"
    ),
    CodeLang::Python => matches!(
      word,
      "and" | "as" | "assert" | "async" | "await" | "break" | "class" | "continue" | "def"
        | "del" | "elif" | "else" | "except" | "finally" | "for" | "from" | "global" | "if"
        | "import" | "in" | "is" | "lambda" | "nonlocal" | "not" | "or" | "pass" | "raise"
        | "return" | "try" | "while" | "with" | "yield"
    ),
    CodeLang::JsTs => matches!(
      word,
      "async" | "await" | "break" | "case" | "catch" | "class" | "const" | "continue"
        | "default" | "delete" | "do" | "else" | "enum" | "export" | "extends" | "finally"
        | "for" | "from" | "function" | "if" | "implements" | "import" | "in" | "instanceof"
        | "interface" | "let" | "new" | "of" | "private" | "protected" | "public" | "readonly"
        | "return" | "static" | "super" | "switch" | "this" | "throw" | "try" | "type"
        | "typeof" | "var" | "void" | "while" | "yield"
    ),
    CodeLang::Go => matches!(
      word,
      "break" | "case" | "chan" | "const" | "continue" | "default" | "defer" | "else"
        | "fallthrough" | "for" | "func" | "go" | "goto" | "if" | "import" | "interface"
        | "map" | "package" | "range" | "return" | "select" | "struct" | "switch" | "type"
        | "var"
    ),
    CodeLang::CCpp => matches!(
      word,
      "auto" | "break" | "case" | "catch" | "class" | "const" | "constexpr" | "continue"
        | "default" | "delete" | "do" | "else" | "enum" | "extern" | "for" | "if" | "inline"
        | "namespace" | "new" | "operator" | "private" | "protected" | "public" | "return"
        | "sizeof" | "static" | "struct" | "switch" | "template" | "this" | "throw" | "try"
        | "typedef" | "typename" | "using" | "virtual" | "void" | "volatile" | "while"
    ),
    CodeLang::Sql => {
      let up = word.to_ascii_uppercase();
      matches!(
        up.as_str(),
        "SELECT" | "FROM" | "WHERE" | "INSERT" | "INTO" | "VALUES" | "UPDATE" | "SET" | "DELETE"
          | "CREATE" | "TABLE" | "INDEX" | "DROP" | "ALTER" | "JOIN" | "LEFT" | "RIGHT" | "INNER"
          | "OUTER" | "ON" | "AS" | "AND" | "OR" | "NOT" | "IN" | "IS" | "ORDER" | "BY" | "GROUP"
          | "HAVING" | "LIMIT" | "OFFSET" | "DISTINCT" | "UNION" | "CASE" | "WHEN" | "THEN"
          | "ELSE" | "END" | "PRIMARY" | "KEY"
      )
    }
    CodeLang::Shell => matches!(
      word,
      "if" | "then" | "else" | "elif" | "fi" | "for" | "in" | "do" | "done" | "while" | "case"
        | "esac" | "export" | "local" | "return" | "cargo" | "git" | "npm" | "dx" | "dxui"
        | "curl" | "cd" | "env"
    ),
    _ => false,
  };
  if is_kw {
    return Some("tok-kw");
  }

  let is_type = match lang {
    CodeLang::Rust => matches!(
      word,
      "bool" | "char" | "str" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16"
        | "i32" | "i64" | "i128" | "isize" | "f32" | "f64" | "String" | "Vec" | "Box" | "Rc"
        | "Arc" | "Option" | "Result" | "HashMap" | "BTreeMap" | "Path" | "PathBuf"
    ),
    CodeLang::Python => matches!(
      word,
      "int" | "float" | "str" | "bool" | "list" | "dict" | "set" | "tuple" | "bytes" | "Any"
        | "Optional" | "List" | "Dict"
    ),
    CodeLang::JsTs => matches!(
      word,
      "string" | "number" | "boolean" | "any" | "unknown" | "never" | "Promise" | "Array"
        | "Record" | "Map" | "Set" | "Object"
    ),
    CodeLang::Go => matches!(
      word,
      "bool" | "byte" | "error" | "float32" | "float64" | "int" | "int32" | "int64" | "rune"
        | "string" | "uint" | "uint32" | "uint64" | "any"
    ),
    CodeLang::CCpp => matches!(
      word,
      "bool" | "char" | "short" | "int" | "long" | "float" | "double" | "unsigned" | "signed"
        | "size_t" | "uint32_t" | "int64_t" | "string" | "vector"
    ),
    _ => false,
  };
  if is_type {
    return Some("tok-ty");
  }

  if next_byte == Some(b'(') {
    return Some("tok-fn");
  }

  // PascalCase type heuristic for Rust/Go/TS/Python/C++
  if matches!(
    lang,
    CodeLang::Rust | CodeLang::JsTs | CodeLang::Go | CodeLang::Python | CodeLang::CCpp
  ) && word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
    && word.chars().any(|c| c.is_ascii_lowercase())
  {
    return Some("tok-ty");
  }

  None
}

fn push_span(out: &mut String, cls: &str, text: &str) {
  let _ = write!(out, r#"<span class="{cls}">"#);
  push_escaped(out, text);
  out.push_str("</span>");
}

fn push_escaped(out: &mut String, text: &str) {
  for ch in text.chars() {
    match ch {
      '&' => out.push_str("&amp;"),
      '<' => out.push_str("&lt;"),
      '>' => out.push_str("&gt;"),
      other => out.push(other),
    }
  }
}

fn extract_data_epub_block(open_tag: &str) -> Option<&str> {
  let marker = r#"data-epub-block=""#;
  let start = open_tag.find(marker)? + marker.len();
  let end = open_tag[start..].find('"')?;
  Some(&open_tag[start..start + end])
}

fn extract_leading_code_tag(inner_html: &str) -> &str {
  let trimmed = inner_html.trim_start();
  let lower = trimmed.to_ascii_lowercase();
  if lower.starts_with("<code")
    && let Some(gt) = trimmed.find('>')
  {
    return &trimmed[..=gt];
  }
  ""
}

fn strip_tags_and_decode(input: &str) -> String {
  let mut plain = String::with_capacity(input.len());
  let bytes = input.as_bytes();
  let mut i = 0;

  while i < bytes.len() {
    if bytes[i] == b'<' {
      if let Some(gt) = input[i..].find('>') {
        let tag = &input[i + 1..i + gt];
        if tag.trim().eq_ignore_ascii_case("br") || tag.trim().eq_ignore_ascii_case("br/") {
          plain.push('\n');
        }
        i += gt + 1;
        continue;
      }
      break;
    }
    let next_lt = input[i..].find('<').map_or(bytes.len(), |rel| i + rel);
    plain.push_str(&decode_basic_entities(&input[i..next_lt]));
    i = next_lt;
  }

  plain
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn detects_and_highlights_rust_code_without_mutating_text() {
    let html = r#"<pre data-epub-block="3"><code>fn main() {
  let mut count: usize = 42;
  println!("hello {}", count); // greet
}</code></pre>"#;

    let highlighted = highlight_pre_blocks(html);
    assert!(highlighted.contains(r#"data-epub-block="3""#), "{highlighted}");
    assert!(highlighted.contains(r#"data-lang="rust""#), "{highlighted}");
    assert!(highlighted.contains(r#"data-lang-label="Rust""#), "{highlighted}");
    assert!(highlighted.contains(r#"<span class="tok-kw">fn</span>"#));
    assert!(highlighted.contains(r#"<span class="tok-fn">main</span>"#));
    assert!(highlighted.contains(r#"<span class="tok-ty">usize</span>"#));
    assert!(highlighted.contains(r#"<span class="tok-num">42</span>"#));
    assert!(highlighted.contains(r#"<span class="tok-mac">println!</span>"#));
    assert!(highlighted.contains(r#"<span class="tok-str">"hello {}"</span>"#));
    assert!(highlighted.contains(r#"<span class="tok-cm">// greet</span>"#));

    // Exact text preservation guarantees zero annotation offset drift.
    let stripped = strip_tags_and_decode(&highlighted);
    assert_eq!(
      stripped,
      "fn main() {\n  let mut count: usize = 42;\n  println!(\"hello {}\", count); // greet\n}"
    );
  }

  #[test]
  fn detects_python_and_preserves_explicit_class_hints() {
    let py = r#"<pre><code class="language-python">def greet(name: str) -> None:
  # say hi
  print(f"Hi {name}")</code></pre>"#;
    let out = highlight_pre_blocks(py);
    assert!(out.contains(r#"data-lang="python""#));
    assert!(out.contains(r#"<span class="tok-kw">def</span>"#));
    assert!(out.contains(r#"<span class="tok-lit">None</span>"#));
    assert!(out.contains(r#"<span class="tok-cm"># say hi</span>"#));
  }
}
