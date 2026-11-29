# TODOs: epub-reader

## Phase 1: Foundation & Core Engine

- [x] **Task 1** *(DONE)*: Scaffold Dioxus 0.7 Desktop project, `dxui` source-copy components, and Tailwind v4 stylesheet wiring (`Cargo.toml`, `Dioxus.toml`, `assets/dioxus-shadcn.css`, `src/components/ui/`)
- [x] **Task 2** *(DONE)*: Implement EPUB 2/3 parser, XHTML sanitizer, relative resource/link rewriter, and built-in bilingual demo EPUB with unit tests (`src/epub/`)
- [x] **Task 3** *(DONE)*: Implement annotation data model, Mac Preview 5-color palette, atomic JSON store, and Markdown exporter with unit tests (`src/annotation/`)

## Phase 2: `dioxus-ui` Bidirectional Enhancements & Reader Core

- [x] **Task 4** *(DONE)*: Enhance copied `dxui` components (`anchored_overlay`/`popover` virtual rect anchoring, `tree` chevron-vs-select toggle, `resizable` commit & observer guard) with tests and feedback log updates
- [x] **Task 5** *(DONE)*: Build EPUB reading viewport, custom asset handler, JS selection/anchor-replay/area-box bridge, Mac Preview CSS styles, and floating annotation toolbar + note callout (`assets/reader.css`, `assets/reader_bridge.js`, `src/components/reader_pane.rs`)

## Phase 3: Full Desktop Workstation UI & Verification

- [x] **Task 6** *(DONE)*: Build three-pane desktop shell (`app_shell.rs`), nested TOC sidebar (`toc_sidebar.rs`), annotation inspector & filter panel (`annotation_panel.rs`), typography/theme popover (`typography_popover.rs`), and native file open/export
- [x] **Task 7** *(DONE)*: Run full test suite, desktop build verification, `dxui diff` report, and finalize `docs/dioxus-ui-feedback.md`

## Phase 4: Dual Render Mode, Syntax Highlighting & Typography Preferences

- [x] **Task 8** *(DONE)*: Align `dioxus` to 0.7.11 and fix `FB-reader-06` (`class_merge.rs` debug log noise) with tests and feedback log update *(Note: crates.io latest `dioxus` is 0.7.10; `dx 0.7.11` is CLI-only hotfix)*
- [x] **Task 9** *(DONE)*: Implement EPUB original CSS extraction & `.epub-chapter-body` selector scoping (`src/epub/css_scope.rs`) for Dual Render Mode (Reflowed vs Original CSS)
- [x] **Task 10** *(DONE)*: Implement zero-dependency Rust-side code block syntax highlighter (`src/epub/highlight.rs`) with language auto-detection & Light/Sepia/Dark token palettes
- [x] **Task 11** *(DONE)*: Add rich typography controls (paragraph spacing, CJK first-line indent, letter spacing, alignment, render mode, syntax toggle, custom CSS, last-opened directory) with atomic preference persistence (`src/prefs.rs`) and full verification

## Phase 5: Polish, Rebrand (`folio-reader`) & GitHub Release

- [x] **Task 12** *(DONE)*: Rebrand crate/app to `folio-reader` (Folio), add MIT `LICENSE`, data-dir fallback migration, and Apple Books directory-packaged `.epub` support (`src/epub/parser.rs`)
- [x] **Task 13** *(DONE)*: Add Recent Books `Dropdown` + startup auto-resume, desktop shortcuts (`⌘O`/`⌘1-5`/`⌘[`/`⌘]`), 3s auto-dismiss toast, and one-click Markdown quote copy
- [x] **Task 14** *(DONE)*: Write polished bilingual `README.md` & `README.zh-CN.md` (with Mermaid architecture diagram & shortcuts), rebuild Tailwind v4 CSS, and run full test + desktop bundle verification
- [x] **Task 15** *(DONE)*: Merge `feat/epub-reader-mvp` to `main`, create public GitHub repo `folio-reader`, push code, and configure About description & topics

## Phase 6: Batch 1 — Memory Optimization, Core Stability & Search Upgrade

- [x] **Task 16** *(DONE)*: Optimize memory & EPUB loading — share `Arc<EpubBook>` across UI and asset handler, drop unused `SpineChapter.raw_html`, cache external chapter CSS scoping, memoize `custom_css`, and load EPUBs asynchronously via `spawn_blocking` (`src/epub/`, `src/state.rs`, `src/main.rs`, `src/components/reader_pane.rs`)
- [x] **Task 17** *(DONE)*: Stabilize `book_id` & optimize annotation DOM replay — remove path-length dependence from `book_id`, expand HTML entity decoding, decouple active-annotation highlight (`setActiveAnnotation`) from full `<mark>` rebuild, remove 60ms jump race, and reuse text-node walks for non-overlapping marks (`src/epub/parser.rs`, `src/epub/sanitize.rs`, `assets/reader_bridge.js`, `src/components/reader_pane.rs`)
- [x] **Task 18** *(DONE)*: Upgrade full-text & annotation search — fix `EpubBook::search` UTF-8 lowercase offset alignment with match-highlight spans, add unified `Cmd+K` search across chapter content and annotations/notes, add chapter jump-and-flash `scrollToMatch`, and upgrade annotation panel search with scope toggle, match highlights, and clear-filters (`src/epub/mod.rs`, `assets/reader_bridge.js`, `assets/reader.css`, `src/components/app_shell.rs`, `src/components/annotation_panel.rs`)
- [x] **Task 19** *(DONE)*: Persist in-chapter scroll progress & ordered Markdown export — save/restore per-book `last_scroll_ratio` with throttled scroll reporting, export Markdown ordered by book spine and in-chapter position, and default filename to sanitized book title (`src/annotation/store.rs`, `src/state.rs`, `assets/reader_bridge.js`, `src/components/annotation_panel.rs`)

## Phase 7: Batch 2 — Desktop Ergonomics, Shortcuts & Release Slimming

- [x] **Task 20** *(DONE)*: Support drag-and-drop EPUB opening & external browser links — handle `WindowEvent::DroppedFile` in `main.rs` and intercept `http(s)://`/`mailto:` links in `reader_bridge.js` to open via system default browser (`src/main.rs`, `assets/reader_bridge.js`, `src/components/reader_pane.rs`)
- [x] **Task 21** *(DONE)*: Add reliable global shortcuts, layout persistence & undo delete — bind `window`-level shortcuts (`⌘K`/`⌘O`/`⌘[`/`⌘]`/`⌘1-5`/`⌘+`/`⌘-`/`⌘0`/`⌘\`/`⌘⇧\`/`⌘Enter` note save) skipping form inputs, persist sidebar visibility & panel widths in `ReaderPrefs`, surface disk-save errors, and add 3s Toast Undo for deleted annotations (`src/prefs.rs`, `src/state.rs`, `assets/reader_bridge.js`, `src/components/app_shell.rs`, `src/components/reader_pane.rs`, `src/components/annotation_panel.rs`)
- [x] **Task 22** *(DONE)*: Polish cover thumbnail, dark original-CSS readability & release slimming — render optional book cover thumbnail in `TocSidebar`, add dark-mode readability safeguards for `.epub-original-css`, configure `[profile.release]` (`lto = "thin"`, `strip = true`), and verify tests, Clippy, and macOS bundle (`src/components/toc_sidebar.rs`, `assets/reader.css`, `Cargo.toml`, `scripts/install-macos.sh`)

## Phase 8: Batch 1 — PDF Core Engine, Streaming & Viewport

- [x] **Task 23** *(DONE)*: Vendor minimal offline PDF.js (`pdf.min.mjs`, `pdf.worker.min.mjs`) & compressed `cmaps.zip`, add `src/pdf/` (`PdfDoc`, stable fingerprint, HTTP Range reader, cmap zip reader) and `BookDocument::{Epub, Pdf}` unification (`assets/pdfjs/`, `src/pdf/`, `src/state.rs`, `src/main.rs`)
- [x] **Task 24** *(DONE)*: Build virtualized PDF.js viewer (`assets/pdf_viewer.js`, `assets/reader.css`), `/pdf-res/` custom protocol with `206 Partial Content` Range streaming, PDF zoom/dark-filter controls in `TypographyPopover`, and PDF outline/page navigation in `TocSidebar` & `AppShell`

## Phase 9: Batch 2 — PDF Annotations, Unified Search, Export & Packaging

- [x] **Task 25** *(DONE)*: Extend `AnnotationTarget` with `PdfText` & `PdfArea` normalized-rect anchors, wire Mac Preview 5-color highlights/underlines/wavy/inline-box/area-box/callout replay in PDF pages, and support page-ordered Markdown export (`src/annotation/`, `assets/pdf_viewer.js`, `src/components/reader_pane.rs`, `src/components/annotation_panel.rs`)
- [ ] **Task 26** *(TODO)*: Add unified `Cmd+K` PDF full-text & annotation search with jump-to-page match flash, `.pdf` file picker / drag-drop / CLI / macOS `Info.plist` Open-With support, update READMEs, and verify tests, Clippy & release bundle size
