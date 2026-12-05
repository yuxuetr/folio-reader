//! Central EPUB reading viewport: chapter rendering, JS selection/anchor-replay bridge,
//! Mac Preview 5-color floating selection toolbar (anchored via FB-reader-01 `PopoverContent`),
//! inline note callout popover, dragged rectangular Area Box layer, and right-click ContextMenu.

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

use crate::annotation::{
  Annotation, AnnotationTarget, HighlightColor, NormalizedRect, TextAnnotationStyle,
};
use crate::components::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::components::ui::context_menu::{
  ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuLabel, ContextMenuSeparator,
  ContextMenuTrigger,
};
use crate::components::ui::overlay::{DismissBehavior, OverlayAlign, OverlaySide};
use crate::components::ui::popover::{Popover, PopoverContent};
use crate::components::ui::separator::{Separator, SeparatorOrientation};
use crate::components::ui::textarea::{Textarea, TextareaSize};
use crate::epub::css_scope::scope_css;
use crate::epub::{EPUB_ASSET_PREFIX, SearchHit, TocItem};
use crate::prefs::{CodeFont, PdfZoomMode, RenderMode};
use crate::state::{ReaderState, ReaderToolMode, use_reader_state};

const READER_BRIDGE_JS: &str = include_str!("../../assets/reader_bridge.js");
const PDF_VIEWER_JS: &str = include_str!("../../assets/pdf_viewer.js");

#[derive(Debug, Clone, PartialEq)]
enum PendingSelectionTarget {
  Epub {
    start_offset: usize,
    end_offset: usize,
    exact: String,
    prefix: String,
    suffix: String,
  },
  Pdf {
    page: usize,
    rects: Vec<NormalizedRect>,
    exact: String,
  },
}

#[derive(Debug, Clone, PartialEq)]
struct PendingSelection {
  rect: (f64, f64, f64, f64),
  target: PendingSelectionTarget,
}

#[derive(Debug, Clone, PartialEq)]
struct OpenCallout {
  ann_id: String,
  rect: (f64, f64, f64, f64),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum BridgeEvent {
  Selection {
    rect: [f64; 4],
    start_offset: usize,
    end_offset: usize,
    exact: String,
    prefix: String,
    suffix: String,
  },
  OpenAnnotation {
    id: String,
    rect: [f64; 4],
  },
  CreateAreaBox {
    block_index: usize,
    x_ratio: f64,
    y_offset_px: f64,
    width_ratio: f64,
    height_px: f64,
    snippet: String,
    rect: [f64; 4],
  },
  NavigateHref {
    href: String,
  },
  OpenExternalUrl {
    url: String,
  },
  ScrollProgress {
    ratio: f64,
  },
  Shortcut {
    action: String,
  },
  PdfLoaded {
    book_id: String,
    page_count: usize,
    title: Option<String>,
    authors: Vec<String>,
    toc: Vec<TocItem>,
  },
  PdfPageChanged {
    page: usize,
  },
  PdfError {
    message: String,
  },
  PdfSelection {
    page: usize,
    rects: Vec<NormalizedRect>,
    exact: String,
    rect: [f64; 4],
  },
  CreatePdfAreaBox {
    page: usize,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    snippet: String,
    rect: [f64; 4],
  },
  PdfSearchResults {
    #[serde(default)]
    hits: Vec<JsPdfSearchHit>,
  },
}

#[derive(Debug, Deserialize)]
struct JsPdfSearchHit {
  page: usize,
  occurrence: usize,
  snippet_before: String,
  snippet_match: String,
  snippet_after: String,
}

#[derive(Serialize)]
struct JsPdfAnnotation<'a> {
  id: &'a str,
  kind: &'static str,
  page: usize,
  color: &'static str,
  style: &'static str,
  #[serde(skip_serializing_if = "Option::is_none")]
  rects: Option<&'a [NormalizedRect]>,
  #[serde(skip_serializing_if = "Option::is_none")]
  rect: Option<NormalizedRect>,
  note: &'a str,
}

#[derive(Serialize)]
struct JsTextAnnotation<'a> {
  id: &'a str,
  color: &'static str,
  style: &'static str,
  start_offset: usize,
  end_offset: usize,
  exact: &'a str,
  prefix: &'a str,
  suffix: &'a str,
  note: &'a str,
}

#[derive(Serialize)]
struct JsAreaAnnotation<'a> {
  id: &'a str,
  color: &'static str,
  block_index: usize,
  x_ratio: f64,
  y_offset_px: f64,
  width_ratio: f64,
  height_px: f64,
  note: &'a str,
}

#[component]
pub fn ReaderPane() -> Element {
  let mut state = use_reader_state();
  let mut pending_selection = use_signal(|| None::<PendingSelection>);
  let mut open_callout = use_signal(|| None::<OpenCallout>);
  let mut note_draft = use_signal(String::new);

  // Boot the EPUB and PDF JS bridges once and listen for selection / area-box / link / PDF events.
  use_effect(move || {
    let script = format!(
      r#"{READER_BRIDGE_JS}
      {PDF_VIEWER_JS}
      window.__epubReader.attachEmitter((payload) => dioxus.send(payload));
      window.__pdfReader.attachEmitter((payload) => dioxus.send(payload));
      await new Promise(() => {{}});
      "#
    );
    let mut eval = document::eval(&script);
    spawn(async move {
      while let Ok(event) = eval.recv::<BridgeEvent>().await {
        match event {
          BridgeEvent::Selection {
            rect,
            start_offset,
            end_offset,
            exact,
            prefix,
            suffix,
          } => {
            open_callout.set(None);
            pending_selection.set(Some(PendingSelection {
              rect: (rect[0], rect[1], rect[2], rect[3]),
              target: PendingSelectionTarget::Epub {
                start_offset,
                end_offset,
                exact,
                prefix,
                suffix,
              },
            }));
          }
          BridgeEvent::OpenAnnotation { id, rect } => {
            pending_selection.set(None);
            let existing_note = state
              .annotations
              .read()
              .iter()
              .find(|a| a.id == id)
              .map(|a| a.note.clone())
              .unwrap_or_default();
            note_draft.set(existing_note);
            state.selected_annotation_id.set(Some(id.clone()));
            open_callout.set(Some(OpenCallout {
              ann_id: id,
              rect: (rect[0], rect[1], rect[2], rect[3]),
            }));
          }
          BridgeEvent::CreateAreaBox {
            block_index,
            x_ratio,
            y_offset_px,
            width_ratio,
            height_px,
            snippet,
            rect,
          } => {
            let (book_id, chapter_href, chapter_title) = current_chapter_meta(state);
            let color = (state.default_color)();
            let ann = Annotation::new_area_box(
              book_id,
              chapter_href,
              chapter_title,
              color,
              block_index,
              x_ratio,
              y_offset_px,
              width_ratio,
              height_px,
              snippet,
              String::new(),
            );
            let id = state.add_annotation(ann);
            note_draft.set(String::new());
            open_callout.set(Some(OpenCallout {
              ann_id: id,
              rect: (rect[0], rect[1], rect[2], rect[3]),
            }));
            state.notify("已创建区域标注框");
          }
          BridgeEvent::NavigateHref { href } => {
            pending_selection.set(None);
            open_callout.set(None);
            state.go_to_href(&href);
          }
          BridgeEvent::OpenExternalUrl { url } => {
            if let Err(err) = open_external_url(&url) {
              state.notify(format!("无法打开外部链接：{err}"));
            }
          }
          BridgeEvent::ScrollProgress { ratio } => {
            state.record_scroll_ratio(ratio);
          }
          BridgeEvent::Shortcut { action } => match action.as_str() {
            "toggle_search" => state.command_open.set(!(state.command_open)()),
            "open_epub" => state.open_file_picker(),
            "prev_chapter" => {
              let idx = (state.chapter_index)();
              if idx > 0 {
                pending_selection.set(None);
                open_callout.set(None);
                state.go_to_chapter(idx - 1, None);
              }
            }
            "next_chapter" => {
              let idx = (state.chapter_index)();
              let total = state.book.read().section_count();
              if idx + 1 < total {
                pending_selection.set(None);
                open_callout.set(None);
                state.go_to_chapter(idx + 1, None);
              }
            }
            "color_1" | "color_2" | "color_3" | "color_4" | "color_5" => {
              let picked = match action.as_str() {
                "color_1" => HighlightColor::Yellow,
                "color_2" => HighlightColor::Green,
                "color_3" => HighlightColor::Blue,
                "color_4" => HighlightColor::Pink,
                _ => HighlightColor::Purple,
              };
              state.default_color.set(picked);
              state.notify(format!("已切换标注色：{}", picked.label_full()));
            }
            "font_inc" => state.adjust_font_size(1.0),
            "font_dec" => state.adjust_font_size(-1.0),
            "font_reset" => state.reset_font_size(),
            "toggle_toc" => state.toggle_toc(),
            "toggle_inspector" => state.toggle_inspector(),
            "escape" => {
              if (state.active_tool)() == ReaderToolMode::AreaBox {
                state.active_tool.set(ReaderToolMode::Select);
              }
              pending_selection.set(None);
              open_callout.set(None);
            }
            _ => {}
          },
          BridgeEvent::PdfLoaded {
            book_id,
            page_count,
            title,
            authors,
            toc,
          } => {
            state.update_pdf_loaded_info(&book_id, page_count, title, authors, toc);
          }
          BridgeEvent::PdfPageChanged { page } => {
            state.record_pdf_visible_page(page);
          }
          BridgeEvent::PdfError { message } => {
            state.notify(format!("PDF 渲染错误：{message}"));
          }
          BridgeEvent::PdfSelection {
            page,
            rects,
            exact,
            rect,
          } => {
            open_callout.set(None);
            pending_selection.set(Some(PendingSelection {
              rect: (rect[0], rect[1], rect[2], rect[3]),
              target: PendingSelectionTarget::Pdf { page, rects, exact },
            }));
          }
          BridgeEvent::CreatePdfAreaBox {
            page,
            x,
            y,
            width,
            height,
            snippet,
            rect,
          } => {
            let book_id = state.book.read().metadata().id.clone();
            let color = (state.default_color)();
            let ann = Annotation::new_pdf_area(
              book_id,
              page,
              color,
              NormalizedRect {
                x,
                y,
                width,
                height,
              },
              snippet,
              String::new(),
            );
            let id = state.add_annotation(ann);
            note_draft.set(String::new());
            open_callout.set(Some(OpenCallout {
              ann_id: id,
              rect: (rect[0], rect[1], rect[2], rect[3]),
            }));
            state.notify("已创建 PDF 区域标注框");
          }
          BridgeEvent::PdfSearchResults { hits } => {
            let converted: Vec<SearchHit> = hits
              .into_iter()
              .map(|h| {
                let page = h.page.max(1);
                SearchHit {
                  chapter_index: page.saturating_sub(1),
                  chapter_title: format!("第 {page} 页"),
                  snippet_before: h.snippet_before,
                  snippet_match: h.snippet_match,
                  snippet_after: h.snippet_after,
                  occurrence_in_chapter: h.occurrence,
                }
              })
              .collect();
            state.pdf_search_hits.set(converted);
            state.pdf_searching.set(false);
          }
        }
      }
    });
  });

  // Sync active tool mode (Select vs AreaBox) & active color to both EPUB and PDF JS bridges.
  use_effect(move || {
    let tool = match (state.active_tool)() {
      ReaderToolMode::Select => "select",
      ReaderToolMode::AreaBox => "area_box",
    };
    let color = (state.default_color)().as_key();
    let _ = document::eval(&format!(
      "if (window.__epubReader) window.__epubReader.setTool({tool:?}, {color:?});
       if (window.__pdfReader) window.__pdfReader.setTool({tool:?}, {color:?});"
    ));
  });

  let mut loaded_pdf_doc_id = use_signal(|| None::<String>);

  // Load or unload the PDF.js viewer only when the active PDF document identity changes.
  // Reading `chapter_index` / `prefs` via `peek()` prevents passive page scrolling or
  // async metadata hydration (`update_pdf_loaded_info`) from cancelling and re-rendering pages.
  use_effect(move || {
    let next_pdf_id = {
      let doc = state.book.read();
      doc.is_pdf().then(|| doc.metadata().id.clone())
    };
    if *loaded_pdf_doc_id.peek() == next_pdf_id {
      return;
    }
    loaded_pdf_doc_id.set(next_pdf_id.clone());

    if let Some(doc_id) = next_pdf_id {
      let initial_page = *state.chapter_index.peek() + 1;
      let (zoom_mode, scale) = {
        let prefs = state.prefs.peek();
        let mode = match prefs.pdf_zoom_mode {
          PdfZoomMode::FitWidth => "fit_width",
          PdfZoomMode::FitPage => "fit_page",
          PdfZoomMode::Custom => "custom",
        };
        (mode, prefs.pdf_scale)
      };
      let _ = document::eval(&format!(
        "requestAnimationFrame(() => {{ if (window.__pdfReader) window.__pdfReader.loadDocument({doc_id:?}, {initial_page}, {zoom_mode:?}, {scale}); }});"
      ));
    } else {
      let _ = document::eval("if (window.__pdfReader) window.__pdfReader.unload();");
    }
  });

  // Apply PDF zoom mode / scale updates live without reloading the document.
  use_effect(move || {
    let is_pdf = state.book.read().is_pdf();
    if !is_pdf {
      return;
    }
    let prefs = state.prefs.read();
    let zoom_mode = match prefs.pdf_zoom_mode {
      PdfZoomMode::FitWidth => "fit_width",
      PdfZoomMode::FitPage => "fit_page",
      PdfZoomMode::Custom => "custom",
    };
    let scale = prefs.pdf_scale;
    let _ = document::eval(&format!(
      "if (window.__pdfReader) window.__pdfReader.setZoom({zoom_mode:?}, {scale});"
    ));
  });

  // Scroll PDF viewer on explicit page navigation (TOC click, page jump, prev/next, shortcuts).
  use_effect(move || {
    let nav_seq = (state.pdf_nav_seq)();
    if nav_seq == 0 || !state.book.read().is_pdf() {
      return;
    }
    let target_page = (state.chapter_index)() + 1;
    let _ = document::eval(&format!(
      "if (window.__pdfReader) window.__pdfReader.goToPage({target_page}, true);"
    ));
  });

  // Re-apply chapter highlights & area boxes for EPUB, or normalized page overlays for PDF.
  use_effect(move || {
    let chapter_idx = (state.chapter_index)();
    let (is_pdf, chapter_href) = {
      let book = state.book.read();
      (book.is_pdf(), book.section_href(chapter_idx))
    };
    let annotations = state.annotations.read();

    if is_pdf {
      let pdf_items: Vec<JsPdfAnnotation<'_>> = annotations
        .iter()
        .filter_map(|ann| match &ann.target {
          AnnotationTarget::PdfText { page, rects, .. } => Some(JsPdfAnnotation {
            id: &ann.id,
            kind: "pdf_text",
            page: *page,
            color: ann.color.as_key(),
            style: ann.style.as_key(),
            rects: Some(rects.as_slice()),
            rect: None,
            note: &ann.note,
          }),
          AnnotationTarget::PdfArea { page, rect, .. } => Some(JsPdfAnnotation {
            id: &ann.id,
            kind: "pdf_area",
            page: *page,
            color: ann.color.as_key(),
            style: ann.style.as_key(),
            rects: None,
            rect: Some(*rect),
            note: &ann.note,
          }),
          _ => None,
        })
        .collect();
      let pdf_json = serde_json::to_string(&pdf_items).unwrap_or_else(|_| "[]".to_string());
      let _ = document::eval(&format!(
        "requestAnimationFrame(() => {{ if (window.__pdfReader) window.__pdfReader.syncAnnotations({pdf_json}); }});"
      ));
      return;
    }

    let mut text_items = Vec::new();
    let mut area_items = Vec::new();
    for ann in annotations.iter().filter(|a| a.chapter_href == chapter_href) {
      match &ann.target {
        AnnotationTarget::TextRange {
          start_offset,
          end_offset,
          exact,
          prefix,
          suffix,
        } => {
          text_items.push(JsTextAnnotation {
            id: &ann.id,
            color: ann.color.as_key(),
            style: ann.style.as_key(),
            start_offset: *start_offset,
            end_offset: *end_offset,
            exact,
            prefix,
            suffix,
            note: &ann.note,
          });
        }
        AnnotationTarget::AreaBox {
          block_index,
          x_ratio,
          y_offset_px,
          width_ratio,
          height_px,
          ..
        } => {
          area_items.push(JsAreaAnnotation {
            id: &ann.id,
            color: ann.color.as_key(),
            block_index: *block_index,
            x_ratio: *x_ratio,
            y_offset_px: *y_offset_px,
            width_ratio: *width_ratio,
            height_px: *height_px,
            note: &ann.note,
          });
        }
        AnnotationTarget::PdfText { .. } | AnnotationTarget::PdfArea { .. } => {}
      }
    }

    let text_json = serde_json::to_string(&text_items).unwrap_or_else(|_| "[]".to_string());
    let area_json = serde_json::to_string(&area_items).unwrap_or_else(|_| "[]".to_string());

    let _ = document::eval(&format!(
      "requestAnimationFrame(() => {{ if (window.__epubReader) window.__epubReader.syncAnnotations({text_json}, {area_json}); }});"
    ));
  });

  // Lightweight active highlight class toggle without tearing down marks.
  use_effect(move || {
    let active_id = state.selected_annotation_id.read().clone();
    let active_json = serde_json::to_string(&active_id).unwrap_or_else(|_| "null".to_string());
    let _ = document::eval(&format!(
      "if (window.__epubReader) window.__epubReader.setActiveAnnotation({active_json});
       if (window.__pdfReader) window.__pdfReader.setActiveAnnotation({active_json});"
    ));
  });

  // Scroll to requested fragment after chapter change.
  use_effect(move || {
    let _chapter = (state.chapter_index)();
    let fragment = (state.pending_fragment)();
    let frag_json = serde_json::to_string(&fragment).unwrap_or_else(|_| "null".to_string());
    let _ = document::eval(&format!(
      "requestAnimationFrame(() => {{ if (window.__epubReader) window.__epubReader.scrollToFragment({frag_json}); }});"
    ));
  });

  // Scroll & pulse target annotation when jumped to from the inspector or search modal.
  use_effect(move || {
    let target = (state.scroll_to_annotation)();
    if let Some(id) = target {
      let id_json = serde_json::to_string(&id).unwrap_or_else(|_| "null".to_string());
      if state.book.read().is_pdf() {
        let page = state
          .annotations
          .read()
          .iter()
          .find(|a| a.id == id)
          .and_then(|a| a.pdf_page())
          .unwrap_or_else(|| (state.chapter_index)() + 1);
        let _ = document::eval(&format!(
          "requestAnimationFrame(() => {{ if (window.__pdfReader) window.__pdfReader.scrollToAnnotation({id_json}, {page}); }});"
        ));
      } else {
        let _ = document::eval(&format!(
          "requestAnimationFrame(() => {{ if (window.__epubReader) window.__epubReader.scrollToAnnotation({id_json}); }});"
        ));
      }
      state.scroll_to_annotation.set(None);
    }
  });

  // Scroll & flash matched phrase when jumped to from global full-text search.
  use_effect(move || {
    let target = (state.scroll_to_match)();
    if let Some((query, occ)) = target {
      let query_json = serde_json::to_string(&query).unwrap_or_else(|_| "\"\"".to_string());
      if state.book.read().is_pdf() {
        let page = (state.chapter_index)() + 1;
        let _ = document::eval(&format!(
          "requestAnimationFrame(() => {{ if (window.__pdfReader) window.__pdfReader.scrollToMatch({page}, {query_json}, {occ}); }});"
        ));
      } else {
        let _ = document::eval(&format!(
          "requestAnimationFrame(() => {{ if (window.__epubReader) window.__epubReader.scrollToMatch({query_json}, {occ}); }});"
        ));
      }
      state.scroll_to_match.set(None);
    }
  });

  // Restore saved in-chapter scroll ratio when reopening a book.
  use_effect(move || {
    let ratio = (state.restore_scroll_ratio)();
    if let Some(r) = ratio {
      let _ = document::eval(&format!(
        "requestAnimationFrame(() => {{ if (window.__epubReader) window.__epubReader.restoreScrollRatio({r}); }});"
      ));
      state.restore_scroll_ratio.set(None);
    }
  });

  let custom_scoped_css = use_memo(move || {
    let raw = state.prefs.read().custom_css.clone();
    if raw.trim().is_empty() {
      String::new()
    } else {
      scope_css(&raw, "", EPUB_ASSET_PREFIX, ".epub-chapter-body")
    }
  });

  let book = state.book.read();
  let is_pdf = book.is_pdf();
  let chapter_idx = (state.chapter_index)();
  let total_chapters = book.section_count();
  let chapter_title = book.section_title(chapter_idx);
  let chapter_html = book
    .as_epub()
    .and_then(|epub| epub.chapters.get(chapter_idx))
    .map(|c| c.sanitized_html.clone())
    .unwrap_or_default();

  let prefs = state.prefs.read().clone();
  let font_css = prefs.font_family.css_value();
  let code_font_css = prefs.code_font_css();
  let font_size = prefs.font_size_px;
  let line_height = prefs.line_height;
  let max_width = prefs.max_width_px;
  let para_spacing = prefs.paragraph_spacing_em;
  let text_indent = prefs.text_indent_em;
  let letter_spacing = prefs.letter_spacing_em;
  let text_align = prefs.text_align.css_value();
  let original_css_mode = prefs.render_mode == RenderMode::OriginalCss;
  let custom_code_font_override = prefs.code_font != CodeFont::SfMono;
  let code_font_style_rule = if !original_css_mode || custom_code_font_override {
    format!(
      ".epub-chapter-body pre, .epub-chapter-body pre *, .epub-chapter-body code, .epub-chapter-body code *, .epub-chapter-body tt, .epub-chapter-body samp, .epub-chapter-body kbd {{ font-family: {code_font_css} !important; }}"
    )
  } else {
    String::new()
  };
  let chapter_scoped_css = if original_css_mode {
    book
      .as_epub()
      .map(|epub| epub.chapter_scoped_css(chapter_idx))
      .unwrap_or_default()
  } else {
    String::new()
  };
  drop(book);
  let custom_scoped_css_str = custom_scoped_css.read().clone();

  let body_class = format!(
    "epub-chapter-body mx-auto{}{}{}",
    if original_css_mode { " epub-original-css" } else { "" },
    if prefs.code_highlight { "" } else { " epub-no-syntax" },
    if custom_code_font_override { " epub-code-font-override" } else { "" }
  );

  let tool_mode = (state.active_tool)();
  let tool_attr = match tool_mode {
    ReaderToolMode::Select => "select",
    ReaderToolMode::AreaBox => "area_box",
  };

  let body_style = format!(
    "font-family: {font_css}; font-size: {font_size}px; line-height: {line_height}; max-width: {max_width}px; --epub-code-font: {code_font_css}; --epub-para-spacing: {para_spacing}em; --epub-text-indent: {text_indent}em; --epub-letter-spacing: {letter_spacing}em; --epub-text-align: {text_align};"
  );

  // Helper closure to create a text annotation from current EPUB or PDF selection.
  let mut apply_selection = move |color: HighlightColor, style: TextAnnotationStyle, open_note: bool| {
    let Some(sel) = pending_selection.read().clone() else {
      return;
    };
    let (book_id, chapter_href, ch_title) = current_chapter_meta(state);
    let (ann, is_pdf_sel) = match sel.target {
      PendingSelectionTarget::Epub {
        start_offset,
        end_offset,
        exact,
        prefix,
        suffix,
      } => (
        Annotation::new_text(
          book_id,
          chapter_href,
          ch_title,
          color,
          style,
          start_offset,
          end_offset,
          exact,
          prefix,
          suffix,
          String::new(),
        ),
        false,
      ),
      PendingSelectionTarget::Pdf { page, rects, exact } => (
        Annotation::new_pdf_text(book_id, page, color, style, rects, exact, String::new()),
        true,
      ),
    };
    let rect = sel.rect;
    let id = state.add_annotation(ann);
    state.default_color.set(color);
    state.default_style.set(style);
    pending_selection.set(None);
    if is_pdf_sel {
      let _ = document::eval("if (window.__pdfReader) window.__pdfReader.clearSelection();");
    } else {
      let _ = document::eval("if (window.__epubReader) window.__epubReader.clearSelection();");
    }
    if open_note {
      note_draft.set(String::new());
      open_callout.set(Some(OpenCallout { ann_id: id, rect }));
    }
  };

  let selection_snapshot = pending_selection.read().clone();
  let selection_open = selection_snapshot.is_some();
  let selection_rect = selection_snapshot.as_ref().map(|s| s.rect);

  let callout_snapshot = open_callout.read().clone();
  let callout_open = callout_snapshot.is_some();
  let callout_rect = callout_snapshot.as_ref().map(|c| c.rect);
  let callout_annotation = callout_snapshot.as_ref().and_then(|c| {
    state
      .annotations
      .read()
      .iter()
      .find(|a| a.id == c.ann_id)
      .cloned()
  });

  rsx! {
    div { class: "relative flex h-full flex-col bg-background",
      // Mode hint banner when Area Box mode is active
      if tool_mode == ReaderToolMode::AreaBox {
        div { class: "flex items-center justify-between border-b border-border bg-accent/60 px-4 py-1.5 text-xs text-accent-foreground",
          span { "区域框选模式：在正文、插图或表格上拖拽鼠标画出标注框，松手即可输入批注" }
          Button {
            size: ButtonSize::Xs,
            variant: ButtonVariant::Ghost,
            onclick: move |_| state.active_tool.set(ReaderToolMode::Select),
            "退出框选 (Esc)"
          }
        }
      }

      ContextMenu {
        ContextMenuTrigger { class: "flex-1 min-h-0 overflow-hidden",
          if is_pdf {
            div { class: "flex h-full w-full flex-col overflow-hidden",
              div {
                id: "pdf-scroller",
                class: format!(
                  "pdf-viewport flex-1 min-h-0 overflow-auto{}",
                  if prefs.pdf_dark_invert { " pdf-dark-invert" } else { "" }
                ),
                div {
                  id: "pdf-pages-root",
                  class: "pdf-pages-root",
                }
              }
              // Bottom PDF navigation & zoom status bar
              div { class: "flex h-9 shrink-0 items-center justify-between border-t border-border/70 bg-background/95 px-4 text-xs text-muted-foreground",
                Button {
                  size: ButtonSize::Xs,
                  variant: ButtonVariant::Outline,
                  disabled: chapter_idx == 0,
                  onclick: move |_| {
                    if chapter_idx > 0 {
                      pending_selection.set(None);
                      open_callout.set(None);
                      state.go_to_chapter(chapter_idx - 1, None);
                    }
                  },
                  "← 上一页"
                }
                div { class: "flex items-center gap-3 tabular-nums",
                  span { "第 {chapter_idx + 1} 页 / 共 {total_chapters} 页" }
                  span { class: "text-border", "|" }
                  span {
                    match prefs.pdf_zoom_mode {
                      PdfZoomMode::FitWidth => "适应宽度".to_string(),
                      PdfZoomMode::FitPage => "适应页面".to_string(),
                      PdfZoomMode::Custom => format!("{}%", (prefs.pdf_scale * 100.0).round() as i32),
                    }
                  }
                }
                Button {
                  size: ButtonSize::Xs,
                  variant: ButtonVariant::Outline,
                  disabled: chapter_idx + 1 >= total_chapters,
                  onclick: move |_| {
                    if chapter_idx + 1 < total_chapters {
                      pending_selection.set(None);
                      open_callout.set(None);
                      state.go_to_chapter(chapter_idx + 1, None);
                    }
                  },
                  "下一页 →"
                }
              }
            }
          } else {
            div {
              id: "epub-reader-scroll",
              class: "h-full w-full overflow-y-auto px-6 py-8",
              div {
                id: "epub-chapter-stage",
                class: "epub-chapter-stage mx-auto rounded-xl border border-border/70 px-10 py-10 shadow-xs",
                style: "max-width: {max_width + 80.0}px;",
                "data-tool": tool_attr,

                // Chapter header indicator
                div { class: "mb-6 flex items-center justify-between border-b border-border/60 pb-3 text-xs text-muted-foreground",
                  span { class: "truncate font-medium", "{chapter_title}" }
                  span { class: "shrink-0 tabular-nums", "{chapter_idx + 1} / {total_chapters}" }
                }

                // Optional scoped original EPUB chapter CSS + explicit code font override + user Custom CSS
                if original_css_mode && !chapter_scoped_css.is_empty() {
                  style { dangerous_inner_html: "{chapter_scoped_css}" }
                }
                if !code_font_style_rule.is_empty() {
                  style { dangerous_inner_html: "{code_font_style_rule}" }
                }
                if !custom_scoped_css_str.is_empty() {
                  style { dangerous_inner_html: "{custom_scoped_css_str}" }
                }

                // Sanitized EPUB XHTML body (with syntax-highlighted code blocks)
                article {
                  id: "epub-chapter-body",
                  class: "{body_class}",
                  style: "{body_style}",
                  dangerous_inner_html: "{chapter_html}",
                }

                // Positioned rectangular Area Box overlay layer
                div {
                  id: "epub-area-layer",
                  class: "epub-area-layer",
                }

                // Chapter pagination footer
                div { class: "mt-12 flex items-center justify-between border-t border-border/60 pt-5",
                  Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Outline,
                    disabled: chapter_idx == 0,
                    onclick: move |_| {
                      if chapter_idx > 0 {
                        pending_selection.set(None);
                        open_callout.set(None);
                        state.go_to_chapter(chapter_idx - 1, None);
                      }
                    },
                    "← 上一章"
                  }
                  span { class: "text-xs text-muted-foreground tabular-nums",
                    "第 {chapter_idx + 1} 章，共 {total_chapters} 章"
                  }
                  Button {
                    size: ButtonSize::Sm,
                    variant: ButtonVariant::Outline,
                    disabled: chapter_idx + 1 >= total_chapters,
                    onclick: move |_| {
                      if chapter_idx + 1 < total_chapters {
                        pending_selection.set(None);
                        open_callout.set(None);
                        state.go_to_chapter(chapter_idx + 1, None);
                      }
                    },
                    "下一章 →"
                  }
                }
              }
            }
          }
        }

        // Right-click menu for quick annotation actions
        ContextMenuContent { class: "w-48",
          ContextMenuLabel { "快速标注 (Mac Preview)" }
          ContextMenuItem {
            disabled: !selection_open,
            onclick: move |_| apply_selection((state.default_color)(), TextAnnotationStyle::Highlight, false),
            "高亮背景色"
          }
          ContextMenuItem {
            disabled: !selection_open,
            onclick: move |_| apply_selection((state.default_color)(), TextAnnotationStyle::Underline, false),
            "实线下划线"
          }
          ContextMenuItem {
            disabled: !selection_open,
            onclick: move |_| apply_selection((state.default_color)(), TextAnnotationStyle::WavyUnderline, false),
            "彩色波浪线"
          }
          ContextMenuItem {
            disabled: !selection_open,
            onclick: move |_| apply_selection((state.default_color)(), TextAnnotationStyle::InlineBox, false),
            "行内文字框"
          }
          ContextMenuItem {
            disabled: !selection_open,
            onclick: move |_| apply_selection((state.default_color)(), (state.default_style)(), true),
            "添加批注框..."
          }
          ContextMenuSeparator {}
          ContextMenuItem {
            onclick: move |_| {
              let next = match (state.active_tool)() {
                ReaderToolMode::Select => ReaderToolMode::AreaBox,
                ReaderToolMode::AreaBox => ReaderToolMode::Select,
              };
              state.active_tool.set(next);
            },
            if tool_mode == ReaderToolMode::AreaBox {
              "切换回划词选择模式"
            } else {
              "进入区域矩形框选模式"
            }
          }
        }
      }

      // Floating Selection Toolbar anchored to the virtual Range rect via FB-reader-01!
      Popover {
        open: Some(selection_open),
        on_open_change: move |open: bool| {
          if !open {
            pending_selection.set(None);
          }
        },
        PopoverContent {
          anchor_rect: selection_rect,
          side: OverlaySide::Top,
          align: OverlayAlign::Center,
          side_offset: 10,
          dismiss: DismissBehavior {
            escape_key: true,
            outside_pointer: true,
            focus_outside: false,
          },
          class: "w-auto p-2 shadow-lg",
          div { class: "flex flex-col gap-2",
            // Row 1: Mac Preview 5 highlight color swatches
            div { class: "flex items-center gap-1.5",
              for color in HighlightColor::ALL {
                button {
                  key: "{color.as_key()}",
                  r#type: "button",
                  title: "{color.label_full()}",
                  class: format!(
                    "size-6 rounded-full border-2 transition-transform hover:scale-110 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring {} {}",
                    color.swatch_bg_class(),
                    if (state.default_color)() == color { "ring-2 ring-foreground ring-offset-1 ring-offset-popover" } else { "" }
                  ),
                  onclick: move |_| {
                    apply_selection(color, (state.default_style)(), false);
                  },
                }
              }
              Separator { orientation: SeparatorOrientation::Vertical, class: "mx-1 h-5" }
              Button {
                size: ButtonSize::Xs,
                variant: ButtonVariant::Secondary,
                onclick: move |_| {
                  apply_selection((state.default_color)(), (state.default_style)(), true);
                },
                "写批注"
              }
            }

            // Row 2: 4 text annotation styles
            div { class: "flex items-center gap-1",
              for style in TextAnnotationStyle::ALL {
                Button {
                  key: "{style.as_key()}",
                  size: ButtonSize::Xs,
                  variant: if (state.default_style)() == style {
                    ButtonVariant::Primary
                  } else {
                    ButtonVariant::Ghost
                  },
                  onclick: move |_| {
                    apply_selection((state.default_color)(), style, false);
                  },
                  "{style.label_zh()}"
                }
              }
            }
          }
        }
      }

      // Floating Note Callout / Edit Popover anchored to clicked highlight or Area Box via FB-reader-01!
      Popover {
        open: Some(callout_open && callout_annotation.is_some()),
        on_open_change: move |open: bool| {
          if !open {
            open_callout.set(None);
          }
        },
        PopoverContent {
          anchor_rect: callout_rect,
          side: OverlaySide::Bottom,
          align: OverlayAlign::Center,
          side_offset: 8,
          dismiss: DismissBehavior {
            escape_key: true,
            outside_pointer: true,
            focus_outside: false,
          },
          class: "w-80 p-3 shadow-lg",
          if let Some(ann) = callout_annotation {
            div { class: "flex flex-col gap-2.5",
              div { class: "flex items-center justify-between gap-2",
                span { class: "text-xs font-medium text-muted-foreground",
                  "{ann.kind_label_zh()} · {ann.color.label_zh()}色"
                }
                div { class: "flex items-center gap-1",
                  for color in HighlightColor::ALL {
                    button {
                      key: "edit-{color.as_key()}",
                      r#type: "button",
                      title: "{color.label_full()}",
                      class: format!(
                        "size-4 rounded-full border transition-transform hover:scale-110 {} {}",
                        color.swatch_bg_class(),
                        if ann.color == color { "ring-2 ring-foreground ring-offset-1 ring-offset-popover" } else { "" }
                      ),
                      onclick: {
                        let id = ann.id.clone();
                        move |_| state.update_annotation_color(&id, color)
                      },
                    }
                  }
                }
              }

              // Style switcher for text-range annotations
              if !ann.is_area_box() {
                div { class: "flex items-center gap-1",
                  for style in TextAnnotationStyle::ALL {
                    Button {
                      key: "edit-style-{style.as_key()}",
                      size: ButtonSize::Xs,
                      variant: if ann.style == style {
                        ButtonVariant::Primary
                      } else {
                        ButtonVariant::Outline
                      },
                      onclick: {
                        let id = ann.id.clone();
                        move |_| state.update_annotation_style(&id, style)
                      },
                      "{style.label_zh()}"
                    }
                  }
                }
              }

              // Note Callout editor (Cmd/Ctrl+Enter saves immediately)
              Textarea {
                size: TextareaSize::Sm,
                placeholder: "输入你的批注与思考…（⌘Enter 快捷保存）",
                value: "{note_draft}",
                class: "min-h-20 resize-y",
                on_value_change: move |val| note_draft.set(val),
                onkeydown: {
                  let id = ann.id.clone();
                  move |evt: KeyboardEvent| {
                    let mod_key = evt.modifiers().meta() || evt.modifiers().ctrl();
                    if mod_key && evt.key().to_string() == "Enter" {
                      evt.prevent_default();
                      state.update_annotation_note(&id, note_draft.read().clone());
                      open_callout.set(None);
                      state.notify("批注已保存");
                    }
                  }
                },
              }

              div { class: "flex items-center justify-between pt-1",
                Button {
                  size: ButtonSize::Xs,
                  variant: ButtonVariant::Destructive,
                  onclick: {
                    let id = ann.id.clone();
                    move |_| {
                      state.delete_annotation(&id);
                      open_callout.set(None);
                    }
                  },
                  "删除"
                }
                div { class: "flex items-center gap-1.5",
                  Button {
                    size: ButtonSize::Xs,
                    variant: ButtonVariant::Ghost,
                    onclick: move |_| open_callout.set(None),
                    "取消"
                  }
                  Button {
                    size: ButtonSize::Xs,
                    variant: ButtonVariant::Primary,
                    onclick: {
                      let id = ann.id.clone();
                      move |_| {
                        state.update_annotation_note(&id, note_draft.read().clone());
                        open_callout.set(None);
                        state.notify("批注已保存");
                      }
                    },
                    "保存批注"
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

fn open_external_url(url: &str) -> std::io::Result<()> {
  let trimmed = url.trim();
  if !(trimmed.starts_with("http://")
    || trimmed.starts_with("https://")
    || trimmed.starts_with("mailto:"))
  {
    return Err(std::io::Error::new(
      std::io::ErrorKind::InvalidInput,
      "unsupported external URL scheme",
    ));
  }
  #[cfg(target_os = "macos")]
  {
    std::process::Command::new("open").arg(trimmed).spawn()?;
    Ok(())
  }
  #[cfg(target_os = "linux")]
  {
    std::process::Command::new("xdg-open").arg(trimmed).spawn()?;
    Ok(())
  }
  #[cfg(target_os = "windows")]
  {
    std::process::Command::new("cmd")
      .args(["/C", "start", "", trimmed])
      .spawn()?;
    Ok(())
  }
}

fn current_chapter_meta(state: ReaderState) -> (String, String, String) {
  let book = state.book.read();
  let idx = (state.chapter_index)();
  (
    book.metadata().id.clone(),
    book.section_href(idx),
    book.section_title(idx),
  )
}
