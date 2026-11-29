//! Right Annotation Inspector Panel: Mac Preview color & style filters, search,
//! synchronized note cards with inline editing, jump-to-location, and Markdown export.

use dioxus::prelude::*;

use crate::annotation::store::{export_markdown, sanitized_export_filename, write_markdown_file};
use crate::annotation::{Annotation, HighlightColor, TextAnnotationStyle};
use crate::components::ui::badge::{Badge, BadgeSize, BadgeStyle, BadgeVariant};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::card::{Card, CardContent};
use crate::components::ui::empty::{Empty, EmptyDescription, EmptyTitle};
use crate::components::ui::filter::{Filter, FilterOption};
use crate::components::ui::input::{Input, InputSize};
use crate::components::ui::scroll_area::{ScrollArea, ScrollAreaViewport};
use crate::components::ui::separator::Separator;
use crate::components::ui::textarea::{Textarea, TextareaSize};
use crate::epub::split_highlight_parts;
use crate::state::use_reader_state;

#[component]
pub fn AnnotationPanel() -> Element {
  let state = use_reader_state();
  let mut color_filter = use_signal(String::new);
  let mut kind_filter = use_signal(String::new);
  let mut search_query = use_signal(String::new);
  let mut chapter_only = use_signal(|| false);
  let mut editing_id = use_signal(|| None::<String>);
  let mut editing_note = use_signal(String::new);

  let all_annotations = state.annotations.read().clone();
  let total_count = all_annotations.len();

  let current_chapter_href = {
    let book = state.book.read();
    let idx = (state.chapter_index)();
    book
      .chapters
      .get(idx)
      .map(|c| c.href.clone())
      .unwrap_or_default()
  };

  let active_color = HighlightColor::from_key(&color_filter.read());
  let active_kind = kind_filter.read().clone();
  let query_trimmed = search_query.read().trim().to_string();
  let query_lower = query_trimmed.to_lowercase();
  let only_current_chapter = (chapter_only)();
  let has_active_filters =
    active_color.is_some() || !active_kind.is_empty() || !query_lower.is_empty() || only_current_chapter;

  let filtered: Vec<Annotation> = all_annotations
    .iter()
    .rev()
    .filter(|ann| {
      if only_current_chapter && ann.chapter_href != current_chapter_href {
        return false;
      }
      if let Some(c) = active_color
        && ann.color != c
      {
        return false;
      }
      if !active_kind.is_empty() {
        let matched = match active_kind.as_str() {
          "area_box" => ann.is_area_box(),
          "highlight" => !ann.is_area_box() && ann.style == TextAnnotationStyle::Highlight,
          "underline" => !ann.is_area_box() && ann.style == TextAnnotationStyle::Underline,
          "wavy" => !ann.is_area_box() && ann.style == TextAnnotationStyle::WavyUnderline,
          "box" => !ann.is_area_box() && ann.style == TextAnnotationStyle::InlineBox,
          "noted" => !ann.note.trim().is_empty(),
          _ => true,
        };
        if !matched {
          return false;
        }
      }
      if !query_lower.is_empty() {
        let in_excerpt = ann.display_excerpt().to_lowercase().contains(&query_lower);
        let in_note = ann.note.to_lowercase().contains(&query_lower);
        let in_chapter = ann.chapter_title.to_lowercase().contains(&query_lower);
        let in_color = ann.color.label_full().to_lowercase().contains(&query_lower);
        if !in_excerpt && !in_note && !in_chapter && !in_color {
          return false;
        }
      }
      true
    })
    .cloned()
    .collect();

  let selected_id = state.selected_annotation_id.read().clone();

  let color_options: Vec<FilterOption> = HighlightColor::ALL
    .iter()
    .map(|c| FilterOption::new(c.as_key(), c.label_zh()))
    .collect();

  let kind_options = vec![
    FilterOption::new("highlight", "高亮"),
    FilterOption::new("underline", "下划线"),
    FilterOption::new("wavy", "波浪线"),
    FilterOption::new("box", "文字框"),
    FilterOption::new("area_box", "区域框"),
    FilterOption::new("noted", "含批注"),
  ];

  rsx! {
    aside { class: "flex h-full flex-col bg-sidebar text-sidebar-foreground",
      // Header + Export Markdown
      div { class: "flex items-center justify-between gap-2 px-3.5 py-2.5",
        div { class: "flex items-center gap-1.5",
          h2 { class: "text-sm font-semibold text-foreground", "标注与批注" }
          Badge {
            size: BadgeSize::Xs,
            variant: BadgeVariant::Secondary,
            style: BadgeStyle::Soft,
            "{total_count}"
          }
        }
        Button {
          size: ButtonSize::Xs,
          variant: ButtonVariant::Outline,
          disabled: total_count == 0,
          onclick: move |_| {
            let book = state.book.read();
            let chapter_order: Vec<String> = book.chapters.iter().map(|c| c.href.clone()).collect();
            let md = export_markdown(
              &book.metadata.title,
              &book.metadata.authors,
              &chapter_order,
              &state.annotations.read(),
            );
            let default_name = sanitized_export_filename(&book.metadata.title);
            drop(book);
            if let Some(path) = rfd::FileDialog::new()
              .set_file_name(&default_name)
              .add_filter("Markdown", &["md"])
              .save_file()
            {
              match write_markdown_file(&path, &md) {
                Ok(()) => state.notify(format!("已导出 Markdown：{}", path.display())),
                Err(err) => state.notify(format!("导出失败：{err}")),
              }
            }
          },
          "导出 MD"
        }
      }

      Separator {}

      // Search & Filters
      div { class: "flex flex-col gap-2 px-3 py-2.5",
        Input {
          size: InputSize::Sm,
          placeholder: "检索摘录、批注、章节或颜色…",
          value: "{search_query}",
          on_value_change: move |val| search_query.set(val),
        }
        div { class: "flex items-center justify-between gap-1.5",
          div { class: "flex items-center gap-1",
            Button {
              size: ButtonSize::Xs,
              variant: if !only_current_chapter { ButtonVariant::Primary } else { ButtonVariant::Outline },
              onclick: move |_| chapter_only.set(false),
              "全书"
            }
            Button {
              size: ButtonSize::Xs,
              variant: if only_current_chapter { ButtonVariant::Primary } else { ButtonVariant::Outline },
              onclick: move |_| chapter_only.set(true),
              "本章"
            }
          }
          if has_active_filters {
            div { class: "flex items-center gap-1.5",
              span { class: "text-[11px] text-muted-foreground tabular-nums",
                "{filtered.len()}/{total_count}"
              }
              Button {
                size: ButtonSize::Xs,
                variant: ButtonVariant::Ghost,
                onclick: move |_| {
                  color_filter.set(String::new());
                  kind_filter.set(String::new());
                  search_query.set(String::new());
                  chapter_only.set(false);
                },
                "清空"
              }
            }
          }
        }
        Filter {
          label: Some("按 Mac Preview 颜色筛选".to_string()),
          options: color_options,
          value: Some(color_filter()),
          on_change: move |val| color_filter.set(val),
          class: "gap-1",
        }
        Filter {
          label: Some("按标注样式筛选".to_string()),
          options: kind_options,
          value: Some(kind_filter()),
          on_change: move |val| kind_filter.set(val),
          class: "gap-1",
        }
      }

      Separator {}

      // Annotation card list
      ScrollArea { class: "flex-1 min-h-0",
        ScrollAreaViewport { class: "px-3 py-3",
          if filtered.is_empty() {
            Empty { class: "py-10",
              EmptyTitle { class: "text-sm",
                if total_count == 0 {
                  "尚无标注"
                } else {
                  "没有匹配的标注"
                }
              }
              EmptyDescription { class: "text-xs",
                if total_count == 0 {
                  "划选正文即可呼出 Mac Preview 五色标注条；或点击顶栏「区域框选」在插图与表格上拖拽画框。"
                } else {
                  "尝试清除筛选条件或搜索关键词。"
                }
              }
            }
          } else {
            div { class: "flex flex-col gap-2.5",
              for ann in filtered.iter() {
                {
                  let ann_id = ann.id.clone();
                  let is_selected = selected_id.as_deref() == Some(ann.id.as_str());
                  let is_editing = editing_id.read().as_deref() == Some(ann.id.as_str());
                  let card_class = format!(
                    "border-l-4 transition-colors {} {}",
                    ann.color.card_border_class(),
                    if is_selected { "ring-1 ring-ring bg-accent/35" } else { "hover:bg-accent/20" }
                  );
                  let excerpt = ann.display_excerpt().to_string();
                  let note_text = ann.note.clone();
                  let chapter_label = ann.chapter_title.clone();
                  let kind_label = ann.kind_label_zh();
                  let excerpt_hl = split_highlight_parts(&excerpt, &query_trimmed);
                  let note_hl = split_highlight_parts(&note_text, &query_trimmed);

                  rsx! {
                    Card { key: "{ann_id}", class: "{card_class}",
                      CardContent { class: "flex flex-col gap-2 p-3",
                        // Top metadata row
                        div { class: "flex items-center justify-between gap-1.5",
                          span {
                            class: "truncate text-[11px] font-medium text-muted-foreground cursor-pointer hover:text-foreground",
                            onclick: {
                              let id = ann_id.clone();
                              move |_| state.jump_to_annotation(&id)
                            },
                            "{chapter_label}"
                          }
                          Badge {
                            size: BadgeSize::Xs,
                            variant: BadgeVariant::Outline,
                            "{kind_label}"
                          }
                        }

                        // Highlighted quote / area snippet (click to jump)
                        p {
                          class: "line-clamp-3 cursor-pointer text-xs leading-relaxed text-foreground",
                          onclick: {
                            let id = ann_id.clone();
                            move |_| state.jump_to_annotation(&id)
                          },
                          if let Some((before, matched, after)) = excerpt_hl {
                            "“{before}"
                            mark { class: "epub-search-hit-pill", "{matched}" }
                            "{after}”"
                          } else {
                            "“{excerpt}”"
                          }
                        }

                        // Note display or inline editor
                        if is_editing {
                          div { class: "flex flex-col gap-1.5 pt-1",
                            Textarea {
                              size: TextareaSize::Sm,
                              value: "{editing_note}",
                              placeholder: "写下你的批注…（⌘Enter 快捷保存）",
                              class: "min-h-16",
                              on_value_change: move |v| editing_note.set(v),
                              onkeydown: {
                                let id = ann_id.clone();
                                move |evt: KeyboardEvent| {
                                  let mod_key = evt.modifiers().meta() || evt.modifiers().ctrl();
                                  if mod_key && evt.key().to_string() == "Enter" {
                                    evt.prevent_default();
                                    state.update_annotation_note(&id, editing_note.read().clone());
                                    editing_id.set(None);
                                    state.notify("批注已更新");
                                  }
                                }
                              },
                            }
                            div { class: "flex items-center justify-end gap-1.5",
                              Button {
                                size: ButtonSize::Xs,
                                variant: ButtonVariant::Ghost,
                                onclick: move |_| editing_id.set(None),
                                "取消"
                              }
                              Button {
                                size: ButtonSize::Xs,
                                variant: ButtonVariant::Primary,
                                onclick: {
                                  let id = ann_id.clone();
                                  move |_| {
                                    state.update_annotation_note(&id, editing_note.read().clone());
                                    editing_id.set(None);
                                    state.notify("批注已更新");
                                  }
                                },
                                "保存"
                              }
                            }
                          }
                        } else if !note_text.trim().is_empty() {
                          div { class: "rounded-md bg-muted/60 px-2.5 py-1.5 text-xs leading-relaxed text-foreground",
                            if let Some((before, matched, after)) = note_hl {
                              "{before}"
                              mark { class: "epub-search-hit-pill", "{matched}" }
                              "{after}"
                            } else {
                              "{note_text}"
                            }
                          }
                        }

                        // Card action bar: quick Mac Preview color dots + Edit Note / Jump / Delete
                        div { class: "flex items-center justify-between gap-2 pt-0.5",
                          div { class: "flex items-center gap-1",
                            for color in HighlightColor::ALL {
                              button {
                                key: "card-{ann_id}-{color.as_key()}",
                                r#type: "button",
                                title: "{color.label_full()}",
                                class: format!(
                                  "size-3.5 rounded-full border transition-transform hover:scale-110 {} {}",
                                  color.swatch_bg_class(),
                                  if ann.color == color { "ring-1 ring-foreground ring-offset-1 ring-offset-card" } else { "opacity-75" }
                                ),
                                onclick: {
                                  let id = ann_id.clone();
                                  move |_| state.update_annotation_color(&id, color)
                                },
                              }
                            }
                          }
                          div { class: "flex items-center gap-1",
                            Button {
                              size: ButtonSize::Xs,
                              variant: ButtonVariant::Ghost,
                              onclick: {
                                let id = ann_id.clone();
                                let existing = note_text.clone();
                                move |_| {
                                  editing_note.set(existing.clone());
                                  editing_id.set(Some(id.clone()));
                                }
                              },
                              if note_text.trim().is_empty() { "加批注" } else { "编辑" }
                            }
                            Button {
                              size: ButtonSize::Xs,
                              variant: ButtonVariant::Ghost,
                              onclick: {
                                let excerpt_copy = excerpt.clone();
                                let note_copy = note_text.clone();
                                let ch_copy = chapter_label.clone();
                                move |_| {
                                  let md_quote = if note_copy.trim().is_empty() {
                                    format!("> {excerpt_copy}\n> — {ch_copy}")
                                  } else {
                                    format!("> {excerpt_copy}\n> — {ch_copy}\n\n批注：{note_copy}")
                                  };
                                  let json_str = serde_json::to_string(&md_quote)
                                    .unwrap_or_else(|_| "\"\"".to_string());
                                  let _ = document::eval(&format!(
                                    "if (navigator.clipboard) navigator.clipboard.writeText({json_str});"
                                  ));
                                  state.notify("已复制 Markdown 摘录");
                                }
                              },
                              "复制"
                            }
                            Button {
                              size: ButtonSize::Xs,
                              variant: ButtonVariant::Ghost,
                              onclick: {
                                let id = ann_id.clone();
                                move |_| state.jump_to_annotation(&id)
                              },
                              "定位"
                            }
                            Button {
                              size: ButtonSize::Xs,
                              variant: ButtonVariant::Ghost,
                              class: "text-destructive hover:text-destructive",
                              onclick: {
                                let id = ann_id.clone();
                                move |_| state.delete_annotation(&id)
                              },
                              "删"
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
