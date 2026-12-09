/* ==========================================================================
   Author commentary — a plain "?" in the comment header.
   Loads assets/author-commentary.json and replaces the parent-comment button
   with a "?" that opens the analysis in a side panel on click. Only the
   analysis text is shown: no titles, no source labels, no duplicate comment
   text.  Vanilla JavaScript, no dependencies, same style as app.js.
   ========================================================================== */

(() => {
  "use strict";

  const $ = (selector, root = document) => root.querySelector(selector);
  const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];

  const SOURCE = "assets/author-commentary.json";

  /* --- State --------------------------------------------------------------- */

  let commentary = null; // { nodes }
  let panel = null;
  let backdrop = null;
  let page = null;
  let currentTarget = null;
  let closeTimer = 0;

  /* --- Small helpers ------------------------------------------------------- */

  function sanitizeHtml(html) {
    // The JSON carries a strictly limited tag set (p/br/strong/em).
    // Belt-and-braces: strip scripts/events.
    return String(html)
      .replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, "")
      .replace(/\son\w+\s*=\s*"[^"]*"/gi, "")
      .replace(/\son\w+\s*=\s*'[^']*'/gi, "")
      .replace(/javascript:/gi, "");
  }

  function cleanBody(value) {
    // Some fragments end with a branch label ("Ветка 2. …" or
    // "Прочие голоса"). It is navigation, not analysis — drop it.
    const lines = String(value || "").split("\n");
    while (
      lines.length &&
      /^\s*(?:Ветка\s+\d+\.|Прочие голоса)(?:\s|<|$)/.test(lines[lines.length - 1])
    ) {
      lines.pop();
    }
    return lines.join("\n").trim();
  }

  function commentaryHtml(node) {
    const blocks = (node.sections || [])
      .map((section) => cleanBody(section.body))
      .filter(Boolean)
      .map((body) => `<p>${sanitizeHtml(body)}</p>`);
    const notes = (node.notes || [])
      .map((note) => cleanBody(note))
      .filter(Boolean)
      .map((note) => `<p>${sanitizeHtml(note)}</p>`);
    return blocks.concat(notes).join("");
  }

  /* --- Side panel ----------------------------------------------------------- */

  function ensurePanel() {
    if (panel) return panel;

    backdrop = document.createElement("div");
    backdrop.className = "ac-backdrop";
    backdrop.hidden = true;
    backdrop.addEventListener("click", () => closePanel());

    panel = document.createElement("aside");
    panel.className = "ac-panel";
    panel.id = "ac-panel";
    panel.hidden = true;
    panel.setAttribute("role", "dialog");
    panel.setAttribute("aria-modal", "true");
    panel.setAttribute("aria-label", "Разбор комментария");
    panel.innerHTML =
      '<div class="ac-panel-head">' +
      '<button class="ac-close" type="button" aria-label="Закрыть разбор" title="Закрыть">' +
      '<svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true">' +
      '<path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round"></path>' +
      "</svg></button>" +
      "</div>" +
      '<div class="ac-panel-body"></div>';

    document.body.append(backdrop, panel);

    $(".ac-close", panel).addEventListener("click", () => closePanel());
    return panel;
  }

  function openPanel(anchor, node) {
    const html = commentaryHtml(node);
    if (!html) return;

    const el = ensurePanel();
    clearTimeout(closeTimer);

    if (currentTarget && currentTarget !== anchor) {
      currentTarget.classList.remove("is-active");
      currentTarget.setAttribute("aria-expanded", "false");
    }
    currentTarget = anchor;

    const body = $(".ac-panel-body", el);
    body.innerHTML = html;
    body.scrollTop = 0;

    page = $(".container");
    if (page) page.setAttribute("inert", "");

    backdrop.hidden = false;
    el.hidden = false;
    // Flush the layout so the slide-in transition starts from off-screen.
    void el.offsetWidth;
    el.classList.add("is-open");
    backdrop.classList.add("is-open");
    document.body.classList.add("is-locked");

    anchor.classList.add("is-active");
    anchor.setAttribute("aria-expanded", "true");
    $(".ac-close", el).focus({ preventScroll: true });
  }

  function closePanel() {
    if (!panel || panel.hidden) return;

    const anchor = currentTarget;
    clearTimeout(closeTimer);

    panel.classList.remove("is-open");
    backdrop.classList.remove("is-open");
    document.body.classList.remove("is-locked");

    if (anchor) {
      anchor.classList.remove("is-active");
      anchor.setAttribute("aria-expanded", "false");
    }
    currentTarget = null;
    if (page) {
      page.removeAttribute("inert");
      page = null;
    }

    // Hide only after the slide-out finished, and only if nothing reopened it.
    closeTimer = window.setTimeout(() => {
      if (!panel || panel.classList.contains("is-open")) return;
      panel.hidden = true;
      backdrop.hidden = true;
    }, 260);

    if (anchor && anchor.isConnected) anchor.focus({ preventScroll: true });
  }

  /* --- "?" nodes ------------------------------------------------------------ */

  function attachNode(commentEl, node) {
    const head = commentEl.querySelector(
      ":scope > .comment-indent > .comment-main > .comment-head"
    );
    if (!head || head.querySelector(":scope > .ac-node")) return;

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "ac-node";
    btn.textContent = "?";
    btn.title = "Показать разбор комментария";
    btn.setAttribute("aria-label", "Показать разбор комментария");
    btn.setAttribute("aria-haspopup", "dialog");
    btn.setAttribute("aria-controls", "ac-panel");
    btn.setAttribute("aria-expanded", "false");

    btn.addEventListener("click", (event) => {
      event.preventDefault();
      if (currentTarget === btn && panel && !panel.hidden) {
        closePanel();
      } else {
        openPanel(btn, node);
      }
    });

    // The old arrow jumped to the parent comment. It is disabled on this
    // read-only page, so the "?" simply takes its place in the header.
    const parentButton = head.querySelector(":scope > .comment-head-btn");
    if (parentButton) {
      parentButton.replaceWith(btn);
    } else {
      head.append(btn);
    }
  }

  function attachAll() {
    if (!commentary) return;
    const tree = $(".comments-tree");
    if (!tree) return;

    $$(".comment", tree).forEach((commentEl) => {
      const id = commentEl.dataset.id;
      const node = id ? commentary.nodes[id] : null;
      if (node) attachNode(commentEl, node);
    });
  }

  /* --- Boot ----------------------------------------------------------------- */

  async function init() {
    try {
      const response = await fetch(SOURCE, { cache: "no-cache" });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      commentary = await response.json();
    } catch (error) {
      console.error("Author commentary: не удалось загрузить author-commentary.json", error);
      return;
    }

    // Wait for app.js to render the comment tree (it loads comments.json async).
    const tree = $(".comments-tree");
    if (!tree) return;

    if (tree.querySelector(".comment")) {
      attachAll();
    } else {
      const observer = new MutationObserver(() => {
        if (tree.querySelector(".comment")) {
          observer.disconnect();
          attachAll();
        }
      });
      observer.observe(tree, { childList: true, subtree: false });
    }

    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && panel && !panel.hidden) closePanel();
    });
  }

  init();
})();
