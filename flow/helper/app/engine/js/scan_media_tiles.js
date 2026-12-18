() => {
  // #include _tile_identity
  // #include _liked
  // #include _error_tile
  // Scan the project grid, one entry per TILE, on the Angular Flow UI
  // (rewrite of 2026-09). Structure:
  //
  //   cdk-virtual-scroll-viewport.tiles-container
  //     .batch-container            <- ONE generation / upload (a "row")
  //       .batch-tiles-section .tile-row
  //         flow-grid-tile-container[aria-label=<title>]   <- a tile
  //           flow-image-tile  img.image[data-media-id]    (images carry the id)
  //           flow-video-tile  img.thumbnail               (videos: CDN token only)
  //       flow-batch-info
  //         flow-expandable-prompt .prompt-text .text-part <- the prompt
  //         .ingredients-list img.chip-image               <- references
  //         .metadata .metadata-row                        <- model / ratio / etc
  //
  // IDENTITY: images expose data-media-id; videos do not, so we fall back to the
  // CDN asset token in the thumbnail URL (stable per media). A tile that has no
  // media yet (still generating) gets a positional id so it can still be
  // tracked within one poll — callers must never persist those.
  const viewport =
    document.querySelector("cdk-virtual-scroll-viewport.tiles-container") ||
    document.querySelector("cdk-virtual-scroll-viewport");
  if (!viewport) {
    return { ok: false, gridMissing: true, error: "Project grid not visible (no cdk-virtual-scroll-viewport)." };
  }

  const isVisible = (el) => {
    if (!el) return false;
    const cs = window.getComputedStyle(el);
    if (cs.display === "none" || cs.visibility === "hidden") return false;
    return parseFloat(cs.opacity || "1") >= 0.05;
  };
  const assetToken = (src) => {
    if (!src) return null;
    let m = src.match(/\/asb\/([A-Za-z0-9_\-]+)/);      // flow.google.com/asb/<token>
    if (m) return m[1];
    m = src.match(/\/image\/([0-9a-fA-F-]{36})/);        // flow-content.google/image/<uuid>
    if (m) return m[1];
    return null;
  };

  const items = [];
  const batches = [...viewport.querySelectorAll(".batch-container")];

  const posIds = flowPosIds(batches);
  batches.forEach((batch, rowIndex) => {
    // ---- batch (row) level metadata ----
    const promptEl = batch.querySelector("flow-expandable-prompt .prompt-text");
    const rowPrompt = promptEl ? (promptEl.innerText || "").replace(/\s+/g, " ").trim() || null : null;
    const isGenerationRow = !!promptEl;

    let createdText = null, modelText = null, aspectRatio = null,
        duration = null, resolution = null, isUploadedRow = false;

    batch.querySelectorAll(".metadata .metadata-row").forEach((row) => {
      const t = (row.innerText || "").replace(/\s+/g, " ").trim();
      if (/^Created\b/i.test(t)) { createdText = t; return; }
      // The detail row is a list of spans: model, resolution, duration, ratio.
      [...row.querySelectorAll("span")].forEach((sp) => {
        const v = (sp.textContent || "").trim();
        if (!v || v === "•") return;
        if (/^\d{3,4}p$/.test(v)) resolution = v;
        else if (/^\d+s$/.test(v)) duration = v;
        else if (/^\d+:\d+$/.test(v)) aspectRatio = v;
        else if (/^Uploaded\b/i.test(v)) isUploadedRow = true;
        else if (!modelText) modelText = v;
      });
      if (!aspectRatio) {
        const icon = row.querySelector("mat-icon");
        const m = icon ? (icon.textContent || "").trim().match(/^crop_(\d+)_(\d+)$/) : null;
        if (m) aspectRatio = m[1] + ":" + m[2];
      }
    });

    // ---- tiles ----
    const tiles = [...batch.querySelectorAll("flow-grid-tile-container")];
    tiles.forEach((tile, tileIndex) => {
      const videoTile = tile.querySelector("flow-video-tile");
      const isVideo = !!videoTile;
      const img =
        tile.querySelector("flow-image-tile img.image") ||
        tile.querySelector("flow-video-tile img.thumbnail") ||
        tile.querySelector("img");

      const src = img ? img.getAttribute("src") : null;
      const dataId = img ? img.getAttribute("data-media-id") : null;
      const token = assetToken(src);
      const mediaName = dataId || token || null;

      // Failure: Flow's error tile, read part by part (see _error_tile).
      const fe = flowTileError(tile, isVisible);
      const failed = fe.failed, errorMessage = fe.errorMessage, errorTitle = fe.errorTitle,
        errorNote = fe.errorNote, errorDisclaimer = fe.errorDisclaimer;

      // Progress while generating (Flow shows a percentage or a progress bar).
      let progress = null;
      const pctEl = [...tile.querySelectorAll("div, span")].find((d) => {
        if (d.children.length) return false;
        return /^\d{1,3}%$/.test((d.textContent || "").trim()) && isVisible(d);
      });
      if (pctEl) progress = parseInt((pctEl.textContent || "").trim(), 10);

      // Liked: a filled favourite icon in the tile's status strip.
      const liked = flowTileLiked(tile);

      const footer = tile.querySelector(".footer-title");
      const label =
        (footer ? (footer.textContent || "").trim() : "") ||
        (tile.getAttribute("aria-label") || "").trim() ||
        null;

      // Hovering a video tile (by hand, or our own hover-sniff) swaps the
      // thumbnail <img> for a <video>: the media id is then only in the video
      // src. Without this the tile looks like a NEW, still-generating one.
      const hoverVideo = tile.querySelector("video");
      const vsrc = hoverVideo ? (hoverVideo.currentSrc || hoverVideo.getAttribute("src") ||
        ((hoverVideo.querySelector("source") || {}).getAttribute ? (hoverVideo.querySelector("source").getAttribute("src") || "") : "")) : "";
      let vidToken = null;
      if (vsrc) {
        let vm = vsrc.match(/\/asb\/([A-Za-z0-9_\-]+)/);
        if (!vm) vm = vsrc.match(/\/(?:image|video|media)\/([0-9a-fA-F-]{36})/);
        if (vm) vidToken = vm[1];
      }
      const mediaId = mediaName || vidToken || null;
      // A tile is WORKING only with a real progress signal (percentage, progress
      // bar, spinner). A tile whose image has simply not painted yet is not.
      const working = progress !== null || !!tile.querySelector(
        "mat-progress-bar, mat-spinner, mat-progress-spinner, [role=progressbar], .progress-bar, .loading-indicator");
      let state = "unknown";
      if (mediaId) state = "complete";
      else if (failed) state = "failed";
      else if (working) state = "uploading";

      items.push({
        // Positional fallback keeps in-flight tiles trackable within a poll.
        tileId: mediaId || "pos:" + posIds.get(batch) + ":" + tileIndex,
        rowIndex: rowIndex,
        rowType: isUploadedRow ? "uploaded" : "generated",
        isGenerationRow: isGenerationRow,
        rowPrompt: rowPrompt,
        state: state,
        errorMessage: errorMessage,
        errorTitle: errorTitle,
        errorNote: errorNote,
        errorDisclaimer: errorDisclaimer,
        progress: progress,
        painted: !!(img && img.complete && (img.naturalWidth || 0) > 0),
        src: src,
        mediaName: mediaId,
        working: working,
        hovered: !!hoverVideo,
        label: label,
        liked: liked,
        editId: null,
        hasVideo: isVideo,
        isVideo: isVideo,
        createdText: createdText,
        dimensions: null,
        aspectRatio: aspectRatio,
        duration: duration,
        resolution: resolution,
        modelText: modelText
      });
    });
  });

  return { ok: true, items: items };
}
