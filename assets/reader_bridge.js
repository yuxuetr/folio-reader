// EPUB Reader DOM Bridge
// Handles:
// 1. Text selection -> UTF-16 offset + W3C TextQuoteSelector + viewport rect
// 2. Cross-node <mark> replay (Highlight / Solid Underline / Wavy / Inline Box) + note pins
// 3. Drag-to-draw rectangular Area Box creation & block-anchored reflow positioning
// 4. Internal EPUB link interception & smooth scroll-to-annotation / fragment

(() => {
  if (window.__epubReader) return;

  const state = {
    tool: "select",
    color: "yellow",
    textAnnotations: [],
    areaAnnotations: [],
    activeId: null,
    pendingScrollAnnId: null,
    pendingScrollMatch: null,
    pendingRestoreScroll: null,
    scrollReportTimer: null,
    flashTimer: null,
    emit: null,
    observer: null,
    drag: null,
  };

  function getBody() {
    return document.getElementById("epub-chapter-body");
  }

  function getStage() {
    return document.getElementById("epub-chapter-stage");
  }

  function getAreaLayer() {
    return document.getElementById("epub-area-layer");
  }

  function emit(payload) {
    if (typeof state.emit === "function") {
      state.emit(payload);
    }
  }

  // Unwrap all previously injected <mark class="epub-mark"> and note pins
  // so UTF-16 offsets always run against pristine chapter text nodes.
  function clearMarks(root) {
    if (!root) return;
    root.querySelectorAll(".epub-note-pin").forEach((pin) => pin.remove());
    const marks = Array.from(root.querySelectorAll("mark.epub-mark"));
    for (const mark of marks) {
      const parent = mark.parentNode;
      if (!parent) continue;
      while (mark.firstChild) {
        parent.insertBefore(mark.firstChild, mark);
      }
      parent.removeChild(mark);
    }
    root.normalize();
  }

  function collectTextNodes(root) {
    const nodes = [];
    let fullText = "";
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode(node) {
        if (!node.nodeValue || node.nodeValue.length === 0) {
          return NodeFilter.FILTER_REJECT;
        }
        if (node.parentElement && node.parentElement.closest(".epub-note-pin")) {
          return NodeFilter.FILTER_REJECT;
        }
        return NodeFilter.FILTER_ACCEPT;
      },
    });
    let current;
    let offset = 0;
    while ((current = walker.nextNode())) {
      const len = current.nodeValue.length;
      nodes.push({ node: current, start: offset, end: offset + len });
      fullText += current.nodeValue;
      offset += len;
    }
    return { nodes, fullText };
  }

  function resolveAnnotationSpan(fullText, ann) {
    const exact = ann.exact || "";
    if (!exact) return null;
    if (
      typeof ann.start_offset === "number" &&
      typeof ann.end_offset === "number" &&
      fullText.slice(ann.start_offset, ann.end_offset) === exact
    ) {
      return { start: ann.start_offset, end: ann.end_offset };
    }
    // Drift recovery via W3C TextQuoteSelector (prefix + exact + suffix).
    const prefix = ann.prefix || "";
    const suffix = ann.suffix || "";
    if (prefix || suffix) {
      const composite = prefix + exact + suffix;
      const idx = fullText.indexOf(composite);
      if (idx >= 0) {
        const start = idx + prefix.length;
        return { start, end: start + exact.length };
      }
    }
    // Nearest occurrence fallback.
    let bestIdx = -1;
    let bestDist = Infinity;
    let from = 0;
    while (from <= fullText.length) {
      const found = fullText.indexOf(exact, from);
      if (found < 0) break;
      const dist = Math.abs(found - (ann.start_offset || 0));
      if (dist < bestDist) {
        bestDist = dist;
        bestIdx = found;
      }
      from = found + 1;
    }
    if (bestIdx >= 0) {
      return { start: bestIdx, end: bestIdx + exact.length };
    }
    return null;
  }

  function wrapSlicesForAnnotation(slices, ann) {
    let lastMark = null;
    // Wrap in reverse slice order when splitting within the same Text node,
    // or forward when each slice belongs to a distinct Text node.
    for (let i = slices.length - 1; i >= 0; i--) {
      const slice = slices[i];
      let target = slice.node;
      if (slice.localEnd < target.nodeValue.length) {
        target.splitText(slice.localEnd);
      }
      if (slice.localStart > 0) {
        target = target.splitText(slice.localStart);
      }
      const mark = document.createElement("mark");
      mark.className = `epub-mark epub-style-${ann.style} epub-color-${ann.color}${
        state.activeId === ann.id ? " epub-active" : ""
      }`;
      mark.dataset.annId = ann.id;
      target.parentNode.insertBefore(mark, target);
      mark.appendChild(target);
      if (i === slices.length - 1) {
        lastMark = mark;
      }
    }

    if (lastMark && ann.note && ann.note.trim().length > 0) {
      const pin = document.createElement("span");
      pin.className = `epub-note-pin epub-color-${ann.color}`;
      pin.dataset.annId = ann.id;
      pin.title = ann.note;
      pin.textContent = "注";
      lastMark.after(pin);
    }
  }

  function applyTextAnnotations() {
    const body = getBody();
    if (!body) return;
    clearMarks(body);
    if (!state.textAnnotations.length) return;

    const initial = collectTextNodes(body);
    const resolved = [];
    for (const ann of state.textAnnotations) {
      const span = resolveAnnotationSpan(initial.fullText, ann);
      if (span && span.end > span.start) {
        resolved.push({ ann, start: span.start, end: span.end });
      }
    }
    if (!resolved.length) return;

    resolved.sort((a, b) => a.start - b.start || a.end - b.end);

    let hasOverlap = false;
    for (let i = 1; i < resolved.length; i++) {
      if (resolved[i].start < resolved[i - 1].end) {
        hasOverlap = true;
        break;
      }
    }

    if (!hasOverlap) {
      // Fast O(N + M) path: apply from the end of the document backwards so splitting
      // later Text nodes never invalidates earlier entries in `initial.nodes`.
      for (let i = resolved.length - 1; i >= 0; i--) {
        const { ann, start, end } = resolved[i];
        const slices = [];
        for (const entry of initial.nodes) {
          if (entry.end <= start || entry.start >= end) continue;
          const localStart = Math.max(0, start - entry.start);
          const localEnd = Math.min(entry.node.nodeValue.length, end - entry.start);
          if (localEnd > localStart) {
            slices.push({ node: entry.node, localStart, localEnd });
          }
        }
        wrapSlicesForAnnotation(slices, ann);
      }
      return;
    }

    // Fallback for overlapping highlights: re-walk DOM per annotation so nested marks stay valid.
    for (const item of resolved) {
      const { nodes, fullText } = collectTextNodes(body);
      const span = resolveAnnotationSpan(fullText, item.ann);
      if (!span || span.end <= span.start) continue;

      const slices = [];
      for (const entry of nodes) {
        if (entry.end <= span.start || entry.start >= span.end) continue;
        const localStart = Math.max(0, span.start - entry.start);
        const localEnd = Math.min(entry.node.nodeValue.length, span.end - entry.start);
        if (localEnd > localStart) {
          slices.push({ node: entry.node, localStart, localEnd });
        }
      }
      wrapSlicesForAnnotation(slices, item.ann);
    }
  }

  function updateActiveClass(activeId) {
    state.activeId = activeId || null;
    const stage = getStage();
    if (!stage) return;
    stage.querySelectorAll(".epub-active").forEach((el) => el.classList.remove("epub-active"));
    if (!state.activeId) return;
    const escaped = CSS.escape(state.activeId);
    stage.querySelectorAll(`[data-ann-id="${escaped}"]`).forEach((el) => {
      el.classList.add("epub-active");
    });
  }

  function renderAreaBoxes() {
    const stage = getStage();
    const body = getBody();
    const layer = getAreaLayer();
    if (!stage || !body || !layer) return;

    layer.innerHTML = "";
    const stageRect = stage.getBoundingClientRect();
    const bodyRect = body.getBoundingClientRect();
    const bodyLeft = bodyRect.left - stageRect.left;
    const bodyWidth = Math.max(bodyRect.width, 1);

    for (const ann of state.areaAnnotations) {
      const anchor =
        body.querySelector(`[data-epub-block="${ann.block_index}"]`) || body;
      const anchorRect = anchor.getBoundingClientRect();
      const anchorTop = anchorRect.top - stageRect.top;

      const left = bodyLeft + ann.x_ratio * bodyWidth;
      const top = anchorTop + ann.y_offset_px;
      const width = Math.max(24, ann.width_ratio * bodyWidth);
      const height = Math.max(24, ann.height_px);

      const box = document.createElement("div");
      box.className = `epub-area-box epub-color-${ann.color}${
        state.activeId === ann.id ? " epub-active" : ""
      }`;
      box.dataset.annId = ann.id;
      box.style.left = `${Math.round(left)}px`;
      box.style.top = `${Math.round(top)}px`;
      box.style.width = `${Math.round(width)}px`;
      box.style.height = `${Math.round(height)}px`;

      const badge = document.createElement("span");
      badge.className = `epub-area-badge epub-color-${ann.color}`;
      badge.textContent =
        ann.note && ann.note.trim().length > 0 ? `批注: ${ann.note.trim()}` : "区域框";
      box.appendChild(badge);
      layer.appendChild(box);
    }
  }

  function computeSelectionPayload() {
    const body = getBody();
    if (!body) return null;
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) return null;

    const range = sel.getRangeAt(0);
    if (!body.contains(range.commonAncestorContainer)) return null;
    const exact = range.toString();
    if (!exact || exact.trim().length === 0) return null;

    // Measure UTF-16 offset by computing range from body start to selection start/end.
    const preRange = document.createRange();
    preRange.selectNodeContents(body);
    preRange.setEnd(range.startContainer, range.startOffset);
    // Strip any note-pin characters from offset measurement.
    const startOffset = measureCleanLength(preRange);
    const endOffset = startOffset + exact.length;

    const { fullText } = collectTextNodes(body);
    const prefix = fullText.slice(Math.max(0, startOffset - 24), startOffset);
    const suffix = fullText.slice(endOffset, Math.min(fullText.length, endOffset + 24));

    const rect = range.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return null;

    return {
      kind: "selection",
      rect: [rect.left, rect.top, rect.width, rect.height],
      start_offset: startOffset,
      end_offset: endOffset,
      exact,
      prefix,
      suffix,
    };
  }

  function measureCleanLength(range) {
    const frag = range.cloneContents();
    frag.querySelectorAll(".epub-note-pin").forEach((n) => n.remove());
    return frag.textContent ? frag.textContent.length : 0;
  }

  function findNearestBlock(body, stageTopY, stageRect) {
    const blocks = Array.from(body.querySelectorAll("[data-epub-block]"));
    if (!blocks.length) return { index: 0, blockTop: body.getBoundingClientRect().top - stageRect.top };
    let best = blocks[0];
    let bestDist = Infinity;
    for (const blk of blocks) {
      const r = blk.getBoundingClientRect();
      const top = r.top - stageRect.top;
      const bottom = r.bottom - stageRect.top;
      if (stageTopY >= top && stageTopY <= bottom) {
        best = blk;
        break;
      }
      const dist = Math.abs(stageTopY - top);
      if (dist < bestDist) {
        bestDist = dist;
        best = blk;
      }
    }
    const r = best.getBoundingClientRect();
    return {
      index: Number(best.dataset.epubBlock || 0),
      blockTop: r.top - stageRect.top,
    };
  }

  function extractAreaSnippet(body, boxViewportRect) {
    const candidates = Array.from(
      body.querySelectorAll("[data-epub-block], figcaption, img"),
    );
    const snippets = [];
    for (const el of candidates) {
      const r = el.getBoundingClientRect();
      const overlaps =
        r.right >= boxViewportRect.left &&
        r.left <= boxViewportRect.right &&
        r.bottom >= boxViewportRect.top &&
        r.top <= boxViewportRect.bottom;
      if (!overlaps) continue;
      if (el.tagName === "IMG" && el.alt) {
        snippets.push(`[插图: ${el.alt}]`);
      } else {
        const text = (el.textContent || "").trim().replace(/\s+/g, " ");
        if (text) snippets.push(text.slice(0, 72));
      }
      if (snippets.length >= 2) break;
    }
    return snippets.join(" · ").slice(0, 110);
  }

  function bindGlobalEvents() {
    document.addEventListener("mouseup", (event) => {
      const body = getBody();
      if (!body || state.tool !== "select") return;
      if (!body.contains(event.target)) return;
      // Delay one microtask so collapsed click selections settle.
      setTimeout(() => {
        const payload = computeSelectionPayload();
        if (payload) emit(payload);
      }, 15);
    });

    document.addEventListener("click", (event) => {
      const target = event.target instanceof Element ? event.target : null;
      if (!target) return;

      // Internal EPUB chapter link interception.
      const link = target.closest("a[data-epub-href]");
      if (link) {
        event.preventDefault();
        emit({ kind: "navigate_href", href: link.dataset.epubHref });
        return;
      }

      // External links inside the chapter open in the system default browser
      // (WKWebView does not create popup windows for target="_blank").
      const extLink = target.closest("#epub-chapter-body a[href]");
      if (extLink) {
        const href = (extLink.getAttribute("href") || "").trim();
        if (
          href.startsWith("http://") ||
          href.startsWith("https://") ||
          href.startsWith("mailto:")
        ) {
          event.preventDefault();
          emit({ kind: "open_external_url", url: href });
          return;
        }
      }

      // Clicking an existing highlight mark, note pin, or area box opens its callout popover.
      const annEl = target.closest("[data-ann-id]");
      if (annEl && (getStage()?.contains(annEl) || false)) {
        const sel = window.getSelection();
        if (sel && !sel.isCollapsed) return;
        event.stopPropagation();
        const rect = annEl.getBoundingClientRect();
        emit({
          kind: "open_annotation",
          id: annEl.dataset.annId,
          rect: [rect.left, rect.top, rect.width, rect.height],
        });
      }
    });

    // Drag-to-draw Area Box mode on the chapter stage.
    document.addEventListener("pointerdown", (event) => {
      if (state.tool !== "area_box" || event.button !== 0) return;
      const stage = getStage();
      const layer = getAreaLayer();
      if (!stage || !layer || !stage.contains(event.target)) return;
      if (event.target instanceof Element && event.target.closest(".epub-area-box")) {
        return;
      }
      event.preventDefault();
      const stageRect = stage.getBoundingClientRect();
      const startX = event.clientX - stageRect.left;
      const startY = event.clientY - stageRect.top;
      const draft = document.createElement("div");
      draft.className = `epub-area-draft epub-color-${state.color}`;
      draft.style.left = `${startX}px`;
      draft.style.top = `${startY}px`;
      draft.style.width = "0px";
      draft.style.height = "0px";
      layer.appendChild(draft);
      state.drag = { startX, startY, curX: startX, curY: startY, draft, stageRect };
    });

    document.addEventListener("pointermove", (event) => {
      if (!state.drag) return;
      const stage = getStage();
      if (!stage) return;
      const stageRect = stage.getBoundingClientRect();
      state.drag.stageRect = stageRect;
      const curX = Math.max(0, Math.min(stageRect.width, event.clientX - stageRect.left));
      const curY = Math.max(0, Math.min(stageRect.height, event.clientY - stageRect.top));
      state.drag.curX = curX;
      state.drag.curY = curY;

      const left = Math.min(state.drag.startX, curX);
      const top = Math.min(state.drag.startY, curY);
      const width = Math.abs(curX - state.drag.startX);
      const height = Math.abs(curY - state.drag.startY);
      Object.assign(state.drag.draft.style, {
        left: `${Math.round(left)}px`,
        top: `${Math.round(top)}px`,
        width: `${Math.round(width)}px`,
        height: `${Math.round(height)}px`,
      });
    });

    document.addEventListener("pointerup", () => {
      if (!state.drag) return;
      const { startX, startY, curX, curY, draft } = state.drag;
      draft.remove();
      state.drag = null;

      const stage = getStage();
      const body = getBody();
      if (!stage || !body) return;

      const left = Math.min(startX, curX);
      const top = Math.min(startY, curY);
      const width = Math.abs(curX - startX);
      const height = Math.abs(curY - startY);
      if (width < 18 || height < 18) return;

      const stageRect = stage.getBoundingClientRect();
      const bodyRect = body.getBoundingClientRect();
      const bodyLeft = bodyRect.left - stageRect.left;
      const bodyWidth = Math.max(bodyRect.width, 1);

      const anchor = findNearestBlock(body, top, stageRect);
      const xRatio = Math.max(0, Math.min(0.95, (left - bodyLeft) / bodyWidth));
      const widthRatio = Math.max(0.05, Math.min(1.0 - xRatio, width / bodyWidth));
      const yOffsetPx = top - anchor.blockTop;

      const viewportRect = {
        left: stageRect.left + left,
        top: stageRect.top + top,
        right: stageRect.left + left + width,
        bottom: stageRect.top + top + height,
      };
      const snippet = extractAreaSnippet(body, viewportRect);

      emit({
        kind: "create_area_box",
        block_index: anchor.index,
        x_ratio: xRatio,
        y_offset_px: yOffsetPx,
        width_ratio: widthRatio,
        height_px: height,
        snippet,
        rect: [viewportRect.left, viewportRect.top, width, height],
      });
    });

    window.addEventListener("resize", () => renderAreaBoxes());

    // Reliable window-level keyboard shortcuts (skipping editable inputs except Cmd+K / Cmd+O).
    window.addEventListener("keydown", (event) => {
      const target = event.target instanceof Element ? event.target : null;
      const inEditable = Boolean(
        target &&
          (target.tagName === "INPUT" ||
            target.tagName === "TEXTAREA" ||
            target.tagName === "SELECT" ||
            target.isContentEditable),
      );
      const mod = event.metaKey || event.ctrlKey;
      const key = event.key;

      if (mod && key.toLowerCase() === "k") {
        event.preventDefault();
        emit({ kind: "shortcut", action: "toggle_search" });
        return;
      }
      if (mod && key.toLowerCase() === "o") {
        event.preventDefault();
        emit({ kind: "shortcut", action: "open_epub" });
        return;
      }
      if (key === "Escape" && !inEditable) {
        emit({ kind: "shortcut", action: "escape" });
        return;
      }
      if (inEditable || !mod) return;

      let action = null;
      if (key === "[") action = "prev_chapter";
      else if (key === "]") action = "next_chapter";
      else if (key === "1") action = "color_1";
      else if (key === "2") action = "color_2";
      else if (key === "3") action = "color_3";
      else if (key === "4") action = "color_4";
      else if (key === "5") action = "color_5";
      else if (key === "=" || key === "+") action = "font_inc";
      else if (key === "-") action = "font_dec";
      else if (key === "0") action = "font_reset";
      else if (key === "\\" || key === "|") {
        action = event.shiftKey ? "toggle_inspector" : "toggle_toc";
      }

      if (action) {
        event.preventDefault();
        emit({ kind: "shortcut", action });
      }
    });

    // Throttled in-chapter scroll progress reporter so reopening a book resumes the exact spot.
    document.addEventListener(
      "scroll",
      (event) => {
        const target = event.target;
        if (!(target instanceof HTMLElement) || target.id !== "epub-reader-scroll") return;
        if (state.scrollReportTimer) clearTimeout(state.scrollReportTimer);
        state.scrollReportTimer = setTimeout(() => {
          const vp = document.getElementById("epub-reader-scroll");
          if (!vp) return;
          const maxScroll = Math.max(0, vp.scrollHeight - vp.clientHeight);
          const ratio = maxScroll > 0 ? Math.max(0, Math.min(1, vp.scrollTop / maxScroll)) : 0;
          emit({ kind: "scroll_progress", ratio });
        }, 700);
      },
      true,
    );
  }

  bindGlobalEvents();

  window.__epubReader = {
    attachEmitter(fn) {
      state.emit = fn;
    },
    setTool(tool, color) {
      state.tool = tool || "select";
      state.color = color || "yellow";
      const stage = getStage();
      if (stage) stage.dataset.tool = state.tool;
    },
    syncAnnotations(textList, areaList) {
      state.textAnnotations = Array.isArray(textList) ? textList : [];
      state.areaAnnotations = Array.isArray(areaList) ? areaList : [];
      applyTextAnnotations();
      renderAreaBoxes();
      const body = getBody();
      if (body && !state.observer && typeof ResizeObserver !== "undefined") {
        state.observer = new ResizeObserver(() => renderAreaBoxes());
        state.observer.observe(body);
      }
      if (state.pendingScrollAnnId) {
        const targetId = state.pendingScrollAnnId;
        const stage = getStage();
        if (stage && stage.querySelector(`[data-ann-id="${CSS.escape(targetId)}"]`)) {
          state.pendingScrollAnnId = null;
          this.scrollToAnnotation(targetId);
        }
      }
      if (state.pendingScrollMatch) {
        const pending = state.pendingScrollMatch;
        state.pendingScrollMatch = null;
        this.scrollToMatch(pending.query, pending.occurrence);
      } else if (state.pendingRestoreScroll !== null) {
        const ratio = state.pendingRestoreScroll;
        state.pendingRestoreScroll = null;
        this.restoreScrollRatio(ratio);
      }
    },
    setActiveAnnotation(id) {
      updateActiveClass(id);
    },
    clearSelection() {
      const sel = window.getSelection();
      if (sel) sel.removeAllRanges();
    },
    restoreScrollRatio(ratio) {
      const vp = document.getElementById("epub-reader-scroll");
      const clamped = Math.max(0, Math.min(1, Number(ratio) || 0));
      if (!vp) {
        state.pendingRestoreScroll = clamped;
        return;
      }
      const apply = () => {
        const maxScroll = Math.max(0, vp.scrollHeight - vp.clientHeight);
        if (maxScroll > 0) {
          vp.scrollTop = Math.round(clamped * maxScroll);
        }
      };
      requestAnimationFrame(() => {
        apply();
        // Re-apply once more after layout settles (e.g. images/fonts painted).
        setTimeout(apply, 120);
      });
    },
    scrollToFragment(fragment) {
      if (!fragment) {
        // Avoid clobbering an explicit jump to an annotation, search hit, or saved scroll restore.
        if (
          state.pendingScrollAnnId ||
          state.pendingScrollMatch ||
          state.pendingRestoreScroll !== null
        ) {
          return;
        }
        const vp = document.getElementById("epub-reader-scroll");
        if (vp) vp.scrollTop = 0;
        return;
      }
      const el = document.getElementById(fragment);
      if (el) el.scrollIntoView({ behavior: "smooth", block: "start" });
    },
    scrollToMatch(query, occurrence) {
      const body = getBody();
      const stage = getStage();
      const layer = getAreaLayer();
      const vp = document.getElementById("epub-reader-scroll");
      if (!body || !stage || !layer || !query) return;

      const needle = String(query).trim().toLowerCase();
      if (!needle) return;

      const { nodes, fullText } = collectTextNodes(body);
      const lower = fullText.toLowerCase();
      const targetOcc = Math.max(0, Number(occurrence) || 0);

      let from = 0;
      let matchStart = -1;
      let firstStart = -1;
      let count = 0;
      while (from <= lower.length) {
        const found = lower.indexOf(needle, from);
        if (found < 0) break;
        if (firstStart < 0) firstStart = found;
        if (count === targetOcc) {
          matchStart = found;
          break;
        }
        count += 1;
        from = found + Math.max(1, needle.length);
      }
      if (matchStart < 0) matchStart = firstStart;
      if (matchStart < 0) {
        // Chapter DOM may still be swapping; defer until `syncAnnotations` paints.
        state.pendingScrollMatch = { query, occurrence: targetOcc };
        return;
      }

      const matchEnd = matchStart + needle.length;
      let startNode = null;
      let startOffset = 0;
      let endNode = null;
      let endOffset = 0;
      for (const entry of nodes) {
        if (!startNode && matchStart >= entry.start && matchStart < entry.end) {
          startNode = entry.node;
          startOffset = matchStart - entry.start;
        }
        if (matchEnd > entry.start && matchEnd <= entry.end) {
          endNode = entry.node;
          endOffset = matchEnd - entry.start;
          break;
        }
      }
      if (!startNode || !endNode) return;

      const range = document.createRange();
      range.setStart(startNode, startOffset);
      range.setEnd(endNode, endOffset);
      const rects = Array.from(range.getClientRects()).filter((r) => r.width > 0 && r.height > 0);
      if (!rects.length) return;

      // Scroll viewport smoothly to center the matched phrase.
      const firstRect = rects[0];
      if (vp) {
        const vpRect = vp.getBoundingClientRect();
        const delta = firstRect.top - vpRect.top - vpRect.height * 0.38;
        vp.scrollTo({ top: Math.max(0, vp.scrollTop + delta), behavior: "smooth" });
      }

      // Render non-destructive flash highlight boxes on the overlay layer (zero text DOM mutation).
      layer.querySelectorAll(".epub-search-flash").forEach((el) => el.remove());
      const stageRect = stage.getBoundingClientRect();
      for (const r of rects) {
        const box = document.createElement("div");
        box.className = "epub-search-flash";
        box.style.left = `${Math.round(r.left - stageRect.left - 2)}px`;
        box.style.top = `${Math.round(r.top - stageRect.top - 1)}px`;
        box.style.width = `${Math.round(r.width + 4)}px`;
        box.style.height = `${Math.round(r.height + 2)}px`;
        layer.appendChild(box);
      }
      if (state.flashTimer) clearTimeout(state.flashTimer);
      state.flashTimer = setTimeout(() => {
        const currentLayer = getAreaLayer();
        if (currentLayer) {
          currentLayer.querySelectorAll(".epub-search-flash").forEach((el) => el.remove());
        }
        state.flashTimer = null;
      }, 2400);
    },
    scrollToAnnotation(id) {
      const stage = getStage();
      if (!stage || !id) return;
      const el = stage.querySelector(`[data-ann-id="${CSS.escape(id)}"]`);
      if (!el) {
        // Defer until the next `syncAnnotations` finishes painting after a chapter change.
        state.pendingScrollAnnId = id;
        return;
      }
      state.pendingScrollAnnId = null;
      el.scrollIntoView({ behavior: "smooth", block: "center" });
      el.classList.remove("epub-flash");
      void el.offsetWidth;
      el.classList.add("epub-flash");
    },
  };
})();
