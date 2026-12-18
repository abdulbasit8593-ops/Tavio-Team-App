/**
 * The preview's width: as wide as a 9:16 video at full height (or the width the editor dragged to), never so wide
 * that the history gets less than 380 px or the preview more than 46 % of the window, and never under 280 px.
 * The mockup's fitInsp(): max(280, min(userW ?? round((appH - 16) * 9 / 16), appW - 32 - 320 - 16 - 380, round(appW * 0.46))).
 */
export function fitPreview(appW: number, appH: number, userW: number | null): number {
  const wanted = userW ?? Math.round(((appH - 16) * 9) / 16);
  const room = appW - 32 - 320 - 16 - 380;
  return Math.max(280, Math.min(wanted, room, Math.round(appW * 0.46)));
}
