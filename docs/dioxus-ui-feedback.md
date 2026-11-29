# `dioxus-ui` Bidirectional Optimization Feedback (`FB-reader`)

Tracks concrete defects and ergonomics gaps discovered while building `folio-reader` on top of `dioxus-shadcn` in source-copy mode. All six items were accepted upstream in **`dioxus-ui` RFC 0084 (`0.9.0`)** and synced back into `src/components/ui/`.

## Tracked Items

### `FB-reader-01` — `PopoverContent` / `anchored_overlay` virtual rect anchoring & reactive repositioning
- **Status**: Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced to `src/components/ui/{anchored_overlay,popover}.rs`
- **Upstream files**: `crates/dioxus-shadcn/src/anchored_overlay.rs`, `crates/dioxus-shadcn/src/popover.rs`
- **Problem**: `PopoverContent` hardcoded `anchor_id: Some(root.trigger_id())` and `anchored_overlay` only supported a zero-size `anchor_point: Option<(f64, f64)>`. Additionally, `use_anchored_overlay` early-returned when `open` stayed `true`, so moving a text selection while the floating toolbar was already open did not reposition the popover.
- **Resolution**: Added `anchor_rect: Option<(f64, f64, f64, f64)>` to `AnchoredPlacement` and `PopoverContent`, shared `Rc<Script>` to stream live rect updates while open without restarting listeners, and added `MutationObserver` relevance guard (`type === "attributes" || removedNodes.length > 0`).

### `FB-reader-02` — `TreeItem` branch chevron toggle vs. row selection
- **Status**: Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced to `src/components/ui/tree.rs`
- **Upstream files**: `crates/dioxus-shadcn/src/tree.rs`
- **Problem**: Clicking anywhere on a branch `TreeItem` row both selected the item and toggled its expanded state. In hierarchical document outlines (like EPUB TOCs), clicking a parent chapter title should navigate/select it without unexpectedly collapsing its subchapters, while clicking the chevron toggles expansion.
- **Resolution**: Wrapped the chevron SVG in an independent click target (`data-dxui-tree-chevron`) calling `event.stop_propagation()`, and added `#[props(default = true)] toggle_on_select: bool` to `Tree` (backed by `CopyValue<bool>`).

### `FB-reader-03` — `ResizableHandle` `on_resize_commit` & `MutationObserver` `removedNodes` guard
- **Status**: Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced to `src/components/ui/resizable.rs`
- **Upstream files**: `crates/dioxus-shadcn/src/resizable.rs`
- **Problem**: Unlike `Slider` (RFC 0083 `FB-studio-05`), `ResizableHandle` fired `on_resize` on every `pointermove` without a pointer-release commit callback (`on_resize_commit`), and its disconnect `MutationObserver` woke on every DOM insertion in `document.documentElement` without checking `removedNodes.length > 0`.
- **Resolution**: Emits `["change", target]` on `pointermove` and `["commit", lastTarget]` on `pointerup`/`pointercancel` (plus keyboard resize), and guards `MutationObserver` with `records.some((record) => record.removedNodes.length > 0)`.

### `FB-reader-04` — `dxui init` invokes online `cargo metadata` even in source-copy apps
- **Status**: Landed in `dioxus-ui 0.9.0` (RFC 0084)
- **Upstream files**: `crates/dioxus-shadcn-cli/src/main.rs`
- **Problem**: Running `dxui init` in a freshly created source-copy app (whose `Cargo.toml` does not declare `dioxus-shadcn`) still invoked full `cargo metadata` without checking manifests first, failing offline or before `src/main.rs` existed.
- **Resolution**: Skips online `cargo metadata` when local manifests and `Cargo.lock` do not reference `dioxus-shadcn`.

### `FB-reader-05` — Rust 1.100 Edition 2024 `clippy::collapsible_if` in generated UI templates
- **Status**: Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced to `src/components/ui/{dialog_labels,slider,resizable}.rs`
- **Upstream files**: `crates/dioxus-shadcn-cli/templates/{dialog_labels,slider,resizable,calendar,menu,pagination,sidebar}.rs`
- **Problem**: Under Rust 1.100 (`edition = "2024"`), `cargo clippy -- -D warnings` flagged nested `if`/`if let` blocks inside copied templates.
- **Resolution**: Collapsed nested `if` / `if let` chains across crate and CLI templates; `cargo clippy --all-targets -- -D warnings` now passes cleanly with zero warnings.

### `FB-reader-06` — `class_merge` logs routine overrides and no-op identical tokens at `DEBUG` level
- **Status**: Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced to `src/components/ui/class_merge.rs`
- **Upstream files**: `crates/dioxus-shadcn-core/src/class_merge.rs`, `crates/dioxus-shadcn-cli/templates/class_merge.rs`
- **Problem**: `dx serve` enables `DEBUG` tracing by default, so `merge_classes` printed 20+ startup lines for routine layout overrides (`p-4` replaces `p-6`) and no-op identical tokens (`w-72` replaces `w-72`).
- **Resolution**: Skips logging identical token replacements, lowers distinct replacements to `tracing::trace!`, and reserves `tracing::debug!` for unclassified user tokens.
