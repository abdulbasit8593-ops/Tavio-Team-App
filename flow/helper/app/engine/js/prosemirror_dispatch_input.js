(selector) => {
  const el = document.querySelector(selector);
  if (!el) return false;
  el.dispatchEvent(new InputEvent("input", { bubbles: true, cancelable: false }));
  el.dispatchEvent(new Event("change", { bubbles: true }));
  return true;
}
