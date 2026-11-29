<p align="center">
  <img src="assets/logo.svg" alt="Folio EPUB Reader Logo" width="120" height="120" />
</p>

<h1 align="center">Folio (<code>folio-reader</code>)</h1>

<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-2024%20Edition-000000?logo=rust" alt="Rust" /></a>
  <a href="https://dioxuslabs.com/"><img src="https://img.shields.io/badge/Dioxus-0.7%20Desktop-2563eb" alt="Dioxus" /></a>
  <a href="https://github.com/dioxuspress/dioxus-ui"><img src="https://img.shields.io/badge/UI-dioxus--shadcn%200.9-18181b" alt="dioxus-shadcn" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-22c55e.svg" alt="License: MIT" /></a>
</p>

**Folio** is a cross-platform Rust desktop **EPUB & PDF reader** designed for **active reading and deep annotation**. It combines a native Rust EPUB 2/3 engine and an offline virtualized PDF.js viewer (with HTTP Range streaming and compressed CJK CMaps) with the classic **macOS Preview 5-color annotation system**, zero-dependency code block syntax highlighting, dual rendering modes, and a three-pane workstation built with [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui) (`dxui` source-copy mode).

---

## Key Features

### Native EPUB 2 / 3 & Offline PDF Engine
- **EPUB & Apple Books Package Support**: Parses standard `.epub` archives (`container.xml` → OPF → EPUB 3 `nav.xhtml` / EPUB 2 `toc.ncx`) as well as unpacked Apple Books `.epub` directory bundles with lazy on-demand resource caching.
- **Offline Virtualized PDF Support**: Built-in offline PDF.js (`4.10.38`) + compressed `cmaps.zip` (168 CJK/international CMaps) served over `/pdf-res/` with HTTP `206 Partial Content` Range streaming, off-screen Canvas eviction, outline tree + page jump, Fit-Width / Fit-Page / Custom zoom, dark-mode inversion toggle, normalized-rect 5-color highlights & area boxes, unified `⌘K` search, and page-ordered Markdown export.
- **Zero-Extraction Asset Serving**: Serves embedded images, SVGs, and fonts directly from memory via Dioxus Desktop's `/epub-res/` custom asset handler.
- **Safe XHTML Sanitization**: Strips active scripts, inline event handlers, and `javascript:` links; intercepts internal chapter links (`data-epub-href`) for seamless in-app navigation.
- **Built-in Bilingual Demo Book**: Launches straight into an interactive bilingual EPUB 3 sample book (with nested TOC, SVG diagram, table, and Rust code block) so you can test every feature immediately.

### Mac Preview 5-Color Annotation Suite
All five classic macOS Preview colors (**Yellow, Green, Blue, Pink, Purple**) are carefully tuned for **Light**, **Sepia (Warm Paper)**, and **Dark** reading themes:

| Annotation Type | Description | Anchoring Strategy |
| --- | --- | --- |
| **Highlight** | Soft Mac Preview translucent background highlight | UTF-16 `TextPosition` + W3C `TextQuoteSelector` |
| **Solid Underline** | Crisp colored bottom stroke | Cross-node `TextNode` slicing (`<mark>`) |
| **Wavy Underline** | Custom inline SVG wave (avoids WKWebView wavy distortion) | Cross-node `TextNode` slicing (`<mark>`) |
| **Inline Text Box** | Rounded colored frame with subtle tinted fill | Cross-node `TextNode` slicing (`<mark>`) |
| **Note Callout** | Attach notes to any highlight or box with inline note pins & floating popover | Synced with right-hand Inspector cards |
| **Area Box** | Drag-to-draw rectangular callout box over figures, diagrams, or tables | Anchored to `data-epub-block` + normalized ratios (tracks reflow) |

### Technical Book & Typography Excellence
- **Dual Render Mode**: Toggle instantaneously between **Reflowed Mode** (unified reader typography) and **Original CSS Mode** (extracts chapter `<link rel="stylesheet">` & `<style>` and scopes every selector under `.epub-chapter-body.epub-original-css` so publisher styles never leak into the app UI).
- **Zero-Dependency Syntax Highlighting**: Automatically highlights `<pre>` code blocks (**Rust, Python, JS/TS, Go, C/C++, SQL, JSON, TOML, Shell, HTML/XML**) with heuristic auto-detection for unlabelled EPUB code blocks. Preserves exact text offsets so you can highlight and annotate *inside* code blocks without drift.
- **Fine-Grained Typography Controls**: Theme switcher (Light / Sepia / Dark), 4 font presets (Serif / Sans / Kai / Mono), font size, line height, content width, paragraph spacing, letter spacing, CJK `2em` first-line indent, justification, and scoped Custom CSS.
- **Local Atomic Persistence & Markdown Export**: Saves per-book annotations (`~/.local/share/folio-reader/annotations/<book-id>.json`) and reading preferences (`preferences.json`) atomically, remembers recent books with automatic startup resume, supports one-click Markdown quote copy, and exports full chapter-grouped Markdown notebooks.

---

## Architecture

```mermaid
flowchart LR
  EPUB["EPUB 2/3 ZIP or<br/>Apple Books Dir"] --> Parser["src/epub/parser.rs<br/>OPF · TOC · Resources"]
  Parser --> Sanitize["sanitize.rs + highlight.rs<br/>XSS Strip · Syntax Tokens"]
  Parser --> CssScope["css_scope.rs<br/>Scoped Original CSS"]
  Parser --> Assets["/epub-res/ Handler<br/>Zero-Copy Memory Serve"]

  Sanitize --> Viewport["ReaderPane<br/>WKWebView + reader_bridge.js"]
  CssScope --> Viewport
  Assets --> Viewport

  Viewport <--> Bridge["Selection / Replay /<br/>Area Box Bridge"]
  Bridge <--> State["ReaderState<br/>Annotations & Prefs"]
  State <--> Store["Atomic JSON Store<br/>+ Markdown Export"]
  State --> UI["Three-Pane Workstation<br/>dioxus-shadcn (dxui)"]
```

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `⌘ O` / `Ctrl O` | Open local `.epub` file |
| `⌘ K` / `Ctrl K` | Full-book text search dialog |
| `⌘ [` / `⌘ ]` | Previous / Next chapter |
| `⌘ 1` – `⌘ 5` | Switch Mac Preview color (Yellow / Green / Blue / Pink / Purple) |
| `Esc` | Exit Area Box mode or dismiss active popover |

---

## Quick Start

### Prerequisites
- Rust `1.88+` (Edition 2024)
- macOS (tested on Apple Silicon)
- Optional: [`dx` CLI](https://dioxuslabs.com/learn/0.7/getting_started) (`cargo install dioxus-cli`)

### Run Locally

```bash
# Clone the repository
git clone https://github.com/yuxuetr/folio-reader.git
cd folio-reader

# Run directly with Cargo (uses pre-compiled Tailwind v4 CSS in assets/tailwind.css)
cargo run

# Or run with Dioxus CLI hot-reload
dx serve --platform desktop

# Run all unit & SSR tests
cargo test
```

> **Note for macOS developers with `LD_LIBRARY_PATH=/opt/homebrew/lib`**: Folio automatically detects polluted `LD_LIBRARY_PATH` / `DYLD_*` variables at startup and re-execs itself in-place (preserving PID for `dx serve`) to prevent Homebrew `libpng`/`libtiff` from colliding with Apple's `ImageIO` / `ShareKit` inside `WKWebView`.

### Download Prebuilt Releases (macOS / Windows / Linux)

Prebuilt installers and portable archives are published automatically via [`.github/workflows/release.yml`](.github/workflows/release.yml) on every `v*` tag (and can also be tested via manual `workflow_dispatch`):

- **macOS (Apple Silicon / arm64)**: `Folio-<version>-macos-arm64.dmg`
- **Windows (x64)**: `Folio-<version>-windows-x64-setup.exe` (NSIS installer) & `Folio-<version>-windows-x64-portable.zip`
- **Linux (x64)**: `Folio-<version>-linux-x64.deb` (Debian/Ubuntu) & `Folio-<version>-linux-x64.AppImage`

To cut a new release, bump `version` in `Cargo.toml`, tag `v<version>`, and push the tag:

```bash
git tag v0.2.0 && git push origin v0.2.0
```

### Install to `/Applications` (macOS)

Build a release `Folio.app` bundle (with native macOS icon & `.epub` document association) and install it directly into `/Applications`:

```bash
# Build & install Folio.app into /Applications (and optionally set as default .epub reader)
./scripts/install-macos.sh --set-default --open
```

Supports `--dest <dir>` (e.g. `~/Applications`), `--set-default` (sets Folio as the default macOS handler for `.epub` files), and `--debug` for quick local iteration.

### Rebuilding Tailwind CSS (Optional)

If you modify Tailwind utility classes in `src/`:

```bash
node scripts/build-css.mjs
```

---

## Bidirectional Optimization with `dioxus-ui`

Folio integrates [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui) (`0.9.0`) in **source-copy mode** (`src/components/ui/`) to battle-test and feed real desktop ergonomics back upstream. All six feedback items from [docs/dioxus-ui-feedback.md](docs/dioxus-ui-feedback.md) were accepted in **`dioxus-ui` RFC 0084 (`0.9.0`)** and synced back into this repository:

| ID | Component(s) | Summary | Status |
| --- | --- | --- | --- |
| `FB-reader-01` | `anchored_overlay`, `popover` | Virtual rect anchoring (`anchor_rect`) & live open-state repositioning for selection toolbars | Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced |
| `FB-reader-02` | `tree` | Independent branch chevron click target + `toggle_on_select: bool` for outline navigation | Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced |
| `FB-reader-03` | `resizable` | `on_resize_commit` callback + `MutationObserver` `removedNodes` guard (mirrors RFC 0083) | Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced |
| `FB-reader-04` | `dxui` CLI | Avoid online `cargo metadata` in `dxui init` for source-copy apps without `dioxus-shadcn` dep | Landed in `dioxus-ui 0.9.0` (RFC 0084) |
| `FB-reader-05` | CLI templates | Collapse nested `if`/`if let` chains to eliminate Rust 1.100 Edition 2024 `clippy::collapsible_if` | Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced |
| `FB-reader-06` | `class_merge` | Downgrade routine class overrides to `trace` & skip no-op identical-token logs | Landed in `dioxus-ui 0.9.0` (RFC 0084) & synced |

---

## License

Licensed under the [MIT License](LICENSE).
