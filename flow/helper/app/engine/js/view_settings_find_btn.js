() => {
  // The "Tile grid settings" trigger on the Angular Flow UI (rewrite of 2026-09).
  return (
    document.querySelector('button[aria-label="Tile grid settings"]') ||
    [...document.querySelectorAll("button")].find((b) => {
      if (/tile grid settings/i.test(b.getAttribute("aria-label") || "")) return true;
      const ic = b.querySelector("mat-icon");
      return !!ic && (ic.textContent || "").trim() === "settings_2";
    }) ||
    null
  );
}
