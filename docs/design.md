# EPUB Reader Architecture & Design (`epub-reader`)

## 1. Goals & Scope

Build a macOS-first Rust Desktop EPUB reader (`dioxus-desktop` 0.7) featuring:
- Standard EPUB 2 / EPUB 3 parsing (metadata, nested TOC from `nav.xhtml` / `toc.ncx`, spine ordering, embedded images/CSS/cover).
- Native reading viewport with customizable typography (font family, font size, line height, content width) and themes (Light / Sepia / Dark).
- Rich annotation system with **Mac Preview 5-color palette** (Yellow, Green, Blue, Pink, Purple):
  - **Text Highlights** (background highlight)
  - **Solid Underline**
  - **Wavy Underline** (crisp SVG wave rendering, avoiding WKWebView native wavy artifacts)
  - **Inline Text Box** (rounded bordered highlight around selected text)
  - **Note Callout / Margin Notes** (attach rich notes to any text or area annotation, synced between inline badge/popover and right inspector panel)
  - **Area Box Annotation** (drag-to-draw rectangular callout box over text, figures, formulas, or tables, anchored to block elements so it tracks reflow)
- Local persistence per book (`~/.local/share/epub-reader/annotations/<book-hash>.json`) with atomic writes and Markdown export.
- UI built via **`dxui` source-copy mode** from `~/arch/dioxus-ui` (`dioxus-shadcn` 0.8.0), serving as a live bidirectional optimization loop tracked via `dxui diff` and `docs/dioxus-ui-feedback.md`.

## 2. Module Architecture

```text
src/
├─ main.rs                   # Desktop window config, epub:// asset handler, root App
├─ state.rs                  # ReaderState signals, book loading, theme/typography preferences
├─ epub/
│  ├─ mod.rs                 # EpubBook, TocItem, SpineChapter, BookResource, demo EPUB builder
│  ├─ parser.rs              # ZIP + container.xml + OPF + EPUB3 nav / EPUB2 ncx parser
│  └─ sanitize.rs            # XHTML body extraction, XSS stripping, relative URI & link rewriting
├─ annotation/
│  ├─ mod.rs                 # Annotation, AnnotationTarget (TextRange | AreaBox), style & color enums
│  ├─ palette.rs             # Mac Preview 5-color palette metadata & CSS tokens
│  └─ store.rs               # Atomic JSON persistence per book + Markdown export
└─ components/
   ├─ mod.rs
   ├─ ui/                    # dxui-copied shadcn components + local bidirectional enhancements
   ├─ app_shell.rs           # Navbar, ResizablePanelGroup 3-pane layout, Command palette, shortcuts
   ├─ toc_sidebar.rs         # Book header + Tree TOC + chapter navigation
   ├─ reader_pane.rs         # Chapter viewport, JS selection/replay/area-box bridge, floating toolbar
   ├─ annotation_panel.rs    # Color/style Filter, annotation cards, note editor, jump & export
   └─ typography_popover.rs  # Font/size/line-height/width Sliders + Light/Sepia/Dark theme switch
```

## 3. Core Technical Decisions

### 3.1 EPUB Resource Loading & Style Isolation
- **Asset Delivery**: Dioxus Desktop registers a custom asset handler (`epub-res://` or `/epub-asset/` via `use_asset_handler`) reading bytes from an in-memory `Arc<RwLock<Option<EpubBook>>>` without unpacking books to disk.
- **Sanitization & Isolation**:
  - Extract `<body>` content from each XHTML spine document.
  - Strip `<script>`, `<iframe>`, `<object>`, `<embed>`, and inline `on*` / `javascript:` attributes.
  - Stamp direct block children (`p, h1-h6, blockquote, figure, pre, table, ul, ol, div, img`) with `data-epub-block="<index>"` for stable Area Box anchoring.
  - Rewrite `<img src>` / `<image href>` relative paths to resolved archive paths served by the asset handler.
  - Rewrite internal `<a href>` chapter links to `data-epub-href` intercepted by the reader bridge.

### 3.2 Annotation Anchoring & Replay
- **TextRange Anchoring**: Uses UTF-16 code-unit offsets across the chapter container's `TreeWalker(NodeFilter.SHOW_TEXT)` plus W3C `TextQuoteSelector` (`exact`, `prefix`, `suffix`) fallback verification.
- **Cross-Node Highlighting**: Splits intersecting `TextNode`s and wraps each slice in `<mark class="epub-mark ..." data-ann-id="...">`. Before re-applying annotations, existing `<mark>` nodes are unwrapped and normalized so overlapping or edited annotations never drift offsets.
- **AreaBox Anchoring**: Stores `(block_index, x_ratio, y_offset_ratio, width_ratio, height_ratio)` relative to the anchored block's top-left and the chapter body width so boxes stay aligned with their paragraph/figure across font-size and window-width changes.

### 3.3 `dioxus-ui` Bidirectional Optimization Loop
- Components are copied with `dxui init` and `dxui add ...` into `src/components/ui/`.
- Real ergonomic gaps discovered while building the reader are fixed directly in `src/components/ui/`, verified in-app, documented in `docs/dioxus-ui-feedback.md` (`FB-reader-XX`), and inspected via `dxui diff` for clean upstreaming to `~/arch/dioxus-ui`.
- Planned upfront targets:
  - `FB-reader-01`: Virtual rect anchoring (`anchor_rect`) and open-state repositioning in `anchored_overlay` / `PopoverContent`.
  - `FB-reader-02`: Decoupling branch expand/collapse chevron click from row selection in `TreeItem`.
  - `FB-reader-03`: Adding `on_resize_commit` and `MutationObserver` `removedNodes` guard to `ResizableHandle` (matching RFC 0083 `Slider`).
