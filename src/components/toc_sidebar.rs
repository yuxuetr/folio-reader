//! Left TOC Sidebar: book metadata header, reading progress bar, and nested EPUB TOC
//! powered by the FB-reader-02 enhanced `Tree` (`toggle_on_select: false`).

use std::collections::HashMap;

use dioxus::prelude::*;

use crate::components::ui::badge::{Badge, BadgeSize, BadgeStyle, BadgeVariant};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::input::{Input, InputSize};
use crate::components::ui::progress::{Progress, ProgressSize};
use crate::components::ui::scroll_area::{ScrollArea, ScrollAreaViewport};
use crate::components::ui::separator::Separator;
use crate::components::ui::tree::{Tree, TreeItem};
use crate::epub::sanitize::percent_encode_path;
use crate::epub::{EPUB_ASSET_PREFIX, TocItem};
use crate::state::use_reader_state;

#[component]
pub fn TocSidebar() -> Element {
  let state = use_reader_state();
  let book = state.book.read();
  let is_pdf = book.is_pdf();
  let meta = book.metadata();
  let title = meta.title.clone();
  let cover_url = meta
    .cover_href
    .as_deref()
    .filter(|href| !href.trim().is_empty())
    .map(|href| format!("{}/{}", EPUB_ASSET_PREFIX, percent_encode_path(href)));
  let authors = if meta.authors.is_empty() {
    if is_pdf {
      "PDF 文档".to_string()
    } else {
      "未知作者".to_string()
    }
  } else {
    meta.authors.join(" · ")
  };
  let toc = book.toc().to_vec();
  let total_chapters = book.section_count().max(1);
  let current_idx = (state.chapter_index)().min(total_chapters.saturating_sub(1));
  let current_href = book.section_href(current_idx);
  let book_id = meta.id.clone();
  drop(book);

  // Build initial expanded branch list (expand top-level chapters by default).
  let default_expanded: Vec<String> = toc
    .iter()
    .filter(|item| !item.children.is_empty())
    .map(|item| item.id.clone())
    .collect();
  let mut expanded_ids = use_signal(|| default_expanded);

  // Reset expanded branches when switching books.
  let mut last_book_id = use_signal(|| book_id.clone());
  let mut page_jump_input = use_signal(String::new);
  if *last_book_id.read() != book_id {
    last_book_id.set(book_id);
    let next_expanded: Vec<String> = toc
      .iter()
      .filter(|item| !item.children.is_empty())
      .map(|item| item.id.clone())
      .collect();
    expanded_ids.set(next_expanded);
  }

  // Count annotations per chapter href for subtle TOC badges.
  let mut chapter_ann_counts: HashMap<String, usize> = HashMap::new();
  for ann in state.annotations.read().iter() {
    *chapter_ann_counts.entry(ann.chapter_href.clone()).or_insert(0) += 1;
  }

  // Map toc item id -> (href, fragment) for selection navigation.
  let mut toc_targets: HashMap<String, (String, Option<String>)> = HashMap::new();
  collect_toc_targets(&toc, &mut toc_targets);

  // Determine active TOC item matching current chapter href.
  let active_toc_id = find_toc_id_for_href(&toc, &current_href).unwrap_or_default();
  let progress_pct = (((current_idx + 1) as f32) / (total_chapters as f32) * 100.0).clamp(0.0, 100.0);

  rsx! {
    aside { class: "flex h-full flex-col bg-sidebar text-sidebar-foreground",
      // Book metadata header (with optional cover thumbnail)
      div { class: "flex flex-col gap-1.5 px-3.5 py-3",
        div { class: "flex items-start gap-2.5",
          if let Some(ref src) = cover_url {
            img {
              src: "{src}",
              alt: "{title}",
              class: "epub-cover-thumb",
            }
          }
          div { class: "flex min-w-0 flex-1 flex-col gap-1",
            h2 { class: "line-clamp-2 text-sm font-semibold leading-snug text-foreground",
              "{title}"
            }
            p { class: "truncate text-xs text-muted-foreground", "{authors}" }
          }
        }
        div { class: "mt-1.5 flex items-center gap-2",
          Progress {
            value: progress_pct,
            max: 100.0,
            size: ProgressSize::Xs,
            class: "flex-1",
          }
          span { class: "shrink-0 text-[11px] text-muted-foreground tabular-nums",
            "{current_idx + 1}/{total_chapters}"
          }
        }
      }

      Separator {}

      div { class: "flex items-center justify-between px-3.5 py-2 text-xs font-medium text-muted-foreground",
        span { "目录大纲" }
        span { class: "tabular-nums",
          if is_pdf {
            "{total_chapters} 页"
          } else {
            "{total_chapters} 章"
          }
        }
      }

      if is_pdf {
        div { class: "flex items-center gap-1.5 px-3 pb-2",
          Input {
            size: InputSize::Sm,
            placeholder: "跳至页码 (1-{total_chapters})…",
            value: "{page_jump_input}",
            class: "flex-1 text-xs tabular-nums",
            on_value_change: move |val| page_jump_input.set(val),
            onkeydown: move |ev: KeyboardEvent| {
              if ev.key() == Key::Enter {
                let parsed = page_jump_input.read().trim().parse::<usize>().ok();
                if let Some(page) = parsed
                  && page >= 1
                {
                  state.go_to_chapter(page.saturating_sub(1), None);
                  page_jump_input.set(String::new());
                }
              }
            },
          }
          Button {
            size: ButtonSize::Xs,
            variant: ButtonVariant::Outline,
            onclick: move |_| {
              let parsed = page_jump_input.read().trim().parse::<usize>().ok();
              if let Some(page) = parsed
                && page >= 1
              {
                state.go_to_chapter(page.saturating_sub(1), None);
                page_jump_input.set(String::new());
              }
            },
            "跳转"
          }
        }
      }

      ScrollArea { class: "flex-1 min-h-0",
        ScrollAreaViewport { class: "px-2 pb-4",
          if is_pdf && toc.is_empty() {
            div { class: "px-2 py-6 text-center text-xs text-muted-foreground",
              "该 PDF 无内置目录书签，可使用上方页码跳转或 ⌘K 全文搜索。"
            }
          } else {
            Tree {
              "aria-label": "文档目录",
              toggle_on_select: false,
              expanded: Some(expanded_ids()),
              on_expanded_change: move |next: Vec<String>| expanded_ids.set(next),
              selected: Some(active_toc_id),
              on_selected_change: move |selected_id: String| {
                if let Some((href, frag)) = toc_targets.get(&selected_id)
                  && let Some(idx) = state.book.read().section_index_by_href(href)
                {
                  state.go_to_chapter(idx, frag.clone());
                }
              },
              for item in toc.iter() {
                TocBranch {
                  key: "{item.id}",
                  item: item.clone(),
                  counts: chapter_ann_counts.clone(),
                }
              }
            }
          }
        }
      }
    }
  }
}

#[component]
fn TocBranch(item: TocItem, counts: HashMap<String, usize>) -> Element {
  let count = counts.get(&item.href).copied().unwrap_or(0);
  let child_group = if item.children.is_empty() {
    None
  } else {
    Some(rsx! {
      for child in item.children.iter() {
        TocBranch {
          key: "{child.id}",
          item: child.clone(),
          counts: counts.clone(),
        }
      }
    })
  };

  rsx! {
    TreeItem {
      value: item.id.clone(),
      group: child_group,
      class: "py-1.5 text-xs",
      div { class: "flex min-w-0 flex-1 items-center justify-between gap-1.5",
        span { class: "truncate", "{item.label}" }
        if count > 0 {
          Badge {
            size: BadgeSize::Xs,
            variant: BadgeVariant::Secondary,
            style: BadgeStyle::Soft,
            "{count}"
          }
        }
      }
    }
  }
}

fn collect_toc_targets(items: &[TocItem], map: &mut HashMap<String, (String, Option<String>)>) {
  for item in items {
    map.insert(item.id.clone(), (item.href.clone(), item.fragment.clone()));
    collect_toc_targets(&item.children, map);
  }
}

fn find_toc_id_for_href(items: &[TocItem], href: &str) -> Option<String> {
  for item in items {
    if item.href == href && item.fragment.is_none() {
      return Some(item.id.clone());
    }
    if let Some(found) = find_toc_id_for_href(&item.children, href) {
      return Some(found);
    }
  }
  items.iter().find(|i| i.href == href).map(|i| i.id.clone())
}
