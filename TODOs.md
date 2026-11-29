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
