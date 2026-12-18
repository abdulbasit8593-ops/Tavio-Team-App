// The app is a window, not a web page: what a browser does by itself is switched off here, in the page.
// The first layer is the web view's own settings (app/src-tauri/src/window.rs: the browser's keys, its right-click
// menu, a second window, another page). This is the second layer for the same things. It also holds where the first
// one is missing: the pages opened in a plain browser while developing, or a web view too old for a setting.
//
// It only ever says "do not do your own thing" (preventDefault) and never stops an event, so the app's own keys
// (Ctrl + T, Ctrl + W, Ctrl + Enter, Escape, the arrows) and its own right-click menus get every event as before.
// Most of it listens last of all (on the window, after every part of the page): a part of the page that looks whether
// an event was already answered (the large picture's own zoom does, with Ctrl + wheel) is then never cut off. Two
// things listen first of all, because no part of the page has a use for them: the browser's own keys, and the
// right-click that would open the browser's menu.

/** A place where text is typed: there the keys and the right-click menu of text editing stay. */
function isText(target: EventTarget | null): boolean {
  if (target instanceof HTMLTextAreaElement) return true;
  if (target instanceof HTMLInputElement) return !['button', 'checkbox', 'color', 'file', 'image', 'radio', 'range', 'reset', 'submit'].includes(target.type);
  return target instanceof HTMLElement && target.isContentEditable;
}

/** Keys that are a browser's alone: find next, reload, caret browsing, the developer tools, a keyboard's browser keys. */
const ALONE = ['F3', 'F5', 'F7', 'F12', 'BrowserBack', 'BrowserForward', 'BrowserRefresh', 'BrowserStop', 'BrowserSearch', 'BrowserFavorites', 'BrowserHome'];
/** With Ctrl: reload, find and find next, print, save the page, view its source, downloads, history, open a file, a new window, zoom. */
const WITH_CTRL = ['r', 'f', 'g', 'p', 's', 'u', 'j', 'h', 'o', 'n', '+', '-', '=', '_', '0'];
/** With Ctrl and Shift: reload, find the one before, print, the developer tools (I, J, C), a new window, the browser's data. */
const WITH_CTRL_SHIFT = ['r', 'g', 'p', 'i', 'j', 'c', 'n', 'delete'];

/** True for a key a browser acts on by itself. */
function isBrowserKey(e: KeyboardEvent): boolean {
  if (ALONE.includes(e.key)) return true;
  const key = e.key.toLowerCase();
  const ctrl = e.ctrlKey || e.metaKey;
  // back, forward and the home page
  if (e.altKey && !ctrl) return key === 'arrowleft' || key === 'arrowright' || key === 'home';
  if (!ctrl || e.altKey) return false;
  return (e.shiftKey ? WITH_CTRL_SHIFT : WITH_CTRL).includes(key);
}

function onBrowserKey(e: KeyboardEvent) {
  if (isBrowserKey(e)) e.preventDefault();
}

/** Ctrl + A selects the text of a text field. Anywhere else it would mark the whole window, as on a web page. */
function onSelectAll(e: KeyboardEvent) {
  if (e.defaultPrevented || !(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== 'a') return;
  if (!isText(e.target)) e.preventDefault();
}

/** Ctrl + wheel, and two fingers pinched on a touchpad (it arrives as Ctrl + wheel), zoom a web page. */
function onWheel(e: WheelEvent) {
  if (e.ctrlKey || e.metaKey) e.preventDefault();
}

/**
 * The mouse's side buttons go back and forward in a browser, and its wheel button starts a browser's own scrolling.
 * A press on a link with the wheel button, or with Ctrl or Shift held, opens a browser's new window.
 */
function onMouse(e: MouseEvent) {
  if (e.button === 3 || e.button === 4) e.preventDefault();
  else if (e.button === 1 && e.type === 'mousedown') e.preventDefault();
  else if ((e.type === 'click' || e.type === 'auxclick') && (e.button === 1 || e.ctrlKey || e.metaKey || e.shiftKey)) {
    if (e.target instanceof Element && e.target.closest('a[href]')) e.preventDefault();
  }
}

/** The browser's own right-click menu (Back, Refresh, Save as, Print, Inspect) opens nowhere but in a text field. */
function onMenu(e: MouseEvent) {
  if (!isText(e.target)) e.preventDefault();
}

/**
 * A file, a link or a picture dropped on a web page is opened in its place. A drop that no part of the app took
 * does nothing, and the pointer says so.
 */
function onDragOver(e: DragEvent) {
  if (e.defaultPrevented) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'none';
}
function onDrop(e: DragEvent) {
  if (!e.defaultPrevented) e.preventDefault();
}

/** Switches the browser's own habits off for this page. Called once, before the app is drawn. */
export function guardWindow() {
  // first of all
  window.addEventListener('keydown', onBrowserKey, true);
  window.addEventListener('contextmenu', onMenu, true);
  // last of all
  window.addEventListener('keydown', onSelectAll);
  window.addEventListener('wheel', onWheel, { passive: false });
  for (const type of ['mousedown', 'mouseup', 'click', 'auxclick'] as const) window.addEventListener(type, onMouse);
  window.addEventListener('dragover', onDragOver);
  window.addEventListener('drop', onDrop);
}
