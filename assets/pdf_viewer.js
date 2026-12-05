// Folio offline PDF.js virtualized viewer, TextLayer selection, normalized-rect
// Mac Preview 5-color annotation overlay, Area Box dragging, and full-text search.
(function () {
  if (window.__pdfReader) return;

  let emitFn = null;
  let pdfjsLib = null;
  let pdfDoc = null;
  let currentDocId = null;
  let loadToken = 0;

  let toolMode = "select";
  let activeColor = "yellow";
  let zoomMode = "fit_width";
  let customScale = 1.0;
  let activeAnnId = null;
  let annotationsByPage = new Map();
  let pageDimensions = new Map();
  let renderedPages = new Map();
  let renderingTasks = new Map();
  let pageTextCache = new Map();

  let intersectionObserver = null;
  let resizeObserver = null;
  let resizeTimer = null;
  let scrollTimer = null;
  let dprMediaQuery = null;
  let currentVisiblePage = 1;
  let isProgrammaticScroll = false;

  let dragState = null;
  let listenersBound = false;

  // Standard PDF points (72 DPI) -> CSS pixels (96 DPI), matching Mac Preview / Chrome / Firefox.
  const CSS_UNITS = 96 / 72;
  const RENDER_MARGIN = "750px 0px";
  const EVICT_DISTANCE = 6;
  // Cap per-page backing store (~64 MB RGBA max, 8192px GPU texture ceiling) so
  // 2x integer supersampling stays razor-sharp without risking WebView OOM.
  const MAX_CANVAS_PIXELS = 16_000_000;
  const MAX_CANVAS_DIM = 8192;

  function emit(payload) {
    if (typeof emitFn === "function") {
      emitFn(payload);
    }
  }

  function getScroller() {
    return document.getElementById("pdf-scroller");
  }

  function getPagesRoot() {
    return document.getElementById("pdf-pages-root");
  }

  async function ensurePdfJs() {
    if (pdfjsLib) return pdfjsLib;
    const mod = await import("/pdf-res/pdf.min.mjs");
    mod.GlobalWorkerOptions.workerSrc = "/pdf-res/pdf.worker.min.mjs";
    pdfjsLib = mod;
    return mod;
  }

  function computeEffectiveScale(baseWidth, baseHeight) {
    const scroller = getScroller();
    const availW = Math.max(320, (scroller ? scroller.clientWidth : 800) - 56);
    const availH = Math.max(400, (scroller ? scroller.clientHeight : 700) - 48);
    if (zoomMode === "fit_width") {
      return Math.max(0.4, Math.min(4.0, availW / baseWidth));
    }
    if (zoomMode === "fit_page") {
      return Math.max(0.4, Math.min(4.0, Math.min(availW / baseWidth, availH / baseHeight)));
    }
    const userScale = Math.max(0.5, Math.min(3.0, Number(customScale) || 1.0));
    return userScale * CSS_UNITS;
  }

  function computeOutputScale(cssW, cssH) {
    const rawDpr = Math.max(1, window.devicePixelRatio || 1);
    const maxByDim = Math.min(
      MAX_CANVAS_DIM / Math.max(1, cssW),
      MAX_CANVAS_DIM / Math.max(1, cssH)
    );
    const maxByArea = Math.sqrt(MAX_CANVAS_PIXELS / Math.max(1, cssW * cssH));
    const budgetCap = Math.min(maxByDim, maxByArea);
    // Prefer an exact 2x supersample over native DPR (2:1 box downscale -> crisp
    // glyph stems & 1px hairlines without fractional Moire). Fall back cleanly
    // to exact 1:1 native DPR when zoomed large enough that native DPR is already
    // high DPI or SSAA would exceed the texture budget.
    const ssaa = rawDpr * 2;
    if (ssaa <= budgetCap) {
      return ssaa;
    }
    if (rawDpr <= budgetCap) {
      return rawDpr;
    }
    return Math.max(1, budgetCap);
  }

  function applyShellDimensions(shell, baseW, baseH) {
    const scale = computeEffectiveScale(baseW, baseH);
    const cssW = Math.max(1, Math.round(baseW * scale));
    const cssH = Math.max(1, Math.round(baseH * scale));
    shell.style.width = `${cssW}px`;
    shell.style.height = `${cssH}px`;
    shell.dataset.scale = String(scale);
    const canvas = shell.querySelector("canvas.pdf-page-canvas");
    if (canvas && canvas.width > 0 && canvas.height > 0) {
      canvas.style.width = `${cssW}px`;
      canvas.style.height = `${cssH}px`;
    }
    return { scale, cssW, cssH };
  }

  async function resolveOutlineItems(doc, items, prefix, depth) {
    if (!Array.isArray(items) || items.length === 0 || depth > 4) return [];
    const result = [];
    for (let i = 0; i < items.length; i++) {
      const item = items[i];
      let pageNum = 1;
      try {
        let dest = item.dest;
        if (typeof dest === "string") {
          dest = await doc.getDestination(dest);
        }
        if (Array.isArray(dest) && dest[0]) {
          const ref = dest[0];
          const idx = typeof ref === "number" ? ref : await doc.getPageIndex(ref);
          if (Number.isInteger(idx) && idx >= 0) {
            pageNum = idx + 1;
          }
        }
      } catch (_err) {
        // Ignore broken PDF outline destinations gracefully.
      }
      const id = `${prefix}-${i + 1}`;
      const children = await resolveOutlineItems(doc, item.items, id, depth + 1);
      const label = (item.title || "").trim() || `第 ${pageNum} 页`;
      result.push({
        id,
        label,
        href: `page-${pageNum}`,
        fragment: null,
        children,
      });
    }
    return result;
  }

  function clearAllRenderTasks() {
    for (const task of renderingTasks.values()) {
      try {
        if (task && typeof task.cancel === "function") task.cancel();
      } catch (_e) {}
    }
    renderingTasks.clear();
    renderedPages.clear();
  }

  function evictFarPages(centerPage) {
    const root = getPagesRoot();
    if (!root) return;
    for (const pageNum of Array.from(renderedPages.keys())) {
      if (Math.abs(pageNum - centerPage) <= EVICT_DISTANCE) continue;
      const shell = root.querySelector(`.pdf-page-shell[data-page="${pageNum}"]`);
      if (shell) {
        const canvas = shell.querySelector("canvas.pdf-page-canvas");
        if (canvas) {
          canvas.width = 0;
          canvas.height = 0;
        }
        const textLayer = shell.querySelector(".pdf-text-layer");
        if (textLayer) textLayer.innerHTML = "";
        shell.dataset.rendered = "0";
      }
      renderedPages.delete(pageNum);
    }
  }

  function renderPageAnnotations(shell, pageNum) {
    const layer = shell.querySelector(".pdf-ann-layer");
    if (!layer) return;
    layer.innerHTML = "";
    const list = annotationsByPage.get(pageNum);
    if (!list || list.length === 0) return;

    for (const ann of list) {
      const isActive = activeAnnId && ann.id === activeAnnId;
      if (ann.kind === "pdf_text" && Array.isArray(ann.rects)) {
        const group = document.createElement("div");
        group.className = `pdf-ann-group${isActive ? " pdf-ann-active" : ""}`;
        group.dataset.annId = ann.id;
        ann.rects.forEach((r, idx) => {
          const el = document.createElement("div");
          el.className = `pdf-hl-rect epub-color-${ann.color} pdf-style-${ann.style}`;
          el.dataset.annId = ann.id;
          el.style.left = `${(r.x * 100).toFixed(4)}%`;
          el.style.top = `${(r.y * 100).toFixed(4)}%`;
          el.style.width = `${(r.width * 100).toFixed(4)}%`;
          el.style.height = `${(r.height * 100).toFixed(4)}%`;
          el.addEventListener("click", (ev) => {
            if (toolMode === "area_box") return;
            ev.stopPropagation();
            const rect = el.getBoundingClientRect();
            emit({
              kind: "open_annotation",
              id: ann.id,
              rect: [rect.left, rect.top, rect.width, rect.height],
            });
          });
          if (idx === ann.rects.length - 1 && ann.note && ann.note.trim().length > 0) {
            const dot = document.createElement("span");
            dot.className = "pdf-note-dot";
            dot.title = ann.note;
            el.appendChild(dot);
          }
          group.appendChild(el);
        });
        layer.appendChild(group);
      } else if (ann.kind === "pdf_area" && ann.rect) {
        const box = document.createElement("div");
        box.className = `pdf-area-box epub-color-${ann.color}${isActive ? " pdf-ann-active" : ""}`;
        box.dataset.annId = ann.id;
        box.style.left = `${(ann.rect.x * 100).toFixed(4)}%`;
        box.style.top = `${(ann.rect.y * 100).toFixed(4)}%`;
        box.style.width = `${(ann.rect.width * 100).toFixed(4)}%`;
        box.style.height = `${(ann.rect.height * 100).toFixed(4)}%`;
        if (ann.note && ann.note.trim().length > 0) {
          const badge = document.createElement("span");
          badge.className = "epub-area-badge";
          badge.textContent = "批注";
          box.appendChild(badge);
        }
        box.addEventListener("click", (ev) => {
          ev.stopPropagation();
          const rect = box.getBoundingClientRect();
          emit({
            kind: "open_annotation",
            id: ann.id,
            rect: [rect.left, rect.top, rect.width, rect.height],
          });
        });
        layer.appendChild(box);
      }
    }
  }

  async function renderPage(pageNum, token) {
    if (!pdfDoc || token !== loadToken) return;
    const root = getPagesRoot();
    if (!root) return;
    const shell = root.querySelector(`.pdf-page-shell[data-page="${pageNum}"]`);
    if (!shell) return;

    const cachedDim = pageDimensions.get(pageNum);
    if (cachedDim && shell.dataset.rendered === "1") {
      const desiredScale = computeEffectiveScale(cachedDim.width, cachedDim.height);
      const desiredW = Math.max(1, Math.round(cachedDim.width * desiredScale));
      const desiredH = Math.max(1, Math.round(cachedDim.height * desiredScale));
      const desiredOutput = computeOutputScale(desiredW, desiredH);
      const desiredKey = `${desiredW}x${desiredH}@${desiredOutput.toFixed(3)}`;
      if (renderedPages.get(pageNum) === desiredKey) {
        return;
      }
    }

    const prevTask = renderingTasks.get(pageNum);
    if (prevTask) {
      try {
        prevTask.cancel();
      } catch (_e) {}
      renderingTasks.delete(pageNum);
    }

    try {
      const page = await pdfDoc.getPage(pageNum);
      if (token !== loadToken) return;

      const baseViewport = page.getViewport({ scale: 1 });
      pageDimensions.set(pageNum, { width: baseViewport.width, height: baseViewport.height });
      const { scale, cssW, cssH } = applyShellDimensions(shell, baseViewport.width, baseViewport.height);
      const viewport = page.getViewport({ scale });

      const canvas = shell.querySelector("canvas.pdf-page-canvas");
      const textLayerDiv = shell.querySelector(".pdf-text-layer");
      if (!canvas || !textLayerDiv) return;

      const outputScale = computeOutputScale(cssW, cssH);
      // Lock backing pixel dimensions to the exact CSS display box * outputScale so
      // the WebView compositor never performs fractional 1px bilinear stretching.
      const backingW = Math.max(1, Math.round(cssW * outputScale));
      const backingH = Math.max(1, Math.round(cssH * outputScale));
      canvas.width = backingW;
      canvas.height = backingH;
      canvas.style.width = `${cssW}px`;
      canvas.style.height = `${cssH}px`;

      const ctx = canvas.getContext("2d", { alpha: false });
      if (!ctx) return;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";

      // Pass exact backing transform via PDF.js `transform` so CanvasGraphics updates
      // internal `outputScaleX/Y` (form XObjects, annotations, and patterns).
      const scaleX = backingW / viewport.width;
      const scaleY = backingH / viewport.height;
      const renderTask = page.render({
        canvasContext: ctx,
        viewport,
        transform: [scaleX, 0, 0, scaleY, 0, 0],
      });
      renderingTasks.set(pageNum, renderTask);
      await renderTask.promise;
      renderingTasks.delete(pageNum);
      if (token !== loadToken) return;

      // Render aligned transparent TextLayer for native selection & copy.
      textLayerDiv.innerHTML = "";
      textLayerDiv.style.setProperty("--scale-factor", String(viewport.scale));
      textLayerDiv.style.width = `${cssW}px`;
      textLayerDiv.style.height = `${cssH}px`;
      const textContent = await page.getTextContent();
      if (token !== loadToken) return;

      const textLayer = new pdfjsLib.TextLayer({
        textContentSource: textContent,
        container: textLayerDiv,
        viewport,
      });
      await textLayer.render();
      if (token !== loadToken) return;

      // Cache plain text for search when already fetched.
      if (!pageTextCache.has(pageNum)) {
        const joined = (textContent.items || [])
          .map((it) => (typeof it.str === "string" ? it.str : ""))
          .join(" ")
          .replace(/\s+/g, " ")
          .trim();
        pageTextCache.set(pageNum, joined);
      }

      shell.dataset.rendered = "1";
      renderedPages.set(pageNum, `${cssW}x${cssH}@${outputScale.toFixed(3)}`);
      renderPageAnnotations(shell, pageNum);
    } catch (err) {
      if (err && err.name === "RenderingCancelledException") return;
      console.error("[Folio PDF] Failed to render page", pageNum, err);
    }
  }

  function detectVisiblePage() {
    const scroller = getScroller();
    const root = getPagesRoot();
    if (!scroller || !root) return currentVisiblePage;
    const scrollerRect = scroller.getBoundingClientRect();
    const midY = scrollerRect.top + scrollerRect.height * 0.35;
    const shells = root.querySelectorAll(".pdf-page-shell");
    let bestPage = currentVisiblePage;
    let bestDist = Infinity;
    for (const shell of shells) {
      const r = shell.getBoundingClientRect();
      if (r.top <= midY && r.bottom >= midY) {
        bestPage = Number(shell.dataset.page) || 1;
        break;
      }
      const center = (r.top + r.bottom) * 0.5;
      const dist = Math.abs(center - midY);
      if (dist < bestDist) {
        bestDist = dist;
        bestPage = Number(shell.dataset.page) || 1;
      }
    }
    return bestPage;
  }

  function mergeLineRects(clientRects, pageRect) {
    const raw = [];
    for (const r of clientRects) {
      if (r.width < 1 || r.height < 1) continue;
      const x = Math.max(0, Math.min(1, (r.left - pageRect.left) / pageRect.width));
      const y = Math.max(0, Math.min(1, (r.top - pageRect.top) / pageRect.height));
      const right = Math.max(0, Math.min(1, (r.right - pageRect.left) / pageRect.width));
      const bottom = Math.max(0, Math.min(1, (r.bottom - pageRect.top) / pageRect.height));
      if (right - x < 0.001 || bottom - y < 0.001) continue;
      raw.push({ x, y, right, bottom });
    }
    if (raw.length === 0) return [];
    raw.sort((a, b) => (Math.abs(a.y - b.y) > 0.006 ? a.y - b.y : a.x - b.x));

    const merged = [raw[0]];
    for (let i = 1; i < raw.length; i++) {
      const prev = merged[merged.length - 1];
      const cur = raw[i];
      const prevH = prev.bottom - prev.y;
      const curH = cur.bottom - cur.y;
      const sameLine = Math.abs(cur.y - prev.y) <= Math.max(prevH, curH) * 0.55;
      const closeX = cur.x <= prev.right + 0.012;
      if (sameLine && closeX) {
        prev.x = Math.min(prev.x, cur.x);
        prev.y = Math.min(prev.y, cur.y);
        prev.right = Math.max(prev.right, cur.right);
        prev.bottom = Math.max(prev.bottom, cur.bottom);
      } else {
        merged.push(cur);
      }
    }
    return merged.map((m) => ({
      x: Number(m.x.toFixed(5)),
      y: Number(m.y.toFixed(5)),
      width: Number((m.right - m.x).toFixed(5)),
      height: Number((m.bottom - m.y).toFixed(5)),
    }));
  }

  function handleMouseUpSelection() {
    if (toolMode !== "select") return;
    const root = getPagesRoot();
    if (!root) return;
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) return;
    const range = sel.getRangeAt(0);
    const exact = sel.toString().replace(/\s+/g, " ").trim();
    if (!exact) return;

    const anchorEl =
      range.commonAncestorContainer.nodeType === Node.ELEMENT_NODE
        ? range.commonAncestorContainer
        : range.commonAncestorContainer.parentElement;
    if (!anchorEl) return;
    const shell = anchorEl.closest(".pdf-page-shell");
    if (!shell || !root.contains(shell)) return;

    const pageNum = Number(shell.dataset.page) || 1;
    const pageRect = shell.getBoundingClientRect();
    if (pageRect.width <= 0 || pageRect.height <= 0) return;

    const rects = mergeLineRects(range.getClientRects(), pageRect);
    if (rects.length === 0) return;

    const box = range.getBoundingClientRect();
    emit({
      kind: "pdf_selection",
      page: pageNum,
      rects,
      exact,
      rect: [box.left, box.top, Math.max(16, box.width), Math.max(16, box.height)],
    });
  }

  function extractSnippetInBox(shell, boxRect) {
    const spans = shell.querySelectorAll(".pdf-text-layer span");
    const pieces = [];
    for (const sp of spans) {
      const r = sp.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      const intersects =
        r.right >= boxRect.left &&
        r.left <= boxRect.right &&
        r.bottom >= boxRect.top &&
        r.top <= boxRect.bottom;
      if (intersects) {
        const txt = (sp.textContent || "").trim();
        if (txt) pieces.push(txt);
      }
    }
    return pieces.join(" ").replace(/\s+/g, " ").trim().slice(0, 140);
  }

  function handleAreaMouseDown(ev) {
    if (toolMode !== "area_box" || ev.button !== 0) return;
    const root = getPagesRoot();
    if (!root) return;
    const shell = ev.target && ev.target.closest ? ev.target.closest(".pdf-page-shell") : null;
    if (!shell || !root.contains(shell)) return;
    if (ev.target.closest(".pdf-area-box")) return;

    ev.preventDefault();
    const pageRect = shell.getBoundingClientRect();
    const preview = document.createElement("div");
    preview.className = `pdf-area-preview epub-color-${activeColor}`;
    shell.appendChild(preview);

    dragState = {
      shell,
      pageNum: Number(shell.dataset.page) || 1,
      pageRect,
      startX: ev.clientX,
      startY: ev.clientY,
      preview,
    };
  }

  function handleAreaMouseMove(ev) {
    if (!dragState) return;
    const { pageRect, startX, startY, preview } = dragState;
    const x1 = Math.max(pageRect.left, Math.min(pageRect.right, startX));
    const y1 = Math.max(pageRect.top, Math.min(pageRect.bottom, startY));
    const x2 = Math.max(pageRect.left, Math.min(pageRect.right, ev.clientX));
    const y2 = Math.max(pageRect.top, Math.min(pageRect.bottom, ev.clientY));
    const left = Math.min(x1, x2) - pageRect.left;
    const top = Math.min(y1, y2) - pageRect.top;
    const width = Math.abs(x2 - x1);
    const height = Math.abs(y2 - y1);
    preview.style.left = `${left}px`;
    preview.style.top = `${top}px`;
    preview.style.width = `${width}px`;
    preview.style.height = `${height}px`;
  }

  function handleAreaMouseUp(ev) {
    if (!dragState) return;
    const state = dragState;
    dragState = null;

    const previewRect = state.preview.getBoundingClientRect();
    state.preview.remove();
    if (previewRect.width < 12 || previewRect.height < 12) return;

    const pr = state.pageRect;
    const x = Math.max(0, Math.min(1, (previewRect.left - pr.left) / pr.width));
    const y = Math.max(0, Math.min(1, (previewRect.top - pr.top) / pr.height));
    const width = Math.max(0.01, Math.min(1 - x, previewRect.width / pr.width));
    const height = Math.max(0.01, Math.min(1 - y, previewRect.height / pr.height));
    const snippet = extractSnippetInBox(state.shell, previewRect);

    emit({
      kind: "create_pdf_area_box",
      page: state.pageNum,
      x: Number(x.toFixed(5)),
      y: Number(y.toFixed(5)),
      width: Number(width.toFixed(5)),
      height: Number(height.toFixed(5)),
      snippet,
      rect: [previewRect.left, previewRect.top, previewRect.width, previewRect.height],
    });
  }

  function watchDevicePixelRatio() {
    if (typeof window.matchMedia !== "function") return;
    const dpr = window.devicePixelRatio || 1;
    dprMediaQuery = window.matchMedia(`(resolution: ${dpr}dppx)`);
    const onDprChange = () => {
      watchDevicePixelRatio();
      if (pdfDoc) {
        rerenderAllVisible(loadToken);
      }
    };
    if (typeof dprMediaQuery.addEventListener === "function") {
      dprMediaQuery.addEventListener("change", onDprChange, { once: true });
    }
  }

  function bindGlobalListeners() {
    if (listenersBound) return;
    listenersBound = true;
    document.addEventListener("mouseup", (ev) => {
      if (dragState) {
        handleAreaMouseUp(ev);
      } else {
        setTimeout(handleMouseUpSelection, 0);
      }
    });
    document.addEventListener("mousedown", handleAreaMouseDown);
    document.addEventListener("mousemove", handleAreaMouseMove);
    watchDevicePixelRatio();
  }

  function attachScrollerListeners() {
    const scroller = getScroller();
    if (!scroller || scroller.dataset.pdfBound === "1") return;
    scroller.dataset.pdfBound = "1";

    scroller.addEventListener(
      "scroll",
      () => {
        if (scrollTimer) clearTimeout(scrollTimer);
        scrollTimer = setTimeout(() => {
          const visible = detectVisiblePage();
          evictFarPages(visible);
          if (!isProgrammaticScroll && visible !== currentVisiblePage) {
            currentVisiblePage = visible;
            emit({ kind: "pdf_page_changed", page: visible });
          }
        }, 120);
      },
      { passive: true }
    );

    let lastWidth = scroller.clientWidth;
    let lastHeight = scroller.clientHeight;
    if (resizeObserver) resizeObserver.disconnect();
    resizeObserver = new ResizeObserver(() => {
      if (!pdfDoc || (zoomMode !== "fit_width" && zoomMode !== "fit_page")) return;
      const nextW = scroller.clientWidth;
      const nextH = scroller.clientHeight;
      const relevantChanged =
        zoomMode === "fit_width"
          ? Math.abs(nextW - lastWidth) >= 2
          : Math.abs(nextW - lastWidth) >= 2 || Math.abs(nextH - lastHeight) >= 2;
      if (!relevantChanged) return;
      lastWidth = nextW;
      lastHeight = nextH;
      if (resizeTimer) clearTimeout(resizeTimer);
      resizeTimer = setTimeout(() => {
        rerenderAllVisible(loadToken);
      }, 140);
    });
    resizeObserver.observe(scroller);
  }

  function rerenderAllVisible(token) {
    const root = getPagesRoot();
    const scroller = getScroller();
    if (!root || !scroller || !pdfDoc) return;
    const shells = root.querySelectorAll(".pdf-page-shell");
    const defaultDim = pageDimensions.get(1) || { width: 612, height: 792 };
    for (const shell of shells) {
      const p = Number(shell.dataset.page) || 1;
      const dim = pageDimensions.get(p) || defaultDim;
      applyShellDimensions(shell, dim.width, dim.height);
    }
    clearAllRenderTasks();
    const scrollerRect = scroller.getBoundingClientRect();
    for (const shell of shells) {
      const r = shell.getBoundingClientRect();
      if (r.bottom >= scrollerRect.top - 750 && r.top <= scrollerRect.bottom + 750) {
        const p = Number(shell.dataset.page) || 1;
        renderPage(p, token);
      } else if (shell.dataset.rendered === "1") {
        // Release stale off-screen HiDPI backing stores after zoom/resize.
        const canvas = shell.querySelector("canvas.pdf-page-canvas");
        if (canvas) {
          canvas.width = 0;
          canvas.height = 0;
        }
        const textLayer = shell.querySelector(".pdf-text-layer");
        if (textLayer) textLayer.innerHTML = "";
        shell.dataset.rendered = "0";
      }
    }
  }

  async function loadDocument(docId, initialPage, nextZoomMode, nextCustomScale) {
    bindGlobalListeners();
    attachScrollerListeners();

    const resolvedZoomMode = nextZoomMode || "fit_width";
    const resolvedScale = Number(nextCustomScale) || 1.0;
    const zoomChanged =
      zoomMode !== resolvedZoomMode || Math.abs(customScale - resolvedScale) > 0.005;
    zoomMode = resolvedZoomMode;
    customScale = resolvedScale;

    if (currentDocId === docId && pdfDoc) {
      if (zoomChanged) {
        rerenderAllVisible(loadToken);
      }
      return;
    }

    const token = ++loadToken;
    currentDocId = docId;
    clearAllRenderTasks();
    pageDimensions.clear();
    pageTextCache.clear();
    if (intersectionObserver) {
      intersectionObserver.disconnect();
      intersectionObserver = null;
    }
    if (pdfDoc) {
      try {
        await pdfDoc.destroy();
      } catch (_e) {}
      pdfDoc = null;
    }

    const root = getPagesRoot();
    if (!root) return;
    root.innerHTML = `<div class="pdf-loading-state">正在解析 PDF 文档…</div>`;

    try {
      const lib = await ensurePdfJs();
      if (token !== loadToken) return;

      const loadingTask = lib.getDocument({
        url: `/pdf-res/file?doc=${encodeURIComponent(docId)}`,
        cMapUrl: "/pdf-res/cmaps/",
        cMapPacked: true,
        rangeChunkSize: 262144,
        disableStream: true,
        enableHWA: true,
      });
      const doc = await loadingTask.promise;
      if (token !== loadToken) {
        try {
          await doc.destroy();
        } catch (_e) {}
        return;
      }
      pdfDoc = doc;

      const firstPage = await doc.getPage(1);
      if (token !== loadToken) return;
      const firstVp = firstPage.getViewport({ scale: 1 });
      const baseW = firstVp.width || 612;
      const baseH = firstVp.height || 792;
      pageDimensions.set(1, { width: baseW, height: baseH });

      // Build lightweight page placeholders.
      root.innerHTML = "";
      root.classList.toggle("pdf-area-mode", toolMode === "area_box");
      const frag = document.createDocumentFragment();
      for (let p = 1; p <= doc.numPages; p++) {
        const shell = document.createElement("div");
        shell.className = "pdf-page-shell";
        shell.dataset.page = String(p);
        shell.dataset.rendered = "0";
        applyShellDimensions(shell, baseW, baseH);

        const canvas = document.createElement("canvas");
        canvas.className = "pdf-page-canvas";
        const textLayer = document.createElement("div");
        textLayer.className = "pdf-text-layer textLayer";
        const annLayer = document.createElement("div");
        annLayer.className = "pdf-ann-layer";
        const badge = document.createElement("div");
        badge.className = "pdf-page-badge";
        badge.textContent = `${p} / ${doc.numPages}`;

        shell.appendChild(canvas);
        shell.appendChild(textLayer);
        shell.appendChild(annLayer);
        shell.appendChild(badge);
        frag.appendChild(shell);
      }
      root.appendChild(frag);

      const scroller = getScroller();
      intersectionObserver = new IntersectionObserver(
        (entries) => {
          for (const entry of entries) {
            if (!entry.isIntersecting) continue;
            const p = Number(entry.target.dataset.page) || 1;
            renderPage(p, token);
          }
        },
        { root: scroller, rootMargin: RENDER_MARGIN }
      );
      root.querySelectorAll(".pdf-page-shell").forEach((el) => intersectionObserver.observe(el));

      const targetPage = Math.max(1, Math.min(doc.numPages, Number(initialPage) || 1));
      currentVisiblePage = targetPage;
      if (targetPage > 1) {
        goToPage(targetPage, false);
      } else {
        renderPage(1, token);
        if (doc.numPages >= 2) renderPage(2, token);
      }

      // Resolve metadata and outline asynchronously so first page renders immediately.
      let metaTitle = null;
      let authors = [];
      try {
        const meta = await doc.getMetadata();
        if (meta && meta.info) {
          if (typeof meta.info.Title === "string" && meta.info.Title.trim()) {
            metaTitle = meta.info.Title.trim();
          }
          if (typeof meta.info.Author === "string" && meta.info.Author.trim()) {
            authors = meta.info.Author.split(/[;,]/)
              .map((s) => s.trim())
              .filter(Boolean);
          }
        }
      } catch (_e) {}

      let toc = [];
      try {
        const outline = await doc.getOutline();
        toc = await resolveOutlineItems(doc, outline, "pdf-toc", 0);
      } catch (_e) {}

      if (token !== loadToken) return;
      emit({
        kind: "pdf_loaded",
        book_id: docId,
        page_count: doc.numPages,
        title: metaTitle,
        authors,
        toc,
      });
    } catch (err) {
      if (token !== loadToken) return;
      root.innerHTML = `<div class="pdf-loading-state pdf-error-state">加载 PDF 失败：${String(err && err.message ? err.message : err)}</div>`;
      emit({
        kind: "pdf_error",
        message: String(err && err.message ? err.message : err),
      });
    }
  }

  function goToPage(pageNum, smooth) {
    const root = getPagesRoot();
    if (!root) return;
    const p = Math.max(1, Number(pageNum) || 1);
    const shell = root.querySelector(`.pdf-page-shell[data-page="${p}"]`);
    if (!shell) return;
    isProgrammaticScroll = true;
    currentVisiblePage = p;
    shell.scrollIntoView({ behavior: smooth ? "smooth" : "auto", block: "start" });
    renderPage(p, loadToken);
    if (pdfDoc && p + 1 <= pdfDoc.numPages) renderPage(p + 1, loadToken);
    setTimeout(() => {
      isProgrammaticScroll = false;
    }, 350);
  }

  function setZoom(nextZoomMode, nextCustomScale) {
    const resolvedZoomMode = nextZoomMode || "fit_width";
    const resolvedScale = Number(nextCustomScale) || 1.0;
    const changed = zoomMode !== resolvedZoomMode || Math.abs(customScale - resolvedScale) > 0.005;
    zoomMode = resolvedZoomMode;
    customScale = resolvedScale;
    if (!changed || !pdfDoc) return;
    const anchorPage = currentVisiblePage;
    rerenderAllVisible(loadToken);
    goToPage(anchorPage, false);
  }

  function setTool(mode, color) {
    toolMode = mode || "select";
    activeColor = color || "yellow";
    const root = getPagesRoot();
    if (root) {
      root.classList.toggle("pdf-area-mode", toolMode === "area_box");
    }
  }

  function syncAnnotations(annotations) {
    annotationsByPage = new Map();
    if (Array.isArray(annotations)) {
      for (const ann of annotations) {
        const p = Number(ann.page) || 1;
        if (!annotationsByPage.has(p)) annotationsByPage.set(p, []);
        annotationsByPage.get(p).push(ann);
      }
    }
    const root = getPagesRoot();
    if (!root) return;
    root.querySelectorAll(".pdf-page-shell").forEach((shell) => {
      const p = Number(shell.dataset.page) || 1;
      renderPageAnnotations(shell, p);
    });
  }

  function setActiveAnnotation(id) {
    activeAnnId = id || null;
    const root = getPagesRoot();
    if (!root) return;
    root.querySelectorAll(".pdf-ann-active").forEach((el) => el.classList.remove("pdf-ann-active"));
    if (!activeAnnId) return;
    root.querySelectorAll(`[data-ann-id="${CSS.escape(activeAnnId)}"]`).forEach((el) => {
      el.classList.add("pdf-ann-active");
    });
  }

  function scrollToAnnotation(id, pageNum) {
    if (pageNum) goToPage(pageNum, true);
    setActiveAnnotation(id);
    setTimeout(() => {
      const root = getPagesRoot();
      if (!root) return;
      const el = root.querySelector(`[data-ann-id="${CSS.escape(id)}"]`);
      if (el) {
        el.scrollIntoView({ behavior: "smooth", block: "center" });
      }
    }, 180);
  }

  async function searchText(query, maxHits) {
    const trimmed = (query || "").trim();
    if (!pdfDoc || !trimmed) {
      emit({ kind: "pdf_search_results", query: trimmed, hits: [] });
      return;
    }
    const token = loadToken;
    const needle = trimmed.toLowerCase();
    const limit = Number(maxHits) || 30;
    const hits = [];

    for (let p = 1; p <= pdfDoc.numPages && hits.length < limit; p++) {
      if (token !== loadToken) return;
      let text = pageTextCache.get(p);
      if (typeof text !== "string") {
        try {
          const page = await pdfDoc.getPage(p);
          const tc = await page.getTextContent();
          text = (tc.items || [])
            .map((it) => (typeof it.str === "string" ? it.str : ""))
            .join(" ")
            .replace(/\s+/g, " ")
            .trim();
          pageTextCache.set(p, text);
        } catch (_e) {
          text = "";
        }
      }
      if (!text) continue;
      const lower = text.toLowerCase();
      let from = 0;
      let occurrence = 0;
      while (hits.length < limit) {
        const idx = lower.indexOf(needle, from);
        if (idx === -1) break;
        const start = Math.max(0, idx - 36);
        const end = Math.min(text.length, idx + trimmed.length + 52);
        const before = (start > 0 ? "…" : "") + text.slice(start, idx);
        const matched = text.slice(idx, idx + trimmed.length);
        const after = text.slice(idx + trimmed.length, end) + (end < text.length ? "…" : "");
        hits.push({
          page: p,
          occurrence,
          snippet_before: before,
          snippet_match: matched,
          snippet_after: after,
        });
        occurrence += 1;
        from = idx + trimmed.length;
      }
    }

    if (token !== loadToken) return;
    emit({ kind: "pdf_search_results", query: trimmed, hits });
  }

  async function scrollToMatch(pageNum, query, occurrence) {
    const p = Math.max(1, Number(pageNum) || 1);
    goToPage(p, true);
    await renderPage(p, loadToken);
    const root = getPagesRoot();
    if (!root) return;
    const shell = root.querySelector(`.pdf-page-shell[data-page="${p}"]`);
    if (!shell) return;
    const textLayer = shell.querySelector(".pdf-text-layer");
    const annLayer = shell.querySelector(".pdf-ann-layer");
    if (!textLayer || !annLayer) return;

    const needle = (query || "").trim().toLowerCase();
    if (!needle) return;

    const spans = Array.from(textLayer.querySelectorAll("span"));
    let seen = 0;
    let targetSpan = null;
    for (const sp of spans) {
      const content = (sp.textContent || "").toLowerCase();
      if (!content) continue;
      if (content.includes(needle)) {
        if (seen === (Number(occurrence) || 0)) {
          targetSpan = sp;
          break;
        }
        seen += 1;
      }
    }
    if (!targetSpan) {
      // Fallback: match across adjacent spans by joining words.
      for (const sp of spans) {
        const content = (sp.textContent || "").toLowerCase();
        if (content && needle.includes(content.trim()) && content.trim().length >= 2) {
          targetSpan = sp;
          break;
        }
      }
    }
    if (!targetSpan) return;

    targetSpan.scrollIntoView({ behavior: "smooth", block: "center" });
    const pageRect = shell.getBoundingClientRect();
    const r = targetSpan.getBoundingClientRect();
    if (pageRect.width <= 0 || pageRect.height <= 0) return;

    const flash = document.createElement("div");
    flash.className = "epub-search-flash";
    flash.style.left = `${((r.left - pageRect.left) / pageRect.width) * 100}%`;
    flash.style.top = `${((r.top - pageRect.top) / pageRect.height) * 100}%`;
    flash.style.width = `${Math.max(0.02, r.width / pageRect.width) * 100}%`;
    flash.style.height = `${Math.max(0.015, r.height / pageRect.height) * 100}%`;
    annLayer.appendChild(flash);
    setTimeout(() => flash.remove(), 2200);
  }

  function clearSelection() {
    const sel = window.getSelection();
    if (sel) sel.removeAllRanges();
  }

  function unload() {
    loadToken += 1;
    currentDocId = null;
    clearAllRenderTasks();
    pageDimensions.clear();
    pageTextCache.clear();
    if (intersectionObserver) {
      intersectionObserver.disconnect();
      intersectionObserver = null;
    }
    if (pdfDoc) {
      const old = pdfDoc;
      pdfDoc = null;
      old.destroy().catch(() => {});
    }
  }

  window.__pdfReader = {
    attachEmitter(fn) {
      emitFn = fn;
    },
    loadDocument,
    goToPage,
    setZoom,
    setTool,
    syncAnnotations,
    setActiveAnnotation,
    scrollToAnnotation,
    searchText,
    scrollToMatch,
    clearSelection,
    unload,
  };
})();
