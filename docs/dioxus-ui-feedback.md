# `dioxus-ui` Bidirectional Optimization Feedback (`FB-reader`)

Tracks concrete defects and ergonomics gaps discovered while building `epub-reader` on top of `dxui 0.8.0` (`dioxus-shadcn 0.8.0`) in source-copy mode. Run `dxui diff` at any time to inspect exact upstreamable patches.

## Tracked Items

### `FB-reader-01` — `PopoverContent` / `anchored_overlay` virtual rect anchoring & reactive repositioning
- **Status**: Planned
- **Upstream files**: `crates/dioxus-shadcn/src/anchored_overlay.rs`, `crates/dioxus-shadcn/src/popover.rs`
- **Problem**: `PopoverContent` hardcodes `anchor_id: Some(root.trigger_id())` and `anchored_overlay` only supports a zero-size `anchor_point: Option<(f64, f64)>`. Additionally, `use_anchored_overlay` early-returns when `open` stays `true`, so moving a text selection while the floating toolbar is already open does not reposition the popover.
- **Proposed Fix**: Add `anchor_rect: Option<(f64, f64, f64, f64)>` to `AnchoredPlacement` and `PopoverContent`, and resend placement updates when `anchor_rect` changes while `open == true`.

### `FB-reader-02` — `TreeItem` branch chevron toggle vs. row selection
- **Status**: Planned
- **Upstream files**: `crates/dioxus-shadcn/src/tree.rs`
- **Problem**: Clicking anywhere on a branch `TreeItem` row both selects the item and toggles its expanded state. In hierarchical document outlines (like EPUB TOCs), clicking a parent chapter title should navigate/select it without unexpectedly collapsing its subchapters, while clicking the chevron toggles expansion.
- **Proposed Fix**: Stop propagation on the chevron toggle button so clicking the chevron toggles expansion without altering selection, and add an opt-in `toggle_on_select: bool` (default `true` for backward compatibility, `false` for outline/TOC navigation).

### `FB-reader-03` — `ResizableHandle` `on_resize_commit` & `MutationObserver` `removedNodes` guard
- **Status**: Planned
- **Upstream files**: `crates/dioxus-shadcn/src/resizable.rs`
- **Problem**: Unlike `Slider` (RFC 0083 `FB-studio-05`), `ResizableHandle` fires `on_resize` on every pointermove without a pointer-release commit callback (`on_resize_commit`), and its disconnect `MutationObserver` wakes on every DOM insertion in `document.documentElement` without checking `removedNodes.length > 0`.
- **Proposed Fix**: Mirror RFC 0083's pattern: emit `commit` on `pointerup`/`pointercancel` and keyboard resize, and guard `MutationObserver` with `records.some((r) => r.removedNodes.length > 0)`.

### `FB-reader-04` — `dxui init` invokes online `cargo metadata` even in source-copy apps
- **Status**: Observed during Task 1 scaffolding
- **Upstream files**: `crates/dioxus-shadcn-cli/src/main.rs` (crate source detection in `init_command`)
- **Problem**: Running `dxui init` in a freshly created source-copy app (whose `Cargo.toml` does NOT declare `dioxus-shadcn`) still invokes `cargo metadata` without `--offline` or a pre-check on `Cargo.toml`. When offline or before `Cargo.lock` exists / crates are unpacked, `dxui init` fails with a crates.io network error and aborts initialization. It also fails if `Cargo.toml` exists before `src/main.rs` is created.
- **Proposed Fix**: Inspect `Cargo.toml` for a `dioxus-shadcn` dependency (or try `cargo metadata --offline --no-deps` first) before attempting full `cargo metadata` resolution, and fall back gracefully to source-copy mode when `dioxus-shadcn` is not a dependency.

