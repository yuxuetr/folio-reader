# EPUB Reader (`epub-reader`)

A macOS-first Rust Desktop EPUB reader built with **Dioxus 0.7** and **`dioxus-shadcn` (`~/arch/dioxus-ui`, `dxui 0.8.0` source-copy mode)**.

## Highlights

- **EPUB 2 & EPUB 3 Native Engine**: ZIP archive parsing (`container.xml` → `OPF` → `nav.xhtml` / `toc.ncx`), XHTML sanitization, internal chapter link interception, and zero-extraction `/epub-res/...` custom asset delivery for embedded images, SVGs, and fonts.
- **Mac Preview 5-Color Annotation System**: Yellow, Green, Blue, Pink, Purple — tuned for Light, Sepia (warm paper), and Dark reading themes.
- **Full Annotation Suite**:
  - **Highlight** (Mac Preview translucent background)
  - **Solid Underline**
  - **SVG Wavy Underline** (crisp custom SVG wave avoiding WKWebView native wavy artifacts)
  - **Inline Text Box** (rounded bordered highlight)
  - **Note Callouts** (inline note pins + floating popover editor + synchronized right inspector panel)
  - **Area Box Annotations** (drag-to-draw rectangular callout boxes over figures, diagrams, tables, or passages, anchored to block elements across reflow)
- **Local Persistence & Export**: Automatic atomic JSON persistence per book under `~/.local/share/epub-reader/annotations/` and one-click structured Markdown export.
- **Built-in Demo Book**: Launches straight into an interactive bilingual EPUB 3 book so you can test every feature immediately before opening your own `.epub` files.

## Quick Start

```bash
# Run directly (uses compiled assets/tailwind.css + assets/reader.css)
cargo run

# Or run with Dioxus CLI hot-reload
dx serve --platform desktop

# Run all unit & SSR tests
cargo test

# Rebuild Tailwind v4 stylesheet after changing utility classes
node scripts/build-css.mjs
```

## Bidirectional Optimization with `~/arch/dioxus-ui`

This project uses `dxui` source-copy mode (`src/components/ui/`) to exercise and improve `dioxus-shadcn` in a real high-density desktop reader. See [docs/dioxus-ui-feedback.md](docs/dioxus-ui-feedback.md) for tracked items (`FB-reader-01` ~ `FB-reader-04`), and run:

```bash
dxui diff
```

to inspect the exact upstream-ready unified diffs against `dxui 0.8.0` templates.
