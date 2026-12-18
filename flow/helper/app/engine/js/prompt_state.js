() => {
  // Everything Flow's prompt box holds right now:
  //   text         the prompt as Flow shows it (mention chips read as their names)
  //   segments     the typed words between the chips
  //   mentions     the @ chips in the text, in order: {mediaId, name, valid}
  //                (Flow marks a chip invalid - mention-chip-invalid - when its
  //                image is no longer a reference, e.g. a replaced start frame)
  //   frames       frames mode: {start, end} media ids (null = empty slot)
  //   ingredients  image / ingredients mode: [{mediaId, disabled}] in order
  //                (disabled: Flow will not use it - over the model's cap, or
  //                the duration does not allow ingredients)
  //   loading      attached images still loading (ids not readable yet)
  const box = document.querySelector("flow-prompt-box");
  if (!box) return { ok: false, error: "Flow's prompt box is not on the page - open a project first." };
  const editor = box.querySelector('div.ProseMirror[contenteditable="true"]');
  const idOf = (img) => {
    if (!img) return null;
    const src = img.getAttribute("src") || img.currentSrc || "";
    const m = src.match(/\/image\/([0-9a-fA-F-]{36})/);
    if (m) return m[1];
    const t = src.match(/\/asb\/([A-Za-z0-9_\-]+)/);
    return t ? t[1] : null;
  };
  const chipOf = (host) => {
    const btn = host.querySelector("button.chip-container") || host.querySelector("button");
    return {
      mediaId: idOf(host.querySelector("img")),
      disabled: !!(btn && /disabled/.test(btn.className || "")),
    };
  };
  let text = "";
  if (editor) {
    const clone = editor.cloneNode(true);
    clone.querySelectorAll(".prosemirror-placeholder, .ProseMirror-separator, .ProseMirror-trailingBreak").forEach((n) => n.remove());
    text = (clone.innerText || "").replace(/\u00a0/g, " ").trim();
  }
  // the prompt's own words, split where a mention chip sits (Flow sends them
  // as separate segments, with each chip as a media reference in between)
  const segments = [];
  if (editor) {
    let cur = "";
    const walk = (n) => {
      if (n.nodeType === 3) { cur += n.nodeValue; return; }
      if (n.nodeType !== 1) return;
      if (n.classList.contains("mention-chip")) { segments.push(cur); cur = ""; return; }
      if (n.classList.contains("ProseMirror-trailingBreak") || n.classList.contains("prosemirror-placeholder")) return;
      n.childNodes.forEach(walk);
      if (n.tagName === "P") cur += " ";
    };
    editor.childNodes.forEach(walk);
    segments.push(cur);
  }
  const mentions = editor
    ? [...editor.querySelectorAll(".mention-chip")].map((c) => ({
        mediaId: c.getAttribute("data-mention-id"),
        name: (c.textContent || "").trim(),
        valid: !c.classList.contains("mention-chip-invalid"),
      }))
    : [];
  const bar = box.querySelector("flow-ingredient-bar");
  const slots = bar ? [...bar.querySelectorAll(".frame-trigger")] : [];
  let frames = null;
  let ingredients = [];
  if (slots.length) {
    const slot = (el) => {
      if (!el) return null;
      const host = el.querySelector("flow-image-ingredient-chip");
      return host ? chipOf(host) : null;
    };
    const s = slot(slots[0]);
    const e = slot(slots[1]);
    frames = { start: s ? s.mediaId : null, end: e ? e.mediaId : null,
               startDisabled: !!(s && s.disabled), endDisabled: !!(e && e.disabled) };
  } else if (bar) {
    ingredients = [...bar.querySelectorAll("flow-image-ingredient-chip")].map(chipOf);
  }
  // chips whose image has not loaded yet (their media id is not readable yet)
  const loading = bar ? [...bar.querySelectorAll("flow-image-ingredient-chip")].filter((c) => !c.querySelector("img")).length : 0;
  return { ok: true, text, segments: segments.map((t) => t.replace(/\u00a0/g, " ").trim()).filter(Boolean),
           mentions, frames, ingredients, loading };
}
