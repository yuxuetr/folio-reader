<p align="center">
  <img src="assets/logo.svg" alt="Folio EPUB Reader Logo" width="120" height="120" />
</p>

<h1 align="center">Folio (<code>folio-reader</code>)</h1>

<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-2024%20Edition-000000?logo=rust" alt="Rust" /></a>
  <a href="https://dioxuslabs.com/"><img src="https://img.shields.io/badge/Dioxus-0.7%20Desktop-2563eb" alt="Dioxus" /></a>
  <a href="https://github.com/dioxuspress/dioxus-ui"><img src="https://img.shields.io/badge/UI-dioxus--shadcn%200.9-18181b" alt="dioxus-shadcn" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-22c55e.svg" alt="License: MIT" /></a>
</p>

**Folio** 是一款使用 **Rust + Dioxus 0.7 Desktop** 开发的跨平台 **EPUB & PDF 深度阅读与批注工作台**。它内置原生 EPUB 2/3 解析引擎、离线虚拟化 PDF.js 阅读引擎（HTTP Range 分片流式读取 + 压缩 CJK 字体映射）、**macOS 预览（Preview）经典五色标注体系**、零依赖代码块语法高亮、精排/原书样式双渲染模式，并通过 [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui)（`dxui` 源码拷贝模式）构建三栏桌面工作台。

---

## 核心特性

### 原生 EPUB 2 / 3 与离线 PDF 双引擎
- **EPUB 全格式兼容**：完整解析标准 `.epub` ZIP 归档（`container.xml` → OPF → EPUB 3 `nav.xhtml` / EPUB 2 `toc.ncx`），同时原生兼容 **Apple Books 解包目录格式**，按需缓存资源控制内存占用。
- **离线虚拟化 PDF 阅读与标注**：内嵌离线 PDF.js（`4.10.38`）与单文件压缩 `cmaps.zip`（168 个中日韩/多语言字符映射），通过 `/pdf-res/` 协议以 HTTP `206 Partial Content` Range 分片流式读取大文件；支持视口虚拟化懒渲染与离屏 Canvas 回收、目录大纲与页码跳转、适应宽度/适应页面/自定义缩放、暗黑反色滤镜开关、基于归一化坐标的五色划词/波浪线/文字框/区域框选标注、`⌘K` 全文与标注联合检索及按页顺序导出 Markdown。
- **零解包内存直出资源**：通过 Dioxus Desktop 自定义资源处理器 `/epub-res/`，无需解压临时目录即可直出 EPUB 内嵌图片、SVG 与字体。
- **安全 XHTML 消毒**：剥离 `<script>`、内联事件处理器与 `javascript:` 链接，拦截章节内部跳转链接（`data-epub-href`）实现书内无缝跳转。
- **开箱即用双语示例书**：首次启动自动载入内置中英双语 EPUB 3 示例书（含嵌套目录、SVG 架构图、对照表格与 Rust 代码块），立即体验所有标注与高亮能力。

### Mac Preview 五色标注与三类标注框
完整还原 macOS 预览（Preview）经典五色（**黄 / 绿 / 蓝 / 粉 / 紫**），并分别针对 **明亮 / 护眼纸（Sepia）/ 暗黑** 三套阅读主题做了低刺眼对比度调校：

| 标注形态 | 视觉效果与用途 | 锚定机制 |
| --- | --- | --- |
| **高亮背景色** | 柔和圆角荧光底色，标记核心结论与关键句 | UTF-16 `TextPosition` + W3C `TextQuoteSelector` |
| **实线下划线** | 清晰彩色底边线，标记重点论证 | 跨节点 `TextNode` 切片（`<mark>`） |
| **彩色波浪线** | 自定义矢量 SVG 波浪线（避免 WKWebView 原生波浪线锯齿与基线偏移） | 跨节点 `TextNode` 切片（`<mark>`） |
| **行内文字框** | 圆角彩色外框 + 柔和底色，突出术语与关键指标 | 跨节点 `TextNode` 切片（`<mark>`） |
| **划词批注框** | 为任意划线添加笔记，正文显示「注」角标，点击弹出批注气泡并与右侧栏联动 | 与右侧批注检查器双向同步 |
| **区域矩形框选** | 切至「区域框选」模式在插图、架构图、表格或段落上拖拽画彩色方框并附注 | 锚定 `data-epub-block` + 归一化相对坐标（随字号重排跟随） |

### 技术书籍友好与精细排版系统
- **双渲染模式一键切换**：
  - **精排模式（默认）**：忽略原书粗糙样式，由阅读器主题与排版系统统一接管；
  - **原书样式模式（Scoped CSS）**：自动提取章节 `<link rel="stylesheet">` 与内联 `<style>`，将所有选择器加前缀隔离到 `.epub-chapter-body.epub-original-css`，保留出版社原版式的同时绝不污染外层 UI。
- **零依赖代码块语法高亮**：原生支持 **Rust、Python、JS/TS、Go、C/C++、SQL、JSON、TOML、Shell、HTML/XML**，即使中文技术 EPUB 的 `<pre><code>` 未标注语言类名也能自动启发式识别；严格保持字符偏移零增删，**在代码高亮块中同样可以自由划词高亮、画波浪线与加批注**。
- **丰富排版设定与本地持久化**：支持明亮/护眼纸/暗黑三主题、宋体/苹方/楷体/等宽四套字体、字号/行距/版心宽度/段间距/字间距滑块、中文 `2em` 首行缩进、两端/左对齐与作用域隔离的自定义 CSS。
- **书架续读与笔记导出**：原子落盘每本书的标注（`~/.local/share/folio-reader/annotations/`）与全局偏好（`preferences.json`），自动记录最近阅读 10 本书并支持启动自动续读、单条一键复制 Markdown 摘录以及整书按章导出 Markdown 笔记。

---

## 系统架构

```mermaid
flowchart LR
  EPUB["EPUB 2/3 ZIP 或<br/>Apple Books 解包目录"] --> Parser["src/epub/parser.rs<br/>OPF · TOC · 资源表"]
  Parser --> Sanitize["sanitize.rs + highlight.rs<br/>XSS 消毒 · 代码语法高亮"]
  Parser --> CssScope["css_scope.rs<br/>原书 CSS 作用域隔离"]
  Parser --> Assets["/epub-res/ 资源处理器<br/>内存零拷贝直出"]

  Sanitize --> Viewport["ReaderPane 阅读区<br/>WKWebView + reader_bridge.js"]
  CssScope --> Viewport
  Assets --> Viewport

  Viewport <--> Bridge["划词 / 锚点回放 /<br/>区域框选 DOM 桥接"]
  Bridge <--> State["ReaderState 全局状态<br/>标注 · 排版偏好 · 书架"]
  State <--> Store["原子 JSON 持久化<br/>+ Markdown 导出"]
  State --> UI["三栏桌面工作台<br/>dioxus-shadcn (dxui)"]
```

---

## 快捷键速查

| 快捷键 | 功能 |
| --- | --- |
| `⌘ O` / `Ctrl O` | 打开本地 `.epub` 电子书（自动记忆上次目录） |
| `⌘ K` / `Ctrl K` | 打开全书正文搜索弹窗 |
| `⌘ [` / `⌘ ]` | 切换上一章 / 下一章 |
| `⌘ 1` – `⌘ 5` | 快速切换 Mac Preview 五色（黄 / 绿 / 蓝 / 粉 / 紫） |
| `Esc` | 退出区域框选模式或关闭当前悬浮气泡 |

---

## 快速开始

### 环境要求
- Rust `1.88+`（Edition 2024）
- macOS（已在 Apple Silicon 实测通过）
- 可选：[`dx` CLI](https://dioxuslabs.com/learn/0.7/getting_started)（`cargo install dioxus-cli`）

### 本地运行

```bash
git clone https://github.com/yuxuetr/folio-reader.git
cd folio-reader

# 直接运行（使用预编译的 assets/tailwind.css）
cargo run

# 或使用 Dioxus CLI 热重载运行
dx serve --platform desktop

# 运行全部 27 项单元测试与 SSR 测试
cargo test
```

> **macOS 提示**：若终端环境设置了 `LD_LIBRARY_PATH=/opt/homebrew/lib`，Folio 会在 `main()` 最早期自动检测并同 PID 原地 `exec` 清理该变量，避免 Apple `ImageIO` / `ShareKit` 误载 Homebrew `libpng`/`libtiff` 引发崩溃，同时完全兼容 `dx serve` 热重载。

### 下载预编译安装包（macOS / Windows / Linux）

仓库已配置 [`.github/workflows/release.yml`](.github/workflows/release.yml)，推送 `v*` 版本标签时会自动构建并发布三端安装包（亦可在 GitHub Actions 页面通过 `workflow_dispatch` 手动试跑）：

- **macOS（Apple Silicon / arm64）**：`Folio-<version>-macos-arm64.dmg`
- **Windows（x64）**：`Folio-<version>-windows-x64-setup.exe`（NSIS 安装向导）与 `Folio-<version>-windows-x64-portable.zip`（免安装便携版）
- **Linux（x64）**：`Folio-<version>-linux-x64.deb`（Debian / Ubuntu）与 `Folio-<version>-linux-x64.AppImage`（通用镜像）

发布新版本时，更新 `Cargo.toml` 中的 `version`，打上对应标签并推送即可：

```bash
git tag v0.2.0 && git push origin v0.2.0
```

### 安装到 macOS `/Applications`

一键构建 Release 版 `Folio.app`（内置原生 macOS 图标与 `.epub` 文档关联）并安装到 `/Applications`：

```bash
# 构建并安装到 /Applications（加 --set-default 可一键设为 .epub 默认打开软件）
./scripts/install-macos.sh --set-default --open
```

也支持 `--dest ~/Applications`（自定义安装目录）、`--set-default`（注册为系统默认 `.epub` 阅读器）与 `--debug`（快速构建调试版）。

### 重新编译 Tailwind CSS（可选）

修改 `src/` 中的 Tailwind 类名后，可运行以下命令重编 `assets/tailwind.css`：

```bash
node scripts/build-css.mjs
```

---

## 与 `dioxus-ui` 的双向优化

本项目采用源码拷贝模式接入 [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui)（`0.9.0`，位于 `src/components/ui/`）。在真实桌面阅读器场景中梳理出的 6 项改进（详见 [docs/dioxus-ui-feedback.md](docs/dioxus-ui-feedback.md)）已全部被上游 **`dioxus-ui` RFC 0084（`0.9.0`）** 采纳并已同步回本仓库：

| 编号 | 涉及组件 | 改进摘要 | 状态 |
| --- | --- | --- | --- |
| `FB-reader-01` | `anchored_overlay`, `popover` | 新增虚拟矩形锚定 `anchor_rect` 与打开态实时重定位（支撑划词悬浮条与批注气泡） | 已合入 `dioxus-ui 0.9.0`（RFC 0084）并同步 |
| `FB-reader-02` | `tree` | 独立分支箭头展开按钮 + `toggle_on_select: bool` 解耦目录导航与展开折叠 | 已合入 `dioxus-ui 0.9.0`（RFC 0084）并同步 |
| `FB-reader-03` | `resizable` | 补齐 `on_resize_commit` 与 `MutationObserver` `removedNodes` 短路守卫（对齐 RFC 0083） | 已合入 `dioxus-ui 0.9.0`（RFC 0084）并同步 |
| `FB-reader-04` | `dxui` CLI | 源码拷贝项目运行 `dxui init` 时跳过在线 `cargo metadata` | 已合入 `dioxus-ui 0.9.0`（RFC 0084） |
| `FB-reader-05` | CLI 模板 | 折叠嵌套 `if`/`if let` 消除 Rust 1.100 Edition 2024 `clippy::collapsible_if` | 已合入 `dioxus-ui 0.9.0`（RFC 0084）并同步 |
| `FB-reader-06` | `class_merge` | 常规样式覆盖降级为 `trace` 日志并跳过同名类无意义覆盖提示 | 已合入 `dioxus-ui 0.9.0`（RFC 0084）并同步 |

---

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
