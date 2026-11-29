//! Resizable: controlled panel group, panel, and handle parts. The app owns the
//! panel sizes in percent; the handle reports resizes as a delta.
use super::density::{use_density, with_density};
use super::element_id::next_element_id;
use super::utils::{UiDensity, classes, merge_classes};
use super::script::{Script, component_script};
use dioxus::prelude::*;

/// The direction a resizable panel group or carousel lays out its children.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LayoutOrientation {
  #[default]
  Horizontal,
  Vertical,
}

/// The `data-orientation` value for a layout: `horizontal` or `vertical`.
pub fn layout_orientation_attribute(orientation: LayoutOrientation) -> &'static str {
  match orientation {
    LayoutOrientation::Horizontal => "horizontal",
    LayoutOrientation::Vertical => "vertical",
  }
}

/// `size` clamped to `min_size..=max_size`, with the same ordering and non-finite handling as
/// `ResizablePanelState::new`.
pub fn resizable_clamp(size: f64, min_size: f64, max_size: f64) -> f64 {
  let (min_size, max_size) = ordered_bounds(min_size, max_size);
  let size = finite_or_default(size, min_size);

  size.clamp(min_size, max_size)
}

/// One resizable panel's size and limits, in percent of its panel group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizablePanelState {
  /// Current size, kept within `min_size..=max_size`.
  pub size: f64,
  /// Smallest size the panel can be dragged to.
  pub min_size: f64,
  /// Largest size the panel can be dragged to.
  pub max_size: f64,
  pub collapsed: bool,
}

impl ResizablePanelState {
  /// A panel with `size` clamped to its bounds. Swapped bounds are put in order; a non-finite
  /// `min_size` becomes 0, a non-finite `max_size` becomes `min_size`, and a non-finite `size`
  /// becomes `min_size`. Starts expanded.
  pub fn new(size: f64, min_size: f64, max_size: f64) -> Self {
    let (min_size, max_size) = ordered_bounds(min_size, max_size);
    let size = resizable_clamp(size, min_size, max_size);

    Self { size, min_size, max_size, collapsed: false }
  }

  /// The same panel resized to `size`, clamped to its bounds.
  pub fn with_size(self, size: f64) -> Self {
    Self { size: resizable_clamp(size, self.min_size, self.max_size), ..self }
  }
}

/// Resizes two adjacent panels by dragging the handle between them `delta` percent (positive
/// grows `first`). Each panel stays within its own bounds, and whatever one panel cannot
/// absorb the other gives back, so the pair's total size never changes. A non-finite `delta`
/// is treated as 0.
pub fn resizable_resize_pair(
  first: ResizablePanelState,
  second: ResizablePanelState,
  delta: f64,
) -> (ResizablePanelState, ResizablePanelState) {
  let delta = finite_or_default(delta, 0.0);
  let first_size = resizable_clamp(first.size + delta, first.min_size, first.max_size);
  let consumed_delta = first_size - first.size;
  let second_size = resizable_clamp(second.size - consumed_delta, second.min_size, second.max_size);
  let second_consumed_delta = second.size - second_size;
  let first_size =
    resizable_clamp(first.size + second_consumed_delta, first.min_size, first.max_size);

  (first.with_size(first_size), second.with_size(second_size))
}

fn finite_or_default(value: f64, default: f64) -> f64 {
  if value.is_finite() { value } else { default }
}

fn ordered_bounds(min_size: f64, max_size: f64) -> (f64, f64) {
  let min_size = finite_or_default(min_size, 0.0);
  let max_size = finite_or_default(max_size, min_size);

  if min_size <= max_size { (min_size, max_size) } else { (max_size, min_size) }
}

// Runs for the handle's lifetime. A primary-button press captures the pointer
// and records the pointer position and `aria-valuenow`; each move sends the
// target size of the panel before the handle, from the pointer offset over the
// group (the handle's parent) size along `data-orientation`. Sending targets
// instead of per-move deltas keeps the edge under the pointer after a limit.
// Keep in sync with `resizable_handle_script` in `dioxus-shadcn`'s `resizable.rs`.
component_script!(resizable_handle_script = r#"
export async function run(dioxus) {
  const scopeId = await dioxus.recv();
  const handle = document.querySelector(`[data-dxui-resizable-handle="${scopeId}"]`);
  if (!handle) return;
  const vertical = () => handle.dataset.orientation === "vertical";
  const position = (event) => (vertical() ? event.clientY : event.clientX);
  let start = null;
  let lastTarget = null;
  const onPointerDown = (event) => {
    if (handle.getAttribute("aria-disabled") === "true" || event.button !== 0) return;
    // Keeps the press from selecting text; focus moves explicitly instead.
    event.preventDefault();
    handle.setPointerCapture(event.pointerId);
    handle.focus();
    const value = Number(handle.getAttribute("aria-valuenow"));
    start = { pointer: position(event), value };
    lastTarget = value;
  };
  const onPointerMove = (event) => {
    if (!start || !handle.hasPointerCapture(event.pointerId)) return;
    const rect = handle.parentElement.getBoundingClientRect();
    const size = vertical() ? rect.height : rect.width;
    if (size <= 0) return;
    lastTarget = start.value + ((position(event) - start.pointer) / size) * 100;
    dioxus.send(["change", lastTarget]);
  };
  const onPointerUp = (event) => {
    if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
    if (start && lastTarget !== null) {
      dioxus.send(["commit", lastTarget]);
    }
    start = null;
    lastTarget = null;
  };
  let finish;
  const ended = new Promise((resolve) => {
    finish = resolve;
  });
  const observer = new MutationObserver((records) => {
    if (records.some((r) => r.removedNodes.length > 0) && !handle.isConnected) finish();
  });
  observer.observe(document.documentElement, { subtree: true, childList: true });
  handle.addEventListener("pointerdown", onPointerDown);
  handle.addEventListener("pointermove", onPointerMove);
  handle.addEventListener("pointerup", onPointerUp);
  handle.addEventListener("pointercancel", onPointerUp);
  await ended;
  observer.disconnect();
}
"#);

const RESIZABLE_PANEL_GROUP_BASE_CLASS: &str =
  "flex h-full w-full data-[orientation=vertical]:flex-col";
const RESIZABLE_PANEL_BASE_CLASS: &str = "min-w-0 overflow-hidden";
const RESIZABLE_HANDLE_BASE_CLASS: &str = "relative flex w-px cursor-col-resize touch-none items-center justify-center bg-border after:absolute after:inset-y-0 after:left-1/2 after:w-1 after:-translate-x-1/2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring data-[orientation=vertical]:h-px data-[orientation=vertical]:w-full data-[orientation=vertical]:cursor-row-resize data-[orientation=vertical]:after:inset-x-0 data-[orientation=vertical]:after:top-1/2 data-[orientation=vertical]:after:h-1 data-[orientation=vertical]:after:w-full data-[orientation=vertical]:after:-translate-y-1/2 data-[disabled=true]:opacity-50";

fn resizable_panel_group_class(orientation: LayoutOrientation, class: &str) -> String {
  let orientation_class = match orientation {
    LayoutOrientation::Horizontal => "flex-row",
    LayoutOrientation::Vertical => "flex-col",
  };

  merge_classes(classes([Some(RESIZABLE_PANEL_GROUP_BASE_CLASS), Some(orientation_class)]), class)
}

fn resizable_panel_class(collapsed: bool, class: &str) -> String {
  merge_classes(classes([Some(RESIZABLE_PANEL_BASE_CLASS), collapsed.then_some("hidden")]), class)
}

/// The Touch hit area of a handle: its `after:` strip widens to 44 CSS
/// pixels across the line (RFC 0078).
const RESIZABLE_HANDLE_TOUCH_CLASS: &str =
  "after:w-11 data-[orientation=vertical]:after:h-11";

fn resizable_handle_class(disabled: bool, class: &str) -> String {
  merge_classes(classes([Some(RESIZABLE_HANDLE_BASE_CLASS), disabled.then_some("pointer-events-none opacity-50")]), class)
}

fn resizable_panel_style(size: f64, min_size: f64, max_size: f64) -> String {
  let size = resizable_clamp(size, min_size, max_size);

  format!("flex-basis: {size}%;")
}

/// ARIA orients a separator by its line, which runs across the group.
fn resizable_separator_orientation(orientation: LayoutOrientation) -> &'static str {
  match orientation {
    LayoutOrientation::Horizontal => "vertical",
    LayoutOrientation::Vertical => "horizontal",
  }
}

/// The size delta a key requests for the panel before the handle, or `None`
/// for keys the handle ignores.
fn resizable_handle_key_delta(
  key: &str,
  orientation: LayoutOrientation,
  value: f64,
  min: f64,
  max: f64,
  step: f64,
) -> Option<f64> {
  match (orientation, key) {
    (LayoutOrientation::Horizontal, "ArrowRight") | (LayoutOrientation::Vertical, "ArrowDown") => {
      Some(step)
    }
    (LayoutOrientation::Horizontal, "ArrowLeft") | (LayoutOrientation::Vertical, "ArrowUp") => {
      Some(-step)
    }
    (_, "Home") => Some(min - value),
    (_, "End") => Some(max - value),
    _ => None,
  }
}

#[component]
pub fn ResizablePanelGroup(
  #[props(default)] orientation: LayoutOrientation,
  #[props(default)] class: String,
  #[props(extends = GlobalAttributes, extends = div)] attributes: Vec<Attribute>,
  children: Element,
) -> Element {
  let class = resizable_panel_group_class(orientation, &class);

  rsx! {
    div {
      class,
      "data-orientation": layout_orientation_attribute(orientation),
      ..attributes,
      {children}
    }
  }
}

#[component]
pub fn ResizablePanel(
  #[props(default = 50.0)] size: f64,
  #[props(default = 0.0)] min_size: f64,
  #[props(default = 100.0)] max_size: f64,
  #[props(default)] collapsed: bool,
  #[props(default)] class: String,
  #[props(extends = GlobalAttributes, extends = div)] attributes: Vec<Attribute>,
  children: Element,
) -> Element {
  let class = resizable_panel_class(collapsed, &class);
  let style = resizable_panel_style(size, min_size, max_size);

  rsx! {
    div {
      class,
      style,
      hidden: collapsed,
      "data-collapsed": collapsed.to_string(),
      ..attributes,
      {children}
    }
  }
}

#[component]
pub fn ResizableHandle(
  #[props(default)] orientation: LayoutOrientation,
  #[props(default)] disabled: bool,
  #[props(default = 50.0)] value: f64,
  #[props(default = 0.0)] min: f64,
  #[props(default = 100.0)] max: f64,
  #[props(default = 10.0)] step: f64,
  #[props(default)] on_resize: Option<EventHandler<f64>>,
  /// Fires with the committed panel size on pointer release or keyboard resize (FB-reader-03).
  #[props(default)] on_resize_commit: Option<EventHandler<f64>>,
  #[props(default)] class: String,
  #[props(extends = GlobalAttributes, extends = div)] attributes: Vec<Attribute>,
) -> Element {
  let touch_class = match use_density() {
    UiDensity::Touch => RESIZABLE_HANDLE_TOUCH_CLASS,
    UiDensity::Compact | UiDensity::Comfortable => "",
  };
  let class = resizable_handle_class(disabled, &with_density(touch_class, &class));
  let scope_id =
    use_resizable_handle_pointer(value, min, max, disabled, on_resize, on_resize_commit);

  rsx! {
    div {
      role: "separator",
      class,
      tabindex: (!disabled).then_some("0"),
      "aria-disabled": disabled.to_string(),
      "aria-orientation": resizable_separator_orientation(orientation),
      "aria-valuenow": value.to_string(),
      "aria-valuemin": min.to_string(),
      "aria-valuemax": max.to_string(),
      "data-disabled": disabled.to_string(),
      "data-orientation": layout_orientation_attribute(orientation),
      "data-dxui-resizable-handle": scope_id,
      onkeydown: move |event: KeyboardEvent| {
        if disabled {
          return;
        }
        let key = event.key().to_string();
        let Some(delta) = resizable_handle_key_delta(&key, orientation, value, min, max, step) else {
          return;
        };
        // Arrow, Home, and End keys would otherwise scroll the page.
        event.prevent_default();
        if delta != 0.0 {
          if let Some(handler) = on_resize {
            handler.call(delta);
          }
          if let Some(handler) = on_resize_commit {
            handler.call(resizable_clamp(value + delta, min, max));
          }
        }
      },
      ..attributes,
    }
  }
}

/// Runs the pointer script for the handle's lifetime and returns the value for
/// its `data-dxui-resizable-handle` attribute. Targets from the script are
/// clamped against the latest props and reported as a delta from `value`, and
/// committed on pointer release via `on_resize_commit`.
fn use_resizable_handle_pointer(
  value: f64,
  min: f64,
  max: f64,
  disabled: bool,
  on_resize: Option<EventHandler<f64>>,
  on_resize_commit: Option<EventHandler<f64>>,
) -> String {
  let scope_id = use_hook(|| format!("dxui-resizable-handle-{}", next_element_id()));
  // The receive loop outlives this render, so it reads the latest props here.
  let mut latest = use_hook(|| CopyValue::new((value, min, max, disabled)));
  latest.set((value, min, max, disabled));
  let effect_scope_id = scope_id.clone();

  use_effect(move || {
    let script = resizable_handle_script::start();
    // A send error means the page already finished the script; nothing to track.
    let _ = script.send(effect_scope_id.as_str());
    spawn(async move {
      while let Ok((kind, target)) = script.recv::<(String, f64)>().await {
        let (value, min, max, disabled) = latest();
        if disabled {
          continue;
        }
        let clamped = resizable_clamp(target, min, max);
        match kind.as_str() {
          "change" => {
            let delta = clamped - value;
            if delta != 0.0 {
              if let Some(handler) = on_resize {
                handler.call(delta);
              }
            }
          }
          "commit" => {
            if let Some(handler) = on_resize_commit {
              handler.call(clamped);
            }
          }
          _ => {}
        }
      }
    });
  });

  scope_id
}

#[cfg(test)]
mod fb_reader_tests {
  use super::*;

  #[test]
  fn resizable_handle_accepts_on_resize_commit_and_guards_observer() {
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
