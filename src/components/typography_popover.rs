//! Typography & Reading Theme Popover: Light/Sepia/Dark themes, font family NativeSelect,
//! and font-size / line-height / content-width Sliders.

use dioxus::prelude::*;

use crate::components::ui::button::{Button, ButtonSize, ButtonVariant, button_class};
use crate::components::ui::label::Label;
use crate::components::ui::native_select::{NativeSelect, NativeSelectOption, NativeSelectSize};
use crate::components::ui::overlay::{OverlayAlign, OverlaySide};
use crate::components::ui::popover::{Popover, PopoverContent, PopoverTrigger};
use crate::components::ui::separator::Separator;
use crate::components::ui::slider::Slider;
use crate::components::ui::utils::UiDensity;
use crate::state::{ReaderFont, ReaderTheme, use_reader_state};

#[component]
pub fn TypographyPopover() -> Element {
  let mut state = use_reader_state();
  let current_theme = (state.theme)();
  let current_font = (state.font_family)();
  let font_size = (state.font_size_px)();
  let line_height = (state.line_height)();
  let max_width = (state.max_width_px)();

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
        class: "w-72 p-4 shadow-lg",
        div { class: "flex flex-col gap-3.5",
          // Theme switcher
          div { class: "flex flex-col gap-1.5",
            Label { class: "text-xs text-muted-foreground", "阅读主题" }
            div { class: "grid grid-cols-3 gap-1.5",
              for theme in [ReaderTheme::Light, ReaderTheme::Sepia, ReaderTheme::Dark] {
                Button {
                  size: ButtonSize::Xs,
                  variant: if current_theme == theme {
                    ButtonVariant::Primary
                  } else {
                    ButtonVariant::Outline
                  },
                  onclick: move |_| state.theme.set(theme),
                  "{theme.label_zh()}"
                }
              }
            }
          }

          Separator {}

          // Font family selector (exercises RFC 0083 NativeSelectSize::Sm)
          div { class: "flex flex-col gap-1.5",
            Label { class: "text-xs text-muted-foreground", "正文字体" }
            NativeSelect {
              size: NativeSelectSize::Sm,
              on_value_change: move |val: String| state.font_family.set(ReaderFont::from_key(&val)),
              NativeSelectOption {
                value: "serif",
                selected: current_font == ReaderFont::Serif,
                "宋体 / Serif（书籍排版）"
              }
              NativeSelectOption {
                value: "sans",
                selected: current_font == ReaderFont::Sans,
                "黑体 / Sans（现代清晰）"
              }
              NativeSelectOption {
                value: "mono",
                selected: current_font == ReaderFont::Mono,
                "等宽 / Mono（技术文档）"
              }
            }
          }

          // Font size slider
          div { class: "flex flex-col gap-1.5",
            div { class: "flex items-center justify-between text-xs",
              span { class: "text-muted-foreground", "字号" }
              span { class: "font-medium tabular-nums", "{font_size as i32} px" }
            }
            Slider {
              value: font_size,
              min: 14.0,
              max: 28.0,
              step: 1.0,
              "aria-label": "正文字号",
              on_value_change: move |v: f64| state.font_size_px.set(v),
            }
          }

          // Line height slider
          div { class: "flex flex-col gap-1.5",
            div { class: "flex items-center justify-between text-xs",
              span { class: "text-muted-foreground", "行距" }
              span { class: "font-medium tabular-nums", "{line_height:.2}" }
            }
            Slider {
              value: line_height,
              min: 1.35,
              max: 2.20,
              step: 0.05,
              "aria-label": "行距",
              on_value_change: move |v: f64| state.line_height.set(v),
            }
          }

          // Content max width slider
          div { class: "flex flex-col gap-1.5",
            div { class: "flex items-center justify-between text-xs",
              span { class: "text-muted-foreground", "版心宽度" }
              span { class: "font-medium tabular-nums", "{max_width as i32} px" }
            }
            Slider {
              value: max_width,
              min: 560.0,
              max: 980.0,
              step: 20.0,
              "aria-label": "版心宽度",
              on_value_change: move |v: f64| state.max_width_px.set(v),
            }
          }
        }
      }
    }
  }
}
