//! Top-level Three-Pane Desktop Workstation Shell:
//! Navbar (File Open, Demo Book, Tool Mode, Mac Preview 5 Colors, Styles, Search, Typography)
//! + ResizablePanelGroup (TOC | ReaderPane | AnnotationPanel)
//! + Full-book Search Dialog + Status Toast.

use std::path::Path;

use dioxus::prelude::*;

use crate::annotation::{Annotation, HighlightColor, TextAnnotationStyle};
use crate::components::annotation_panel::AnnotationPanel;
use crate::components::reader_pane::ReaderPane;
use crate::components::toc_sidebar::TocSidebar;
use crate::components::typography_popover::TypographyPopover;
use crate::components::ui::badge::{Badge, BadgeSize, BadgeVariant};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant, button_class};
use crate::components::ui::density::DensityProvider;
use crate::components::ui::dialog::{Dialog, DialogContent, DialogOverlay, DialogTitle};
use crate::components::ui::dropdown::{
  Dropdown, DropdownContent, DropdownItem, DropdownLabel, DropdownSeparator, DropdownTrigger,
};
use crate::components::ui::input::{Input, InputSize};
use crate::components::ui::kbd::{Kbd, KbdSize};
use crate::components::ui::navbar::{Navbar, NavbarCenter, NavbarEnd, NavbarStart};
use crate::components::ui::overlay::{DismissBehavior, OverlayAlign, OverlaySide};
use crate::components::ui::resizable::{
  ResizableHandle, ResizablePanel, ResizablePanelGroup, ResizablePanelState, resizable_resize_pair,
};
use crate::components::ui::scroll_area::{ScrollArea, ScrollAreaViewport};
use crate::components::ui::separator::{Separator, SeparatorOrientation};
use crate::components::ui::utils::UiDensity;
use crate::epub::split_highlight_parts;
use crate::state::{ReaderToolMode, use_reader_state};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchScope {
  All,
  Content,
  Annotations,
}

const FOLIO_LOGO: Asset = asset!("/assets/logo.svg");

#[component]
pub fn AppShell() -> Element {
  let mut state = use_reader_state();
  let mut search_text = use_signal(String::new);
  let mut search_scope = use_signal(|| SearchScope::All);

  let theme_class = state.prefs.read().theme.root_class();
  let show_toc = (state.show_toc)();
  let show_inspector = (state.show_inspector)();
  let tool_mode = (state.active_tool)();
  let active_color = (state.default_color)();
  let active_style = (state.default_style)();

  let left_w = if show_toc { (state.left_panel_size)() } else { 0.0 };
  let right_w = if show_inspector { (state.right_panel_size)() } else { 0.0 };
  let center_w = (100.0 - left_w - right_w).max(35.0);

  let is_pdf = state.book.read().is_pdf();
  let recent_books = state.prefs.read().recent_books.clone();
  let search_query_trimmed = search_text.read().trim().to_string();
  let search_query_lower = search_query_trimmed.to_lowercase();
  let modal_open = (state.command_open)();
  let active_scope = (search_scope)();

  // Trigger async PDF.js full-text search when the Cmd+K modal is open on a PDF document.
  use_effect(move || {
    let open = (state.command_open)();
    let pdf_active = state.book.read().is_pdf();
    let query = search_text.read().trim().to_string();
    if !open || !pdf_active {
      return;
    }
    if query.is_empty() {
      state.pdf_search_hits.set(Vec::new());
      state.pdf_searching.set(false);
      return;
    }
    state.pdf_searching.set(true);
    let q_json = serde_json::to_string(&query).unwrap_or_else(|_| "\"\"".to_string());
    let _ = document::eval(&format!(
      "if (window.__pdfReader) window.__pdfReader.searchText({q_json}, 30);"
    ));
  });

  let pdf_searching = is_pdf && (state.pdf_searching)();
  let content_hits = if modal_open && !search_query_trimmed.is_empty() {
    if is_pdf {
      state.pdf_search_hits.read().clone()
    } else {
      state.book.read().search_epub(&search_query_trimmed, 30)
    }
  } else {
    Vec::new()
  };

  let annotation_hits: Vec<Annotation> = if modal_open && !search_query_lower.is_empty() {
    state
      .annotations
      .read()
      .iter()
      .rev()
      .filter(|ann| {
        ann.display_excerpt().to_lowercase().contains(&search_query_lower)
          || ann.note.to_lowercase().contains(&search_query_lower)
          || ann.chapter_title.to_lowercase().contains(&search_query_lower)
          || ann.color.label_full().to_lowercase().contains(&search_query_lower)
      })
      .take(30)
      .cloned()
      .collect()
  } else {
    Vec::new()
  };

  let show_annotations_section = matches!(active_scope, SearchScope::All | SearchScope::Annotations);
  let show_content_section = matches!(active_scope, SearchScope::All | SearchScope::Content);
  let visible_ann_count = if show_annotations_section { annotation_hits.len() } else { 0 };
  let visible_content_count = if show_content_section { content_hits.len() } else { 0 };

  let status_msg = state.status_banner.read().clone();
  let can_undo_delete = state.last_deleted_annotation.read().is_some();

  rsx! {
    DensityProvider { density: UiDensity::Compact,
      div {
        class: "flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground {theme_class}",

        // Top macOS-style Workstation Navbar
        Navbar { class: "h-12 min-h-12 shrink-0 px-3 gap-2",
          NavbarStart { class: "min-w-0 gap-1.5",
            div {
              class: "flex shrink-0 items-center gap-1.5 pr-1 select-none",
              title: "Folio — EPUB & PDF Reader",
              img {
                src: FOLIO_LOGO,
                alt: "Folio",
                class: "size-6 shrink-0 rounded-md",
              }
              span { class: "hidden lg:inline whitespace-nowrap text-xs font-semibold tracking-tight text-foreground", "Folio" }
            }
            Separator { orientation: SeparatorOrientation::Vertical, class: "h-4 shrink-0" }
            Button {
              size: ButtonSize::Xs,
              variant: if show_toc { ButtonVariant::Secondary } else { ButtonVariant::Ghost },
              onclick: move |_| state.toggle_toc(),
              "目录"
            }
            Button {
              size: ButtonSize::Xs,
              variant: ButtonVariant::Outline,
              onclick: move |_| state.open_file_picker(),
              "打开文档"
            }
            Dropdown {
              DropdownTrigger {
                class: button_class(ButtonVariant::Ghost, ButtonSize::Xs, UiDensity::Compact, "gap-1"),
                "书架 ▾"
              }
              DropdownContent {
                side: OverlaySide::Bottom,
                align: OverlayAlign::Start,
                class: "w-64",
                if !recent_books.is_empty() {
                  DropdownLabel { "最近阅读" }
                  for recent in recent_books.iter() {
                    {
                      let r_path = recent.path.clone();
                      let r_title = recent.title.clone();
                      rsx! {
                        DropdownItem {
                          key: "recent-{r_path}",
                          class: "truncate",
                          onclick: move |_| state.open_book_from_path(Path::new(&r_path)),
                          span { class: "truncate", "{r_title}" }
                        }
                      }
                    }
                  }
                  DropdownSeparator {}
                }
                DropdownItem {
                  onclick: move |_| state.load_demo_book(),
                  "内置示例书（Folio Demo）"
                }
              }
            }
            if (state.is_loading_book)() {
              Separator { orientation: SeparatorOrientation::Vertical, class: "mx-1 h-4 shrink-0" }
              span { class: "whitespace-nowrap text-xs font-medium text-muted-foreground", "正在打开…" }
            }
          }

        // Center Annotation Workstation Bar: Mode + Mac Preview 5 Colors + 4 Text Styles
        NavbarCenter { class: "gap-1.5",
          div { class: "inline-flex items-center rounded-md border border-border bg-muted/40 p-0.5",
            Button {
              size: ButtonSize::Xs,
              variant: if tool_mode == ReaderToolMode::Select {
                ButtonVariant::Primary
              } else {
                ButtonVariant::Ghost
              },
              onclick: move |_| state.active_tool.set(ReaderToolMode::Select),
              "划词标注"
            }
            Button {
              size: ButtonSize::Xs,
              variant: if tool_mode == ReaderToolMode::AreaBox {
                ButtonVariant::Primary
              } else {
                ButtonVariant::Ghost
              },
              onclick: move |_| state.active_tool.set(ReaderToolMode::AreaBox),
              "区域框选"
            }
          }

          Separator { orientation: SeparatorOrientation::Vertical, class: "h-4" }

          // Mac Preview 5-color quick selector
          div { class: "flex items-center gap-1",
            for color in HighlightColor::ALL {
              button {
                key: "top-{color.as_key()}",
                r#type: "button",
                title: "{color.label_full()}",
                class: format!(
                  "size-5 rounded-full border-2 transition-transform hover:scale-110 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring {} {}",
                  color.swatch_bg_class(),
                  if active_color == color { "ring-2 ring-foreground ring-offset-1 ring-offset-background" } else { "opacity-80" }
                ),
                onclick: move |_| state.default_color.set(color),
              }
            }
          }

          Separator { orientation: SeparatorOrientation::Vertical, class: "hidden h-4 xl:block" }

          // 4 default text annotation style buttons
          div { class: "hidden items-center gap-0.5 xl:flex",
            for style in TextAnnotationStyle::ALL {
              Button {
                key: "top-style-{style.as_key()}",
                size: ButtonSize::Xs,
                variant: if active_style == style {
                  ButtonVariant::Secondary
                } else {
                  ButtonVariant::Ghost
                },
                onclick: move |_| {
                  state.default_style.set(style);
                  state.active_tool.set(ReaderToolMode::Select);
                },
                "{style.label_zh()}"
              }
            }
          }
        }

        NavbarEnd { class: "gap-1.5",
          Button {
            size: ButtonSize::Xs,
            variant: ButtonVariant::Outline,
            class: "gap-1.5",
            onclick: move |_| state.command_open.set(true),
            "搜索"
            Kbd { size: KbdSize::Sm, "⌘K" }
          }
          TypographyPopover {}
          Button {
            size: ButtonSize::Xs,
            variant: if show_inspector { ButtonVariant::Secondary } else { ButtonVariant::Ghost },
            onclick: move |_| state.toggle_inspector(),
            "批注栏"
          }
        }
      }

      // Main 3-Pane Resizable Workstation
      div { class: "relative flex-1 min-h-0",
        ResizablePanelGroup { class: "h-full w-full",
          // Left: TOC Sidebar
          ResizablePanel {
            size: left_w,
            min_size: 14.0,
            max_size: 34.0,
            collapsed: !show_toc,
            TocSidebar {}
          }
          if show_toc {
            ResizableHandle {
              value: left_w,
              min: 14.0,
              max: 34.0,
              on_resize: move |delta: f64| {
                let (next_left, _) = resizable_resize_pair(
                  ResizablePanelState::new((state.left_panel_size)(), 14.0, 34.0),
                  ResizablePanelState::new(center_w, 35.0, 86.0),
                  delta,
                );
                state.left_panel_size.set(next_left.size);
              },
              on_resize_commit: move |committed: f64| {
                state.commit_left_panel_size(committed);
              },
            }
          }

          // Center: EPUB Reading Pane
          ResizablePanel {
            size: center_w,
            min_size: 35.0,
            max_size: 100.0,
            ReaderPane {}
          }

          // Right: Annotation Inspector Panel
          if show_inspector {
            ResizableHandle {
              value: center_w,
              min: 35.0,
              max: 86.0,
              on_resize: move |delta: f64| {
                let (_, next_right) = resizable_resize_pair(
                  ResizablePanelState::new(center_w, 35.0, 86.0),
                  ResizablePanelState::new((state.right_panel_size)(), 18.0, 40.0),
                  delta,
                );
                state.right_panel_size.set(next_right.size);
              },
              on_resize_commit: move |_| {
                state.commit_right_panel_size((state.right_panel_size)());
              },
            }
          }
          ResizablePanel {
            size: right_w,
            min_size: 18.0,
            max_size: 40.0,
            collapsed: !show_inspector,
            AnnotationPanel {}
          }
        }

        // Subtle floating status notification (with Undo button for recent annotation deletion)
        if let Some(msg) = status_msg {
          div { class: "fixed bottom-4 right-5 z-50 flex items-center gap-2 rounded-lg border border-border bg-popover px-3 py-2 text-xs text-popover-foreground shadow-md",
            span { "{msg}" }
            if can_undo_delete {
              Button {
                size: ButtonSize::Xs,
                variant: ButtonVariant::Secondary,
                onclick: move |_| state.undo_delete_annotation(),
                "撤销"
              }
            }
            Button {
              size: ButtonSize::Xs,
              variant: ButtonVariant::Ghost,
              onclick: move |_| {
                state.status_banner.set(None);
                state.last_deleted_annotation.set(None);
              },
              "×"
            }
          }
        }
      }

      // Unified Full-Book & Annotation Search Modal (Cmd+K)
      Dialog {
        open: Some(modal_open),
        on_open_change: move |open: bool| state.command_open.set(open),
        DialogOverlay {
          dismiss: DismissBehavior {
            escape_key: true,
            outside_pointer: true,
            focus_outside: false,
          },
        }
        DialogContent { class: "max-w-lg p-4",
          div { class: "flex flex-col gap-3",
            div { class: "flex items-center justify-between gap-2",
              DialogTitle { class: "text-sm font-semibold", "全局检索" }
              div { class: "flex items-center gap-1",
                Button {
                  size: ButtonSize::Xs,
                  variant: if active_scope == SearchScope::All { ButtonVariant::Primary } else { ButtonVariant::Ghost },
                  onclick: move |_| search_scope.set(SearchScope::All),
                  "全部"
                }
                Button {
                  size: ButtonSize::Xs,
                  variant: if active_scope == SearchScope::Content { ButtonVariant::Primary } else { ButtonVariant::Ghost },
                  onclick: move |_| search_scope.set(SearchScope::Content),
                  if search_query_trimmed.is_empty() {
                    "正文"
                  } else {
                    "正文 ({content_hits.len()})"
                  }
                }
                Button {
                  size: ButtonSize::Xs,
                  variant: if active_scope == SearchScope::Annotations { ButtonVariant::Primary } else { ButtonVariant::Ghost },
                  onclick: move |_| search_scope.set(SearchScope::Annotations),
                  if search_query_trimmed.is_empty() {
                    "标注与批注"
                  } else {
                    "标注 ({annotation_hits.len()})"
                  }
                }
                Separator { orientation: SeparatorOrientation::Vertical, class: "mx-1 h-4 shrink-0" }
                Button {
                  size: ButtonSize::Xs,
                  variant: ButtonVariant::Ghost,
                  class: "h-7 w-7 p-0 text-muted-foreground hover:text-foreground",
                  title: "关闭 (Esc)",
                  "aria-label": "关闭检索",
                  onclick: move |_| state.command_open.set(false),
                  svg {
                    class: "size-4",
                    view_box: "0 0 24 24",
                    fill: "none",
                    stroke: "currentColor",
                    stroke_width: "2",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                    line { x1: "18", y1: "6", x2: "6", y2: "18" }
                    line { x1: "6", y1: "6", x2: "18", y2: "18" }
                  }
                }
              }
            }
            Input {
              size: InputSize::Sm,
              placeholder: "搜索全书正文、高亮摘录或批注笔记…",
              value: "{search_text}",
              on_value_change: move |val| search_text.set(val),
            }
            ScrollArea { class: "max-h-72",
              ScrollAreaViewport { class: "flex flex-col gap-1.5 pr-1",
                if search_query_trimmed.is_empty() {
                  p { class: "py-6 text-center text-xs text-muted-foreground",
                    "支持中英文联合检索正文与全部标注/批注，点击结果精准定位并闪烁高亮。"
                  }
                } else if pdf_searching && visible_ann_count == 0 && visible_content_count == 0 {
                  p { class: "py-6 text-center text-xs text-muted-foreground",
                    "正在检索 PDF 全文…"
                  }
                } else if visible_ann_count == 0 && visible_content_count == 0 {
                  p { class: "py-6 text-center text-xs text-muted-foreground",
                    "未找到匹配的正文或标注内容。"
                  }
                } else {
                  if show_annotations_section && !annotation_hits.is_empty() {
                    span { class: "px-1 pt-1 text-[11px] font-medium text-muted-foreground",
                      "标注与批注 ({annotation_hits.len()})"
                    }
                    for ann in annotation_hits.iter() {
                      {
                        let ann_id = ann.id.clone();
                        let ch_title = ann.chapter_title.clone();
                        let kind_label = ann.kind_label_zh();
                        let swatch = ann.color.swatch_bg_class();
                        let excerpt = ann.display_excerpt().to_string();
                        let note = ann.note.clone();
                        let excerpt_parts = split_highlight_parts(&excerpt, &search_query_trimmed);
                        let note_parts = split_highlight_parts(&note, &search_query_trimmed);
                        rsx! {
                          button {
                            key: "ann-hit-{ann_id}",
                            r#type: "button",
                            class: "flex w-full flex-col gap-1 rounded-md border border-transparent px-2.5 py-2 text-left hover:border-border hover:bg-accent/60",
                            onclick: move |_| {
                              state.jump_to_annotation(&ann_id);
                              state.command_open.set(false);
                            },
                            div { class: "flex items-center justify-between gap-2",
                              div { class: "flex min-w-0 items-center gap-1.5",
                                span { class: "size-3.5 shrink-0 rounded-full border {swatch}" }
                                span { class: "truncate text-xs font-medium text-foreground", "{ch_title}" }
                              }
                              Badge {
                                size: BadgeSize::Xs,
                                variant: BadgeVariant::Outline,
                                "{kind_label}"
                              }
                            }
                            p { class: "line-clamp-2 text-[11px] text-foreground",
                              if let Some((before, matched, after)) = excerpt_parts {
                                "“{before}"
                                mark { class: "epub-search-hit-pill", "{matched}" }
                                "{after}”"
                              } else {
                                "“{excerpt}”"
                              }
                            }
                            if !note.trim().is_empty() {
                              p { class: "line-clamp-2 rounded-md bg-muted/60 px-2 py-1 text-[11px] text-muted-foreground",
                                "批注："
                                if let Some((before, matched, after)) = note_parts {
                                  "{before}"
                                  mark { class: "epub-search-hit-pill", "{matched}" }
                                  "{after}"
                                } else {
                                  "{note}"
                                }
                              }
                            }
                          }
                        }
                      }
                    }
                  }

                  if show_content_section && !content_hits.is_empty() {
                    span { class: "px-1 pt-1 text-[11px] font-medium text-muted-foreground",
                      "正文匹配 ({content_hits.len()})"
                    }
                    for (i, hit) in content_hits.iter().enumerate() {
                      {
                        let ch_idx = hit.chapter_index;
                        let ch_title = hit.chapter_title.clone();
                        let occ = hit.occurrence_in_chapter;
                        let query_for_jump = search_query_trimmed.clone();
                        let before = hit.snippet_before.clone();
                        let matched = hit.snippet_match.clone();
                        let after = hit.snippet_after.clone();
                        rsx! {
                          button {
                            key: "hit-{i}",
                            r#type: "button",
                            class: "flex w-full flex-col gap-0.5 rounded-md border border-transparent px-2.5 py-2 text-left hover:border-border hover:bg-accent/60",
                            onclick: move |_| {
                              state.jump_to_search_hit(ch_idx, query_for_jump.clone(), occ);
                              state.command_open.set(false);
                            },
                            div { class: "flex items-center justify-between gap-2",
                              span { class: "truncate text-xs font-medium text-foreground", "{ch_title}" }
                              span { class: "shrink-0 text-[11px] text-muted-foreground tabular-nums",
                                "#{occ + 1}"
                              }
                            }
                            span { class: "line-clamp-2 text-[11px] text-muted-foreground",
                              "{before}"
                              mark { class: "epub-search-hit-pill", "{matched}" }
                              "{after}"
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
        }
      }
    }
    }
  }
}
