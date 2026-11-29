//! Mac Preview 5-color highlight palette definitions and visual metadata.

use serde::{Deserialize, Serialize};

/// The 5 classic macOS Preview highlight colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HighlightColor {
  #[default]
  Yellow,
  Green,
  Blue,
  Pink,
  Purple,
}

impl HighlightColor {
  pub const ALL: [Self; 5] = [
    Self::Yellow,
    Self::Green,
    Self::Blue,
    Self::Pink,
    Self::Purple,
  ];

  pub fn as_key(self) -> &'static str {
    match self {
      Self::Yellow => "yellow",
      Self::Green => "green",
      Self::Blue => "blue",
      Self::Pink => "pink",
      Self::Purple => "purple",
    }
  }

  pub fn from_key(key: &str) -> Option<Self> {
    match key {
      "yellow" => Some(Self::Yellow),
      "green" => Some(Self::Green),
      "blue" => Some(Self::Blue),
      "pink" => Some(Self::Pink),
      "purple" => Some(Self::Purple),
      _ => None,
    }
  }

  pub fn label_zh(self) -> &'static str {
    match self {
      Self::Yellow => "黄",
      Self::Green => "绿",
      Self::Blue => "蓝",
      Self::Pink => "粉",
      Self::Purple => "紫",
    }
  }

  pub fn label_full(self) -> &'static str {
    match self {
      Self::Yellow => "黄色 · Yellow",
      Self::Green => "绿色 · Green",
      Self::Blue => "蓝色 · Blue",
      Self::Pink => "粉色 · Pink",
      Self::Purple => "紫色 · Purple",
    }
  }

  /// Static swatch circle class matching Mac Preview's 5 highlighter dots.
  pub fn swatch_bg_class(self) -> &'static str {
    match self {
      Self::Yellow => "bg-[#f8d84a] border-[#d6a915]",
      Self::Green => "bg-[#8be07b] border-[#42ab38]",
      Self::Blue => "bg-[#7ec2ff] border-[#2d88e8]",
      Self::Pink => "bg-[#ff9bc4] border-[#de4c8a]",
      Self::Purple => "bg-[#cea0ff] border-[#9652df]",
    }
  }

  /// Static left-accent border class for annotation inspector cards.
  pub fn card_border_class(self) -> &'static str {
    match self {
      Self::Yellow => "border-l-[#e0b018]",
      Self::Green => "border-l-[#42ab38]",
      Self::Blue => "border-l-[#2d88e8]",
      Self::Pink => "border-l-[#de4c8a]",
      Self::Purple => "border-l-[#9652df]",
    }
  }
}
