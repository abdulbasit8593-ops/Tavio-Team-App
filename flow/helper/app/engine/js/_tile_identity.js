// Shared partial: positional identity for a tile that has no media yet.
//
// A generating tile has no media id, so it needs a stand-in id. The old one,
// "pos:<rowIndex>:<tile>", embedded the rendered row index -- which restarts at
// 0 on every scan (the CDK viewport renders only a window of rows) and shifts
// whenever Flow inserts a new row at the top. Trackers that had bound to such
// an id then lost their row. This one is built from what does NOT move: the
// row's prompt (hashed) and the row's ordinal among same-prompt rows in this
// reading. It changes only when the tile finishes (to its media id), which
// callers handle by re-acquiring the row.
const flowHash = (s) => {
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) | 0;
  return (h >>> 0).toString(36);
};
const flowPosIds = (batchEls) => {
  const counts = {};
  const out = new Map();
  batchEls.forEach((b) => {
    const pe = b.querySelector("flow-expandable-prompt .prompt-text");
    const p = pe ? (pe.innerText || "").replace(/\s+/g, " ").trim() : "";
    const h = flowHash(p || "upload");
    const k = counts[h] || 0;
    counts[h] = k + 1;
    out.set(b, h + ":" + k);
  });
  return out;
};
