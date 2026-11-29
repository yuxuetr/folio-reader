//! Typography, Render Mode, Code Syntax Highlighting & Custom CSS Popover.
//! Uses RFC 0083 `Slider::on_value_commit` so continuous drags update smoothly in memory
//! and persist atomically to disk on pointer release.

use dioxus::prelude::*;

use crate::components::ui::button::{Button, ButtonSize, ButtonVariant, button_class};
use crate::components::ui::input::{Input, InputSize};
use crate::components::ui::label::Label;
use crate::components::ui::native_select::{NativeSelect, NativeSelectOption, NativeSelectSize};
use crate::components::ui::overlay::{OverlayAlign, OverlaySide};
use crate::components::ui::popover::{Popover, PopoverContent, PopoverTrigger};
use crate::components::ui::scroll_area::{ScrollArea, ScrollAreaViewport};
use crate::components::ui::separator::Separator;
use crate::components::ui::slider::Slider;
use crate::components::ui::textarea::{Textarea, TextareaSize};
use crate::components::ui::utils::UiDensity;
use crate::prefs::{CodeFont, ReaderFont, ReaderTextAlign, ReaderTheme, RenderMode};
use crate::state::use_reader_state;

#[component]
pub fn TypographyPopover() -> Element {
  let state = use_reader_state();
  let prefs = state.prefs.read().clone();
  let mut show_custom_css = use_signal(|| !prefs.custom_css.trim().is_empty());

  rsx! {
    Popover {
      PopoverTrigger {
        class: button_class(ButtonVariant::Outline, ButtonSize::Xs, UiDensity::Compact, "gap-1"),
        "Aa 排版"
      }
      PopoverContent {
        side: OverlaySide::Bottom,
        align: OverlayAlign::End,
        side_offset: 6,
        class: "w-80 p-0 shadow-lg",
        ScrollArea { class: "max-h-[78vh]",
          ScrollAreaViewport { class: "p-4",
            div { class: "flex flex-col gap-3.5",
              // Render Mode: Reflowed vs Original Scoped EPUB CSS
              div { class: "flex flex-col gap-1.5",
                div { class: "flex items-center justify-between",
                  Label { class: "text-xs text-muted-foreground", "渲染模式" }
                  span { class: "text-[11px] text-muted-foreground",
                    if prefs.render_mode == RenderMode::OriginalCss {
                      "保留原书样式"
                    } else {
                      "统一精排"
                    }
                  }
                }
                div { class: "grid grid-cols-2 gap-1.5",
                  for mode in [RenderMode::Reflowed, RenderMode::OriginalCss] {
                    Button {
                      size: ButtonSize::Xs,
                      variant: if prefs.render_mode == mode {
                        ButtonVariant::Primary
                      } else {
                        ButtonVariant::Outline
                      },
                      onclick: move |_| state.update_prefs(|p| p.render_mode = mode),
                      "{mode.label_zh()}"
                    }
                  }
                }
              }

              // Theme switcher
              div { class: "flex flex-col gap-1.5",
                Label { class: "text-xs text-muted-foreground", "阅读主题" }
                div { class: "grid grid-cols-3 gap-1.5",
                  for theme in [ReaderTheme::Light, ReaderTheme::Sepia, ReaderTheme::Dark] {
                    Button {
                      size: ButtonSize::Xs,
                      variant: if prefs.theme == theme {
                        ButtonVariant::Primary
                      } else {
                        ButtonVariant::Outline
                      },
                      onclick: move |_| state.update_prefs(|p| p.theme = theme),
                      "{theme.label_zh()}"
                    }
                  }
                }
              }

              // Code block syntax highlighting toggle
              div { class: "flex items-center justify-between",
                Label { class: "text-xs text-muted-foreground", "代码块语法高亮" }
                div { class: "flex items-center gap-1",
                  Button {
                    size: ButtonSize::Xs,
                    variant: if prefs.code_highlight { ButtonVariant::Primary } else { ButtonVariant::Outline },
                    onclick: move |_| state.update_prefs(|p| p.code_highlight = true),
                    "开启"
                  }
                  Button {
                    size: ButtonSize::Xs,
                    variant: if !prefs.code_highlight { ButtonVariant::Primary } else { ButtonVariant::Outline },
                    onclick: move |_| state.update_prefs(|p| p.code_highlight = false),
                    "关闭"
                  }
                }
              }

              Separator {}

              // Font family selector (RFC 0083 NativeSelectSize::Sm)
              div { class: "flex flex-col gap-1.5",
                Label { class: "text-xs text-muted-foreground", "正文字体" }
                NativeSelect {
                  size: NativeSelectSize::Sm,
                  on_value_change: move |val: String| {
                    state.update_prefs(|p| p.font_family = ReaderFont::from_key(&val));
                  },
                  NativeSelectOption {
                    value: "serif",
                    selected: prefs.font_family == ReaderFont::Serif,
                    "宋体 / Serif（经典书籍）"
                  }
                  NativeSelectOption {
                    value: "sans",
                    selected: prefs.font_family == ReaderFont::Sans,
                    "苹方 / Sans（现代清晰）"
                  }
                  NativeSelectOption {
                    value: "kai",
                    selected: prefs.font_family == ReaderFont::Kai,
                    "楷体 / Kai（温润文学）"
                  }
                  NativeSelectOption {
                    value: "mono",
                    selected: prefs.font_family == ReaderFont::Mono,
                    "等宽 / Mono（技术读物）"
                  }
                }
              }

              // Code block font family selector (Monaco, SF Mono, Menlo, JetBrains Mono, Fira Code, or Custom)
              div { class: "flex flex-col gap-1.5",
                Label { class: "text-xs text-muted-foreground", "代码字体" }
                NativeSelect {
                  size: NativeSelectSize::Sm,
                  on_value_change: move |val: String| {
                    state.update_prefs(|p| p.code_font = CodeFont::from_key(&val));
                  },
                  NativeSelectOption {
                    value: "sf_mono",
                    selected: prefs.code_font == CodeFont::SfMono,
                    "SF Mono（系统默认）"
                  }
                  NativeSelectOption {
                    value: "monaco",
                    selected: prefs.code_font == CodeFont::Monaco,
                    "Monaco（macOS 经典）"
                  }
                  NativeSelectOption {
                    value: "menlo",
                    selected: prefs.code_font == CodeFont::Menlo,
                    "Menlo"
                  }
                  NativeSelectOption {
                    value: "jetbrains_mono",
                    selected: prefs.code_font == CodeFont::JetBrainsMono,
                    "JetBrains Mono"
                  }
                  NativeSelectOption {
                    value: "fira_code",
                    selected: prefs.code_font == CodeFont::FiraCode,
                    "Fira Code"
                  }
                  NativeSelectOption {
                    value: "custom",
                    selected: prefs.code_font == CodeFont::Custom,
                    "自定义系统字体…"
                  }
                }
                if prefs.code_font == CodeFont::Custom {
                  Input {
                    size: InputSize::Sm,
                    placeholder: "输入字体名，如 Monaco / Maple Mono / Iosevka",
                    value: "{prefs.custom_code_font}",
                    class: "font-mono text-xs",
                    on_value_change: move |val: String| state.mutate_prefs(|p| p.custom_code_font = val),
                    onblur: move |_| state.persist_prefs(),
                  }
                }
              }

              // Font size slider
              div { class: "flex flex-col gap-1.5",
                div { class: "flex items-center justify-between text-xs",
                  span { class: "text-muted-foreground", "字号" }
                  span { class: "font-medium tabular-nums", "{prefs.font_size_px as i32} px" }
                }
                Slider {
                  value: prefs.font_size_px,
                  min: 14.0,
                  max: 28.0,
                  step: 1.0,
                  "aria-label": "正文字号",
                  on_value_change: move |v: f64| state.mutate_prefs(|p| p.font_size_px = v),
                  on_value_commit: move |v: f64| state.update_prefs(|p| p.font_size_px = v),
                }
              }

              // Line height slider
              div { class: "flex flex-col gap-1.5",
                div { class: "flex items-center justify-between text-xs",
                  span { class: "text-muted-foreground", "行距" }
                  span { class: "font-medium tabular-nums", "{prefs.line_height:.2}" }
                }
                Slider {
                  value: prefs.line_height,
                  min: 1.35,
                  max: 2.20,
                  step: 0.05,
                  "aria-label": "行距",
                  on_value_change: move |v: f64| state.mutate_prefs(|p| p.line_height = v),
                  on_value_commit: move |v: f64| state.update_prefs(|p| p.line_height = v),
                }
              }

              // Content max width slider
              div { class: "flex flex-col gap-1.5",
                div { class: "flex items-center justify-between text-xs",
                  span { class: "text-muted-foreground", "版心宽度" }
                  span { class: "font-medium tabular-nums", "{prefs.max_width_px as i32} px" }
                }
                Slider {
                  value: prefs.max_width_px,
                  min: 560.0,
                  max: 1040.0,
                  step: 20.0,
                  "aria-label": "版心宽度",
                  on_value_change: move |v: f64| state.mutate_prefs(|p| p.max_width_px = v),
                  on_value_commit: move |v: f64| state.update_prefs(|p| p.max_width_px = v),
                }
              }

              // Paragraph spacing slider
              div { class: "flex flex-col gap-1.5",
                div { class: "flex items-center justify-between text-xs",
                  span { class: "text-muted-foreground", "段间距" }
                  span { class: "font-medium tabular-nums", "{prefs.paragraph_spacing_em:.2} em" }
                }
                Slider {
                  value: prefs.paragraph_spacing_em,
                  min: 0.40,
                  max: 2.00,
                  step: 0.10,
                  "aria-label": "段间距",
                  on_value_change: move |v: f64| state.mutate_prefs(|p| p.paragraph_spacing_em = v),
                  on_value_commit: move |v: f64| state.update_prefs(|p| p.paragraph_spacing_em = v),
                }
              }

              // Letter spacing slider
              div { class: "flex flex-col gap-1.5",
                div { class: "flex items-center justify-between text-xs",
                  span { class: "text-muted-foreground", "字间距" }
                  span { class: "font-medium tabular-nums", "{prefs.letter_spacing_em:.2} em" }
                }
                Slider {
                  value: prefs.letter_spacing_em,
                  min: 0.0,
                  max: 0.12,
                  step: 0.01,
                  "aria-label": "字间距",
                  on_value_change: move |v: f64| state.mutate_prefs(|p| p.letter_spacing_em = v),
                  on_value_commit: move |v: f64| state.update_prefs(|p| p.letter_spacing_em = v),
                }
              }

              // Paragraph indent & text alignment
              div { class: "grid grid-cols-2 gap-2",
                div { class: "flex flex-col gap-1",
                  Label { class: "text-[11px] text-muted-foreground", "中文首行缩进" }
                  div { class: "grid grid-cols-2 gap-1",
                    Button {
                      size: ButtonSize::Xs,
                      variant: if prefs.text_indent_em < 0.5 { ButtonVariant::Primary } else { ButtonVariant::Outline },
                      onclick: move |_| state.update_prefs(|p| p.text_indent_em = 0.0),
                      "无"
                    }
                    Button {
                      size: ButtonSize::Xs,
                      variant: if prefs.text_indent_em >= 0.5 { ButtonVariant::Primary } else { ButtonVariant::Outline },
                      onclick: move |_| state.update_prefs(|p| p.text_indent_em = 2.0),
                      "2em"
                    }
                  }
                }
                div { class: "flex flex-col gap-1",
                  Label { class: "text-[11px] text-muted-foreground", "段落对齐" }
                  div { class: "grid grid-cols-2 gap-1",
                    for align in [ReaderTextAlign::Justify, ReaderTextAlign::Left] {
                      Button {
                        size: ButtonSize::Xs,
                        variant: if prefs.text_align == align { ButtonVariant::Primary } else { ButtonVariant::Outline },
                        onclick: move |_| state.update_prefs(|p| p.text_align = align),
                        if align == ReaderTextAlign::Justify { "两端" } else { "左对齐" }
                      }
                    }
                  }
                }
              }

              Separator {}

              // Optional user Custom CSS (automatically scoped to `.epub-chapter-body`)
              div { class: "flex flex-col gap-1.5",
                div { class: "flex items-center justify-between",
                  Button {
                    size: ButtonSize::Xs,
                    variant: ButtonVariant::Ghost,
                    onclick: move |_| show_custom_css.set(!show_custom_css()),
                    if show_custom_css() { "▾ 自定义 CSS" } else { "▸ 自定义 CSS" }
                  }
                  Button {
                    size: ButtonSize::Xs,
                    variant: ButtonVariant::Ghost,
                    onclick: move |_| {
                      state.update_prefs(|p| p.reset_typography());
                      state.notify("已恢复默认排版设置");
                    },
                    "重置默认"
                  }
                }
                if show_custom_css() {
                  Textarea {
                    size: TextareaSize::Sm,
                    placeholder: "例：blockquote {{ border-left-color: #3b82f6; }}",
                    value: "{prefs.custom_css}",
                    class: "min-h-16 font-mono text-xs",
                    on_value_change: move |val| state.mutate_prefs(|p| p.custom_css = val),
                    onblur: move |_| state.persist_prefs(),
                  }
                }
              }
            }
          }
        }
      }
    }
  }
}
