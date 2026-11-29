//! Reader typography, rendering mode, syntax highlighting, and directory preferences
//! with atomic JSON persistence under `~/.local/share/epub-reader/preferences.json`.

use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReaderTheme {
  #[default]
  Light,
  Sepia,
  Dark,
}

impl ReaderTheme {
  pub fn root_class(self) -> &'static str {
    match self {
      Self::Light => "theme-light",
      Self::Sepia => "theme-sepia",
      Self::Dark => "dark theme-dark",
    }
  }

  pub fn label_zh(self) -> &'static str {
    match self {
      Self::Light => "明亮",
      Self::Sepia => "护眼纸",
      Self::Dark => "暗黑",
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RenderMode {
  /// Clean reader-owned typography ignoring publisher stylesheets.
  #[default]
  Reflowed,
  /// Keeps publisher chapter stylesheets scoped inside `.epub-chapter-body.epub-original-css`.
  OriginalCss,
}

impl RenderMode {
  pub fn label_zh(self) -> &'static str {
    match self {
      Self::Reflowed => "精排模式",
      Self::OriginalCss => "原书样式",
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReaderFont {
  #[default]
  Serif,
  Sans,
  Kai,
  Mono,
}

impl ReaderFont {
  pub const ALL: [Self; 4] = [Self::Serif, Self::Sans, Self::Kai, Self::Mono];

  pub fn label_zh(self) -> &'static str {
    match self {
      Self::Serif => "宋体 / Serif",
      Self::Sans => "苹方 / Sans",
      Self::Kai => "楷体 / Kai",
      Self::Mono => "等宽 / Mono",
    }
  }

  pub fn css_value(self) -> &'static str {
    match self {
      Self::Serif => r#""Songti SC", "Noto Serif CJK SC", "Iowan Old Style", Georgia, serif"#,
      Self::Sans => r#"-apple-system, BlinkMacSystemFont, "PingFang SC", "Helvetica Neue", sans-serif"#,
      Self::Kai => r#""Kaiti SC", "STKaiti", "LXGW WenKai", "Iowan Old Style", serif"#,
      Self::Mono => r#"ui-monospace, "SF Mono", "JetBrains Mono", Menlo, monospace"#,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CodeFont {
  #[default]
  SfMono,
  Monaco,
  Menlo,
  JetBrainsMono,
  FiraCode,
  Custom,
}

impl CodeFont {
  pub const ALL: [Self; 6] = [
    Self::SfMono,
    Self::Monaco,
    Self::Menlo,
    Self::JetBrainsMono,
    Self::FiraCode,
    Self::Custom,
  ];

  pub fn label_zh(self) -> &'static str {
    match self {
      Self::SfMono => "SF Mono",
      Self::Monaco => "Monaco",
      Self::Menlo => "Menlo",
      Self::JetBrainsMono => "JetBrains Mono",
      Self::FiraCode => "Fira Code",
      Self::Custom => "自定义…",
    }
  }

  pub fn css_value(self) -> &'static str {
    match self {
      Self::SfMono => r#"ui-monospace, "SF Mono", Menlo, Monaco, monospace"#,
      Self::Monaco => r#"Monaco, "Monaco", Menlo, ui-monospace, monospace"#,
      Self::Menlo => r#"Menlo, "Menlo", Monaco, ui-monospace, monospace"#,
      Self::JetBrainsMono => r#""JetBrains Mono", "JetBrainsMono Nerd Font", Monaco, ui-monospace, monospace"#,
      Self::FiraCode => r#""Fira Code", "FiraCode Nerd Font", Monaco, ui-monospace, monospace"#,
      Self::Custom => r#"ui-monospace, "SF Mono", Menlo, Monaco, monospace"#,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReaderTextAlign {
  #[default]
  Justify,
  Left,
}

impl ReaderTextAlign {
  pub fn css_value(self) -> &'static str {
    match self {
      Self::Justify => "justify",
      Self::Left => "left",
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentBook {
  pub title: String,
  pub authors: String,
  pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReaderPrefs {
  pub theme: ReaderTheme,
  pub render_mode: RenderMode,
  pub code_highlight: bool,
  pub code_font: CodeFont,
  pub custom_code_font: String,
  pub font_family: ReaderFont,
  pub font_size_px: f64,
  pub line_height: f64,
  pub max_width_px: f64,
  pub paragraph_spacing_em: f64,
  pub text_indent_em: f64,
  pub letter_spacing_em: f64,
  pub text_align: ReaderTextAlign,
  pub custom_css: String,
  pub last_open_dir: Option<String>,
  pub last_book_path: Option<String>,
  pub recent_books: Vec<RecentBook>,
  pub show_toc: bool,
  pub show_inspector: bool,
  pub left_panel_size: f64,
  pub right_panel_size: f64,
}

impl Default for ReaderPrefs {
  fn default() -> Self {
    Self {
      theme: ReaderTheme::Light,
      render_mode: RenderMode::Reflowed,
      code_highlight: true,
      code_font: CodeFont::SfMono,
      custom_code_font: String::new(),
      font_family: ReaderFont::Serif,
      font_size_px: 18.0,
      line_height: 1.75,
      max_width_px: 740.0,
      paragraph_spacing_em: 1.05,
      text_indent_em: 0.0,
      letter_spacing_em: 0.0,
      text_align: ReaderTextAlign::Justify,
      custom_css: String::new(),
      last_open_dir: None,
      last_book_path: None,
      recent_books: Vec::new(),
      show_toc: true,
      show_inspector: true,
      left_panel_size: 20.0,
      right_panel_size: 25.0,
    }
  }
}

impl ReaderPrefs {
  /// Returns the effective CSS `font-family` stack for code blocks and inline code.
  pub fn code_font_css(&self) -> String {
    if self.code_font == CodeFont::Custom {
      let cleaned: String = self
        .custom_code_font
        .chars()
        .filter(|c| !matches!(c, '"' | '\'' | ';' | '{' | '}' | '\n' | '\r' | '\\'))
        .collect();
      let trimmed = cleaned.trim();
      if !trimmed.is_empty() {
        return format!(r#""{trimmed}", {trimmed}, ui-monospace, Menlo, Monaco, monospace"#);
      }
    }
    self.code_font.css_value().to_string()
  }

  /// Returns the preferred starting directory for the native EPUB file picker.
  pub fn preferred_open_dir(&self) -> Option<PathBuf> {
    if let Some(ref dir) = self.last_open_dir {
      let path = PathBuf::from(dir);
      if path.is_dir() {
        return Some(path);
      }
    }
    let home = env::var_os("HOME").map(PathBuf::from)?;
    let ebooks = home.join("ebooks");
    if ebooks.is_dir() {
      return Some(ebooks);
    }
    Some(home)
  }

  /// Records a recently opened local EPUB at the front of the list (max 10 entries).
  pub fn record_recent_book(&mut self, title: String, authors: String, path: String) {
    self.last_book_path = Some(path.clone());
    self.recent_books.retain(|b| b.path != path);
    self.recent_books.insert(
      0,
      RecentBook {
        title,
        authors,
        path,
      },
    );
    self.recent_books.truncate(10);
  }

  /// Resets typography & render preferences while keeping directory, recent history, and panel layout.
  pub fn reset_typography(&mut self) {
    let saved_dir = self.last_open_dir.clone();
    let saved_last = self.last_book_path.clone();
    let saved_recent = self.recent_books.clone();
    let saved_toc = self.show_toc;
    let saved_inspector = self.show_inspector;
    let saved_left = self.left_panel_size;
    let saved_right = self.right_panel_size;
    *self = Self {
      last_open_dir: saved_dir,
      last_book_path: saved_last,
      recent_books: saved_recent,
      show_toc: saved_toc,
      show_inspector: saved_inspector,
      left_panel_size: saved_left,
      right_panel_size: saved_right,
      ..Self::default()
    };
  }
}

#[derive(Debug, Clone)]
pub struct PrefsStore {
  path: PathBuf,
}

impl PrefsStore {
  pub fn default_location() -> Self {
    let path = env::var_os("HOME")
      .map(PathBuf::from)
      .unwrap_or_else(|| PathBuf::from("."))
      .join(".local")
      .join("share")
      .join("folio-reader")
      .join("preferences.json");
    Self { path }
  }

  #[cfg(test)]
  pub fn with_path(path: PathBuf) -> Self {
    Self { path }
  }

  pub fn load(&self) -> ReaderPrefs {
    let effective = if self.path.exists() {
      self.path.clone()
    } else {
      let legacy = env::var_os("HOME")
        .map(PathBuf::from)
        .map(|h| {
          h.join(".local")
            .join("share")
            .join("epub-reader")
            .join("preferences.json")
        });
      match legacy {
        Some(p) if p.exists() => p,
        _ => return ReaderPrefs::default(),
      }
    };
    let Ok(raw) = fs::read_to_string(&effective) else {
      return ReaderPrefs::default();
    };
    serde_json::from_str::<ReaderPrefs>(&raw).unwrap_or_default()
  }

  pub fn save(&self, prefs: &ReaderPrefs) -> io::Result<()> {
    if let Some(parent) = self.path.parent()
      && !parent.as_os_str().is_empty()
    {
      fs::create_dir_all(parent)?;
    }
    let tmp = self.path.with_extension("json.tmp");
    let serialized = serde_json::to_string_pretty(prefs)
      .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    fs::write(&tmp, serialized)?;
    fs::rename(&tmp, &self.path)?;
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn prefs_store_roundtrips_typography_and_render_mode() {
    let path = env::temp_dir().join(format!("epub-reader-prefs-test-{}.json", std::process::id()));
    let _ = fs::remove_file(&path);
    let store = PrefsStore::with_path(path.clone());

    let prefs = ReaderPrefs {
      theme: ReaderTheme::Sepia,
      render_mode: RenderMode::OriginalCss,
      code_highlight: false,
      code_font: CodeFont::Monaco,
      custom_code_font: "Maple Mono".to_string(),
      text_indent_em: 2.0,
      paragraph_spacing_em: 1.4,
      letter_spacing_em: 0.04,
      custom_css: "p { line-height: 2; }".to_string(),
      last_open_dir: Some("/tmp".to_string()),
      ..ReaderPrefs::default()
    };

    store.save(&prefs).expect("prefs save should succeed");
    let loaded = store.load();
    assert_eq!(loaded, prefs);

    let _ = fs::remove_file(&path);
  }

  #[test]
  fn code_font_css_supports_monaco_and_sanitizes_custom_names() {
    let monaco = ReaderPrefs {
      code_font: CodeFont::Monaco,
      ..ReaderPrefs::default()
    };
    assert!(monaco.code_font_css().starts_with("Monaco,"));

    let custom = ReaderPrefs {
      code_font: CodeFont::Custom,
      custom_code_font: r#" "Monaco"; color: red; "#.to_string(),
      ..ReaderPrefs::default()
    };
    let css = custom.code_font_css();
    assert!(css.starts_with(r#""Monaco color: red""#), "{css}");
    assert!(!css.contains(';'));

    let blank_custom = ReaderPrefs {
      code_font: CodeFont::Custom,
      custom_code_font: "   ".to_string(),
      ..ReaderPrefs::default()
    };
    assert_eq!(blank_custom.code_font_css(), CodeFont::SfMono.css_value());
  }

  #[test]
  fn recent_books_deduplicates_and_caps_at_ten() {
    let mut prefs = ReaderPrefs::default();
    for i in 0..12 {
      prefs.record_recent_book(format!("Book {i}"), "Author".to_string(), format!("/books/{i}.epub"));
    }
    assert_eq!(prefs.recent_books.len(), 10);
    assert_eq!(prefs.recent_books[0].title, "Book 11");
    assert_eq!(prefs.last_book_path.as_deref(), Some("/books/11.epub"));

    // Re-opening an older book moves it to the top without duplicating.
    prefs.record_recent_book("Book 5".to_string(), "Author".to_string(), "/books/5.epub".to_string());
    assert_eq!(prefs.recent_books.len(), 10);
    assert_eq!(prefs.recent_books[0].title, "Book 5");
  }
}
