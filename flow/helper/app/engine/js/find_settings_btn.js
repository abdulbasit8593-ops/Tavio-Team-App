() => {
  // The settings trigger in the prompt box. Angular gives it a stable
  // aria-label; its own text is a live summary ("Video · 720p · 8s ⬜ x2").
  return document.querySelector('button[aria-label="Settings trigger"]');
}
