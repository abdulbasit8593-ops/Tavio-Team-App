/**
 * The mockup's `.split` handle between the history and the preview (absolutely placed in `#app`).
 * Dragging reports the preview width the pointer asks for; a double-click asks to fit the video again.
 */
export function Splitter(props: { onWidth(w: number): void; onFit(): void }) {
  const { onWidth, onFit } = props;

  function onPointerDown(e: React.PointerEvent<HTMLDivElement>) {
    e.preventDefault();
    const handle = e.currentTarget;
    const app = handle.parentElement;
    if (!app) return;
    handle.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => onWidth(Math.round(app.getBoundingClientRect().right - 16 - ev.clientX - 4));
    const up = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', up);
      handle.removeEventListener('pointercancel', up);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', up);
    handle.addEventListener('pointercancel', up);
  }

  return (
    <div
      className="split"
      title="Drag to resize. Double-click to fit the video."
      onPointerDown={onPointerDown}
      onDoubleClick={onFit}
    />
  );
}
