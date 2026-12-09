/* ==========================================================================
   Namaz — article page with the comment thread.
   Vanilla JavaScript: local votes/bookmarks, comment folding, lightbox,
   code copying and small UI helpers.
   ========================================================================== */

(() => {
  "use strict";

  // При перезагрузке страница должна открываться сверху, а не возвращаться
  // к якорю #comment_… после нажатия «Посмотреть».
  const isReload =
    performance.getEntriesByType?.("navigation")?.[0]?.type === "reload";

  if (isReload) {
    if ("scrollRestoration" in history) history.scrollRestoration = "manual";
    try {
      history.replaceState(null, "", window.location.pathname + window.location.search);
    } catch {
      /* file:// может запрещать replaceState */
    }
    window.scrollTo(0, 0);
  }

  const STORAGE_PREFIX = "namaz-page";
  const STORAGE = {
    votes: `${STORAGE_PREFIX}:votes`,
    articleVote: `${STORAGE_PREFIX}:article-vote`,
    bookmarks: `${STORAGE_PREFIX}:bookmarks`,
    articleBookmark: `${STORAGE_PREFIX}:article-bookmark`,
  };

  const $ = (selector, root = document) => root.querySelector(selector);
  const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];

  function disableButtons(root = document) {
    $$("button", root).forEach((button) => {
      if (button.classList.contains("code-copy")) return;
      button.disabled = true;
      button.tabIndex = -1;
    });
  }

  /* --- Storage helpers ---------------------------------------------------- */

  function read(key, fallback) {
    try {
      const raw = localStorage.getItem(key);
      return raw === null ? fallback : JSON.parse(raw);
    } catch {
      return fallback;
    }
  }

  function write(key, value) {
    try {
      localStorage.setItem(key, JSON.stringify(value));
    } catch {
      /* storage may be unavailable (private mode, file://) */
    }
  }

  /* --- Toast -------------------------------------------------------------- */

  const toastEl = $(".toast");
  let toastTimer = 0;

  function toast(message) {
    if (!toastEl) return;
    toastEl.textContent = message;
    toastEl.classList.add("is-visible");
    clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      toastEl.classList.remove("is-visible");
    }, 2200);
  }

  /* --- Clipboard ---------------------------------------------------------- */

  async function copyText(text) {
    try {
      if (navigator.clipboard && window.isSecureContext) {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch {
      /* fall through to the legacy path */
    }

    const field = document.createElement("textarea");
    field.value = text;
    field.setAttribute("readonly", "");
    field.style.position = "fixed";
    field.style.top = "-1000px";
    field.style.opacity = "0";
    document.body.append(field);
    field.select();

    let ok = false;
    try {
      ok = document.execCommand("copy");
    } catch {
      ok = false;
    }
    field.remove();
    return ok;
  }

  function pageUrlWithoutHash() {
    return window.location.href.split("#")[0];
  }

  function commentUrl(id) {
    return `${pageUrlWithoutHash()}#comment_${id}`;
  }

  async function copyCommentLink(id) {
    const ok = await copyText(commentUrl(id));
    toast(ok ? "Ссылка на комментарий скопирована" : "Не удалось скопировать ссылку");
  }

  /* --- Scores ------------------------------------------------------------- */

  function formatScore(value) {
    return value > 0 ? `+${value}` : String(value);
  }

  function scoreClass(value) {
    if (value > 0) return "positive";
    if (value < 0) return "negative";
    return "";
  }

  function paintScore(element, value) {
    const score = formatScore(value);
    element.textContent = score;
    element.classList.toggle("positive", value > 0);
    element.classList.toggle("negative", value < 0);
    if (element.dataset.label) {
      element.setAttribute("aria-label", `${element.dataset.label}: ${score}`);
    }
  }

  /* --- Comments from JSON ------------------------------------------------- */

  function escapeHtml(value) {
    return String(value ?? "").replace(/[&<>"']/g, (ch) => ({
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    }[ch]));
  }

  function iconSvg(name, size = 24, className = "") {
    const cls = className ? ` class="${className}"` : "";
    return `<svg${cls} width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true"><use href="#i-${name}"></use></svg>`;
  }

  const SHORT_MONTHS = [
    "янв", "фев", "мар", "апр", "мая", "июн",
    "июл", "авг", "сен", "окт", "ноя", "дек",
  ];

  function absoluteCommentDate(published) {
    const value = published.datetime || "";
    const date = new Date(value);
    if (!value || Number.isNaN(date.getTime())) {
      return published.label || "";
    }
    const day = date.getUTCDate();
    const month = SHORT_MONTHS[date.getUTCMonth()];
    const hours = String(date.getUTCHours()).padStart(2, "0");
    const minutes = String(date.getUTCMinutes()).padStart(2, "0");
    return `${day} ${month} в ${hours}:${minutes}`;
  }

  // Comment body HTML may carry links.  Keep them clickable, but only the
  // schemes a comment can legitimately use, and always open them in a new
  // tab without handing the referrer to the target site.
  function sanitizeBodyHtml(html) {
    const template = document.createElement("template");
    template.innerHTML = String(html || "");
    $$("a", template.content).forEach((link) => {
      const href = String(link.getAttribute("href") || "").trim();
      if (!/^(https?:|mailto:)/i.test(href)) {
        link.replaceWith(...link.childNodes);
        return;
      }
      link.setAttribute("href", href);
      link.setAttribute("target", "_blank");
      link.setAttribute("rel", "noopener nofollow");
    });
    return template.innerHTML;
  }

  function renderComment(comment, level = 0, options = {}) {
    const { pinned = false, preview = false } = options;
    const id = comment.id;
    const author = comment.author || {};
    const name = author.name || "";
    // В верхней рамке показываем только сам закреплённый комментарий:
    // его ответы уже есть в обычном дереве ниже.
    const replies = preview
      ? []
      : Array.isArray(comment.replies)
        ? comment.replies
        : [];
    const score = Number(comment.score?.value ?? 0);
    const muted = score < 0;
    const mutedStyle = muted
      ? ` style="opacity:${Math.max(0.5, 0.9 + score * 0.1).toFixed(1)}"`
      : "";
    const published = comment.published || {};
    const edited = comment.edited ? iconSvg("pencil", 12, "comment-edited") : "";
    const parentId = comment.parentId == null ? "" : String(comment.parentId);
    const publishedTime = published.datetime ? Date.parse(published.datetime) : NaN;
    const timestamp = Number.isFinite(publishedTime)
      ? String(Math.floor(publishedTime / 1000))
      : "";
    const permalink = comment.permalink || `index.html#comment_${id}`;
    const articleAuthor = author.isArticleAuthor ? "true" : "false";

    const classes = ["comment-thread"];
    if (replies.length) classes.push("has-replies");
    if (pinned) classes.push("is-pinned");

    const threadId = preview ? `pinned-comment_${id}` : `comment_${id}`;
    const breadcrumb = pinned
      ? ""
      : replies.length
        ? `<button class="comment-breadcrumbs" type="button" aria-expanded="true" aria-label="Свернуть ветку" title="Свернуть ветку"><span class="comment-circle"></span></button>`
        : `<span class="comment-breadcrumbs is-leaf" aria-hidden="true"><span class="comment-circle"></span></span>`;

    const profileUrl = String(author.url || "").trim();
    const profileAttrs = profileUrl
      ? ` href="${escapeHtml(profileUrl)}" target="_blank" rel="noopener noreferrer"`
      : "";
    const avatarImage = comment.avatar
      ? `<img src="${escapeHtml(comment.avatar)}" alt="" width="24" height="24" loading="lazy">`
      : "";
    const avatar = profileUrl && avatarImage
      ? `<a class="avatar"${profileAttrs} aria-label="Профиль ${escapeHtml(name)}">${avatarImage}</a>`
      : `<span class="avatar">${avatarImage}</span>`;
    const parentButton =
      level > 0
        ? `<button class="comment-head-btn" type="button" title="Показать предыдущий комментарий" aria-label="Показать предыдущий комментарий">${iconSvg("small-arrow")}</button>`
        : "";
    const reply = preview
      ? `<a class="view-btn" href="#comment_${escapeHtml(id)}">Посмотреть</a>`
      : `<button class="reply-btn" type="button">Ответить</button>`;
    const timeTitle = published.title
      ? ` title="${escapeHtml(published.title)}"`
      : "";
    const bodyHtml = sanitizeBodyHtml(comment.body?.html);

    return `<div class="${classes.join(" ")}" id="${threadId}" data-comment-id="${escapeHtml(id)}" data-level="${level}" data-pinned="${comment.pinned ? "true" : "false"}" style="--level:${level}">
<article class="comment" data-id="${escapeHtml(id)}" data-parent-id="${escapeHtml(parentId)}" data-author="${escapeHtml(name)}" data-timestamp="${timestamp}" data-depth="${level}" data-score="${score}" data-permalink="${escapeHtml(permalink)}" data-edited="${comment.edited ? "true" : "false"}" data-article-author="${articleAuthor}" data-preview="${preview ? "true" : "false"}" aria-label="Комментарий ${escapeHtml(id)}${name ? `, автор ${escapeHtml(name)}` : ""}">
${breadcrumb}
<div class="comment-indent">
<div class="comment-main">
<header class="comment-head">
${avatar}
<div class="comment-meta">
${profileUrl
  ? `<a class="comment-author"${profileAttrs}>${escapeHtml(name)}</a>`
  : `<span class="comment-author">${escapeHtml(name)}</span>`}
<span class="comment-time"><time datetime="${escapeHtml(published.datetime || "")}" data-timestamp="${timestamp}"${timeTitle}>${escapeHtml(absoluteCommentDate(published))}</time>${edited}</span>
</div>
${parentButton}
</header>
<div class="comment-body${muted ? " is-muted" : ""}"${mutedStyle}>${bodyHtml}</div>
</div>
<footer class="comment-foot">
<div class="vote" data-comment-id="${escapeHtml(id)}" data-base="${score}" data-label="Рейтинг комментария">
<button class="vote-btn up" type="button" title="Нравится" aria-label="Нравится" aria-pressed="false">${iconSvg("vote")}</button>
<span class="vote-score ${scoreClass(score)}" data-label="Рейтинг комментария" aria-label="Рейтинг комментария: ${escapeHtml(formatScore(score))}">${formatScore(score)}</span>
<button class="vote-btn down" type="button" title="Не нравится" aria-label="Не нравится" aria-pressed="false">${iconSvg("vote")}</button>
</div>
${reply}
<button class="bookmark-btn" type="button" title="Добавить в закладки" aria-label="Добавить в закладки" aria-pressed="false">${iconSvg("favorite")}</button>
<button class="more-btn" type="button" title="Ещё" aria-label="Ещё">${iconSvg("dots")}</button>
</footer>
</div>
</article>
${replies.length ? `<div class="replies">${replies.map((child) => renderComment(child, level + 1)).join("")}</div>` : ""}
</div>`;
  }

  function renderComments(data) {
    const tree = $(".comments-tree");
    if (!tree) return;

    const comments = Array.isArray(data.comments) ? data.comments : [];
    const pinned = comments.filter((comment) => comment.pinned);
    let html = "";

    if (pinned.length) {
      html += `<div class="pinned-comments"><div class="pinned-comments-header">${iconSvg("pinned")}<span>Закреплённые комментарии</span></div>${pinned
        .map((comment) => renderComment(comment, 0, { pinned: true, preview: true }))
        .join("")}</div>`;
    }

    html += comments.map((comment) => renderComment(comment)).join("");
    tree.innerHTML = html;
    disableButtons(tree);

    const count = Number(data.count) || comments.length;
    $$(".comments-count").forEach((element) => {
      element.textContent = String(count);
      if (element.dataset.label) {
        element.setAttribute("aria-label", `${element.dataset.label}: ${count}`);
      }
    });
    $$(".comments-link .action-count").forEach((element) => {
      element.textContent = String(count);
    });
    $$(".comments-link").forEach((element) => {
      element.setAttribute("aria-label", `Комментарии: ${count}`);
      element.setAttribute("title", `Комментарии: ${count}`);
    });
  }

  async function loadComments() {
    const tree = $(".comments-tree");
    if (!tree) return;

    const source = tree.dataset.commentsSrc || "comments.json";
    try {
      const response = await fetch(source, { cache: "no-cache" });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      renderComments(await response.json());
      initCommentVotes();
      initCommentBookmarks();
      initCommentFolding();
      initReplyButtons();
      initParentButtons();
      initMoreButtons();

      if (!isReload && window.location.hash) {
        const target = document.getElementById(window.location.hash.slice(1));
        target?.scrollIntoView();
      }
    } catch (error) {
      tree.innerHTML =
        '<p class="comments-error">Не удалось загрузить комментарии из comments.json. Откройте страницу через локальный сервер.</p>';
      console.error(error);
    } finally {
      tree.removeAttribute("aria-busy");
    }
  }

  /* --- Comment votes ------------------------------------------------------ */

  const commentVotes = read(STORAGE.votes, {});

  function initCommentVote(container) {
    const id = container.dataset.commentId;
    if (!id) return;

    const base = Number(container.dataset.base) || 0;
    const scoreEl = $(".vote-score", container);
    const up = $(".vote-btn.up", container);
    const down = $(".vote-btn.down", container);
    let vote = Number(commentVotes[id]) || 0;

    const render = () => {
      const total = base + vote;
      paintScore(scoreEl, total);

      const body = container.closest(".comment-main")?.querySelector(".comment-body");
      if (body) {
        if (total < 0) {
          body.classList.add("is-muted");
          body.style.opacity = Math.max(0.5, 0.9 + total * 0.1).toFixed(1);
        } else {
          body.classList.remove("is-muted");
          body.style.removeProperty("opacity");
        }
      }

      up.classList.toggle("is-active", vote === 1);
      down.classList.toggle("is-active", vote === -1);
      up.setAttribute("aria-pressed", String(vote === 1));
      down.setAttribute("aria-pressed", String(vote === -1));
    };

    up?.addEventListener("click", () => {
      vote = vote === 1 ? 0 : 1;
      commentVotes[id] = vote;
      write(STORAGE.votes, commentVotes);
      render();
    });

    down?.addEventListener("click", () => {
      vote = vote === -1 ? 0 : -1;
      commentVotes[id] = vote;
      write(STORAGE.votes, commentVotes);
      render();
    });

    render();
  }

  function initCommentVotes() {
    $$(".vote[data-comment-id]").forEach(initCommentVote);
  }

  /* --- Article vote ------------------------------------------------------- */

  function initArticleVote() {
    const container = $(".action-vote");
    if (!container) return;

    const base = Number(container.dataset.base) || 0;
    const scoreEl = $(".vote-score", container);
    const up = $(".vote-btn.up", container);
    const down = $(".vote-btn.down", container);
    let vote = Number(read(STORAGE.articleVote, 0)) || 0;

    const render = () => {
      const total = base + vote;
      paintScore(scoreEl, total);

      const body = container.closest(".comment-main")?.querySelector(".comment-body");
      if (body) {
        if (total < 0) {
          body.classList.add("is-muted");
          body.style.opacity = Math.max(0.5, 0.9 + total * 0.1).toFixed(1);
        } else {
          body.classList.remove("is-muted");
          body.style.removeProperty("opacity");
        }
      }

      up.classList.toggle("is-active", vote === 1);
      down.classList.toggle("is-active", vote === -1);
      up.setAttribute("aria-pressed", String(vote === 1));
      down.setAttribute("aria-pressed", String(vote === -1));
    };

    up?.addEventListener("click", () => {
      vote = vote === 1 ? 0 : 1;
      write(STORAGE.articleVote, vote);
      render();
      toast("Голос сохранён локально");
    });

    down?.addEventListener("click", () => {
      vote = vote === -1 ? 0 : -1;
      write(STORAGE.articleVote, vote);
      render();
      toast("Голос сохранён локально");
    });

    render();
  }

  initArticleVote();

  /* --- Comment bookmarks -------------------------------------------------- */

  const commentBookmarks = read(STORAGE.bookmarks, {});

  function initCommentBookmark(button) {
    const thread = button.closest(".comment-thread");
    const id = thread?.dataset.commentId;
    if (!id) return;

    const render = () => {
      button.classList.toggle("is-active", Boolean(commentBookmarks[id]));
      button.setAttribute("aria-pressed", String(Boolean(commentBookmarks[id])));
    };

    button.addEventListener("click", () => {
      commentBookmarks[id] = !commentBookmarks[id];
      write(STORAGE.bookmarks, commentBookmarks);
      render();
      toast(commentBookmarks[id] ? "Добавлено в закладки" : "Удалено из закладок");
    });

    render();
  }

  function initCommentBookmarks() {
    $$(".comment-foot .bookmark-btn").forEach(initCommentBookmark);
  }

  /* --- Article bookmark --------------------------------------------------- */

  function initArticleBookmark() {
    const button = $("[data-article-bookmark]");
    if (!button) return;

    const counter = $(".action-count", button);
    const baseCount = Number(button.dataset.count) || 0;
    let active = Boolean(read(STORAGE.articleBookmark, false));

    const render = () => {
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
      if (counter) counter.textContent = String(baseCount + (active ? 1 : 0));
      button.title = active ? "Убрать из закладок" : "Добавить в закладки";
    };

    button.addEventListener("click", () => {
      active = !active;
      write(STORAGE.articleBookmark, active);
      render();
      toast(active ? "Добавлено в закладки" : "Удалено из закладок");
    });

    render();
  }

  initArticleBookmark();

  /* --- Comment folding ---------------------------------------------------- */

  function setCollapsed(thread, collapsed) {
    thread.classList.toggle("is-collapsed", collapsed);
    const dot = thread.querySelector(":scope > .comment .comment-breadcrumbs");
    if (dot && dot.tagName === "BUTTON") {
      dot.setAttribute("aria-expanded", String(!collapsed));
      dot.title = collapsed ? "Развернуть ветку" : "Свернуть ветку";
    }
  }

  function initCommentFolding() {
    $$(".comment-thread.has-replies > .comment .comment-breadcrumbs").forEach((dot) => {
      dot.addEventListener("click", () => {
        const thread = dot.closest(".comment-thread");
        setCollapsed(thread, !thread.classList.contains("is-collapsed"));
      });
    });
  }

  /* --- Reply buttons (copy a deep link; the page is read-only) ------------ */

  function initReplyButtons() {
    $$(".reply-btn").forEach((button) => {
      button.addEventListener("click", () => {
        const thread = button.closest(".comment-thread");
        if (thread?.dataset.commentId) copyCommentLink(thread.dataset.commentId);
      });
    });
  }

  /* --- Jump to the parent comment ---------------------------------------- */

  function initParentButtons() {
    $$(".comment-head-btn").forEach((button) => {
      button.addEventListener("click", () => {
        const thread = button.closest(".comment-thread");
        const parent = thread?.parentElement?.closest(".comment-thread");
        if (!parent) return;
        parent.scrollIntoView({ behavior: "smooth", block: "center" });
      });
    });
  }

  /* --- RSS link copy ------------------------------------------------------ */

  const rssButton = $(".comments-rss");
  rssButton?.addEventListener("click", async () => {
    const ok = await copyText(rssButton.dataset.rssUrl || "");
    toast(ok ? "Ссылка на RSS скопирована" : "Не удалось скопировать ссылку");
  });

  /* --- "More" menu -------------------------------------------------------- */

  let openMenu = null;

  function closeMenu() {
    if (openMenu) {
      openMenu.remove();
      openMenu = null;
    }
  }

  function buildMenu(thread) {
    const menu = document.createElement("div");
    menu.className = "menu";

    const copy = document.createElement("button");
    copy.type = "button";
    copy.textContent = "Скопировать ссылку";
    copy.addEventListener("click", () => {
      closeMenu();
      copyCommentLink(thread.dataset.commentId);
    });
    menu.append(copy);

    if (thread.classList.contains("has-replies")) {
      const collapse = document.createElement("button");
      collapse.type = "button";
      collapse.textContent = thread.classList.contains("is-collapsed")
        ? "Развернуть ветку"
        : "Свернуть ветку";
      collapse.addEventListener("click", () => {
        closeMenu();
        setCollapsed(thread, !thread.classList.contains("is-collapsed"));
      });
      menu.append(collapse);
    }

    return menu;
  }

  function initMoreButtons() {
    $$(".more-btn").forEach((button) => {
      button.addEventListener("click", (event) => {
        event.stopPropagation();
        const thread = button.closest(".comment-thread");
        if (!thread) return;

        if (openMenu) {
          closeMenu();
          return;
        }

        const menu = buildMenu(thread);
        document.body.append(menu);

        const rect = button.getBoundingClientRect();
        const width = menu.offsetWidth;
        const height = menu.offsetHeight;

        const left = Math.max(
          8,
          Math.min(rect.right - width, window.innerWidth - width - 8)
        );
        let top = rect.bottom + 6;
        if (top + height > window.innerHeight - 8) {
          top = rect.top - height - 6;
        }

        menu.style.left = `${left}px`;
        menu.style.top = `${Math.max(8, top)}px`;
        openMenu = menu;
      });
    });
  }

  document.addEventListener("click", closeMenu);
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") closeMenu();
  });

  /* --- Article share ------------------------------------------------------ */

  $(".share-btn")?.addEventListener("click", async () => {
    const ok = await copyText(window.location.href);
    toast(ok ? "Ссылка на страницу скопирована" : "Не удалось скопировать ссылку");
  });

  /* --- Code copy ---------------------------------------------------------- */

  $$(".article-body pre").forEach((pre) => {
    const wrapper = document.createElement("div");
    wrapper.className = "code-block";
    pre.parentNode.insertBefore(wrapper, pre);
    wrapper.append(pre);

    const button = document.createElement("button");
    button.type = "button";
    button.className = "code-copy";
    button.textContent = "Копировать";
    wrapper.append(button);

    let resetTimer = 0;

    button.addEventListener("click", async () => {
      const ok = await copyText(pre.textContent.replace(/\s+$/, ""));
      button.textContent = ok ? "Скопировано" : "Ошибка";
      button.classList.toggle("is-done", ok);
      clearTimeout(resetTimer);
      resetTimer = window.setTimeout(() => {
        button.textContent = "Копировать";
        button.classList.remove("is-done");
      }, 1800);
    });
  });

  /* --- Image lightbox ----------------------------------------------------- */

  const lightbox = $(".lightbox");
  const lightboxImage = lightbox ? $("img", lightbox) : null;

  function closeLightbox() {
    if (!lightbox) return;
    lightbox.hidden = true;
    lightboxImage?.removeAttribute("src");
    document.body.classList.remove("is-locked");
  }

  function openLightbox(image) {
    if (!lightbox || !lightboxImage) return;
    lightboxImage.src = image.currentSrc || image.src;
    lightboxImage.alt = image.alt || "";
    lightbox.hidden = false;
    document.body.classList.add("is-locked");
  }

  $$(".article-body figure img").forEach((image) => {
    image.addEventListener("click", () => openLightbox(image));
  });

  lightbox?.addEventListener("click", closeLightbox);
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && lightbox && !lightbox.hidden) closeLightbox();
  });

  disableButtons();
  loadComments();
})();
