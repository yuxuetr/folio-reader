# `dioxus-ui` Bidirectional Optimization Feedback (`FB-reader`)

Tracks concrete defects and ergonomics gaps discovered while building `epub-reader` on top of `dxui 0.8.0` (`dioxus-shadcn 0.8.0`) in source-copy mode. Run `dxui diff` at any time to inspect exact upstreamable patches.

## Tracked Items

### `FB-reader-01` — `PopoverContent` / `anchored_overlay` virtual rect anchoring & reactive repositioning
- **Status**: Implemented in `src/components/ui/{anchored_overlay,popover}.rs` (verified by SSR test; diffable via `dxui diff popover`)
- **Upstream files**: `crates/dioxus-shadcn/src/anchored_overlay.rs`, `crates/dioxus-shadcn/src/popover.rs`
- **Problem**: `PopoverContent` hardcodes `anchor_id: Some(root.trigger_id())` and `anchored_overlay` only supports a zero-size `anchor_point: Option<(f64, f64)>`. Additionally, `use_anchored_overlay` early-returns when `open` stays `true`, so moving a text selection while the floating toolbar is already open does not reposition the popover.
- **Implemented Fix**: Added `anchor_rect: Option<(f64, f64, f64, f64)>` to `AnchoredPlacement` and `PopoverContent`, shared `Rc<Script>` to stream live rect updates while open without restarting the script, and added `MutationObserver` relevance guard (`type === "attributes" || removedNodes.length > 0`).

### `FB-reader-02` — `TreeItem` branch chevron toggle vs. row selection
- **Status**: Implemented in `src/components/ui/tree.rs` (verified by SSR test; diffable via `dxui diff tree`)
- **Upstream files**: `crates/dioxus-shadcn/src/tree.rs`
- **Problem**: Clicking anywhere on a branch `TreeItem` row both selects the item and toggles its expanded state. In hierarchical document outlines (like EPUB TOCs), clicking a parent chapter title should navigate/select it without unexpectedly collapsing its subchapters, while clicking the chevron toggles expansion.
- **Implemented Fix**: Wrapped the chevron SVG in an independent click target calling `event.stop_propagation()`, and added `#[props(default = true)] toggle_on_select: bool` to `Tree` (default preserves backward compatibility; `false` cleanly decouples outline navigation from expand/collapse).

### `FB-reader-03` — `ResizableHandle` `on_resize_commit` & `MutationObserver` `removedNodes` guard
- **Status**: Implemented in `src/components/ui/resizable.rs` (verified by SSR test; diffable via `dxui diff resizable`)
- **Upstream files**: `crates/dioxus-shadcn/src/resizable.rs`
- **Problem**: Unlike `Slider` (RFC 0083 `FB-studio-05`), `ResizableHandle` fires `on_resize` on every pointermove without a pointer-release commit callback (`on_resize_commit`), and its disconnect `MutationObserver` wakes on every DOM insertion in `document.documentElement` without checking `removedNodes.length > 0`.
- **Implemented Fix**: Mirrored RFC 0083's pattern: emits `["change", target]` on `pointermove` and `["commit", lastTarget]` on `pointerup`/`pointercancel` (plus keyboard resize), and guards `MutationObserver` with `records.some((r) => r.removedNodes.length > 0)`.

### `FB-reader-04` — `dxui init` invokes online `cargo metadata` even in source-copy apps
- **Status**: Observed during Task 1 scaffolding
- **Upstream files**: `crates/dioxus-shadcn-cli/src/main.rs` (crate source detection in `init_command`)
- **Problem**: Running `dxui init` in a freshly created source-copy app (whose `Cargo.toml` does NOT declare `dioxus-shadcn`) still invokes `cargo metadata` without `--offline` or a pre-check on `Cargo.toml`. When offline or before `Cargo.lock` exists / crates are unpacked, `dxui init` fails with a crates.io network error and aborts initialization. It also fails if `Cargo.toml` exists before `src/main.rs` is created.
- **Proposed Fix**: Inspect `Cargo.toml` for a `dioxus-shadcn` dependency (or try `cargo metadata --offline --no-deps` first) before attempting full `cargo metadata` resolution, and fall back gracefully to source-copy mode when `dioxus-shadcn` is not a dependency.

### `FB-reader-05` — Rust 1.100 Edition 2024 `clippy::collapsible_if` in generated UI templates
- **Status**: Observed during Task 7 Clippy verification
- **Upstream files**: `crates/dioxus-shadcn-cli/templates/{dialog_labels,slider,resizable}.rs`
- **Problem**: Under Rust 1.100 (`edition = "2024"`), `cargo clippy -- -D warnings` flags nested `if let` blocks inside copied `dxui` templates (`dialog_labels.rs`, `slider.rs`, `resizable.rs`) as `clippy::collapsible_if`.
- **Proposed Fix**: Collapse nested `if` / `if let` chains (or allow `clippy::collapsible_if` in `src/components/ui/mod.rs` header alongside `dead_code, unused_imports`) so source-copy consumers can keep `-D warnings` enabled in CI.

### `FB-reader-06` — `class_merge` logs every expected override (and no-op identical tokens) at `DEBUG` level
- **Status**: Implemented in `src/components/ui/class_merge.rs` (diffable via `dxui diff`)
- **Upstream files**: `crates/dioxus-shadcn-core/src/class_merge.rs`, `crates/dioxus-shadcn-cli/templates/class_merge.rs`
- **Problem**: `dx serve` enables `DEBUG` tracing by default, so `merge_classes` prints 20+ startup lines for routine layout overrides (`p-4 replaces p-6`) and even no-op identical tokens (`w-72 replaces w-72`, `h-full replaces h-full`).
- **Implemented Fix**: Skip logging when `*replacement == *token`, emit routine replacements at `tracing::trace!`, and keep `tracing::debug!` strictly for unclassified user tokens.



