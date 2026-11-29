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
