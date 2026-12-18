import { Opt, Range, Tog } from '../ui/Pop';
import { useView } from '../state/view';

/** The View menu: Layout, Split by date (masonry only) and Card size (2 to 7; the value is 9 minus the columns). */
export function ViewMenu({ cols }: { cols: number }) {
  const layout = useView((s) => s.layout);
  const split = useView((s) => s.split);
  const set = useView.getState().set;
  return (
    <>
      <h5>Layout</h5>
      <Opt on={layout === 'masonry'} icon="masonry" onSelect={() => set({ layout: 'masonry' })}>Masonry</Opt>
      <Opt on={layout === 'list'} icon="list" onSelect={() => set({ layout: 'list' })}>List</Opt>
      <div className="pop-sep" />
      {layout === 'masonry' && <Tog on={split} label="Split by date" onChange={(on) => set({ split: on })} />}
      <div className="sizerow">
        <span>Card size</span>
        <Range label="Card size" min={2} max={7} value={9 - cols} onChange={(v) => set({ cols: 9 - v })} />
      </div>
    </>
  );
}
