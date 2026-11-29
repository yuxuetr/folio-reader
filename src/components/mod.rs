pub mod annotation_panel;
pub mod app_shell;
pub mod reader_pane;
pub mod toc_sidebar;
pub mod typography_popover;
pub mod ui;

#[cfg(test)]
mod rfc_0084_ui_tests {
  use dioxus::prelude::*;

  use super::ui::popover::{Popover, PopoverContent};
  use super::ui::resizable::{ResizableHandle, ResizablePanel, ResizablePanelGroup};
  use super::ui::tree::{Tree, TreeItem};

  #[test]
  fn popover_content_supports_virtual_anchor_rect_without_trigger() {
    fn app() -> Element {
      rsx! {
        Popover {
          open: Some(true),
          PopoverContent {
            anchor_rect: Some((120.0, 240.0, 80.0, 20.0)),
            "Selection toolbar"
          }
        }
      }
    }
    let mut dom = VirtualDom::new(app);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    assert!(html.contains("Selection toolbar"), "{html}");
    assert!(html.contains(r#"data-state="open""#), "{html}");
    assert!(html.contains("data-dxui-anchored"), "{html}");
  }

  #[test]
  fn tree_renders_independent_chevron_toggle_when_toggle_on_select_is_false() {
    fn app() -> Element {
      rsx! {
        Tree {
          toggle_on_select: false,
          default_expanded: vec!["ch1".to_string()],
          default_selected: "ch1",
          TreeItem {
            value: "ch1",
            group: rsx! {
              TreeItem { value: "ch1-1", "Section 1.1" }
            },
            "Chapter 1"
          }
        }
      }
    }
    let mut dom = VirtualDom::new(app);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    assert!(html.contains("data-dxui-tree-chevron"), "{html}");
    assert!(html.contains("Chapter 1"), "{html}");
    assert!(html.contains("Section 1.1"), "{html}");
  }

  #[test]
  fn resizable_handle_accepts_on_resize_commit() {
    fn app() -> Element {
      rsx! {
        ResizablePanelGroup {
          ResizablePanel { size: 25.0, "Left" }
          ResizableHandle {
            value: 25.0,
            min: 15.0,
            max: 45.0,
            on_resize: move |_| {},
            on_resize_commit: move |_| {},
          }
          ResizablePanel { size: 75.0, "Right" }
        }
      }
    }
    let mut dom = VirtualDom::new(app);
    dom.rebuild_in_place();
    let html = dioxus_ssr::render(&dom);

    assert!(html.contains(r#"role="separator""#), "{html}");
    assert!(html.contains(r#"aria-valuenow="25""#), "{html}");
  }
}
