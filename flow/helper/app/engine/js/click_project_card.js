({ projectId }) => {
  // Click the project's card link on the Flow home, so the SPA navigates
  // internally (a cold deep-link load sometimes never renders / crashes).
  const links = Array.from(document.querySelectorAll('a[href*="/project/"]'));
  const target = links.find((a) => (a.getAttribute("href") || "").includes(projectId));
  if (!target) return { ok: false, error: "card not on screen" };
  try {
    target.scrollIntoView({ block: "center" });
  } catch (e) {}
  target.click();
  return { ok: true };
}
