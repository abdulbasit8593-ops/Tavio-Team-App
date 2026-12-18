() => {
  // Reference / ingredient chips currently attached to the prompt box.
  const box = document.querySelector("flow-prompt-box");
  if (!box) return { ok: false, error: "Prompt box not found." };
  const token = (src) => {
    if (!src) return null;
    let m = String(src).match(/\/asb\/([A-Za-z0-9_\-]+)/);
    if (m) return m[1];
    m = String(src).match(/\/image\/([0-9a-fA-F-]{36})/);
    return m ? m[1] : null;
  };
  // Every attached image is one flow-image-ingredient-chip: frames mode puts
  // it straight in the ingredient bar, image / ingredients mode wraps it in a
  // flow-ingredient-chip (counting both would count each image twice).
  const chips = [...box.querySelectorAll("flow-image-ingredient-chip")];
  const data = chips.map((c, i) => {
    const img = c.querySelector("img.chip-image, img");
    const src = img ? (img.currentSrc || img.getAttribute("src")) : null;
    return { index: i, mediaName: token(src), src: src, label: (c.getAttribute("aria-label") || "").trim() || null };
  });
  return { ok: true, data: data };
}
