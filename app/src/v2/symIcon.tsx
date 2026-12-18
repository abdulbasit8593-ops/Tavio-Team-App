// Google's icons (Material Symbols, the same files ui/Sym draws) in the two places where the design system wants an
// icon of its own kind and not a finished element:
//
// - `symIcon(svg)` makes an icon component, for a slot that sets the icon's size and colour itself: a button's icon
//   (`<Icon icon={refresh} />`), a menu item's `icon`, a field's `startIcon`.
// - `googleIcons` are the design system's own built-in icons (the "x" of a dialog, the arrow of a list, the check of
//   a menu, the search glass, the marks of a banner) drawn with Google's shapes. `main.tsx` puts them into the theme
//   it hands to the app, so every component gets them without a change.
//
// Where a file draws an icon itself, at a size it names, it uses `<Sym svg={...} size={...} />` (ui/Sym.tsx).
import type { ReactNode, SVGProps } from 'react';
import type { IconRegistry, IconType } from '@astryxdesign/core/Icon';
import arrowDownward from '@material-symbols/svg-400/rounded/arrow_downward.svg?raw';
import arrowUpward from '@material-symbols/svg-400/rounded/arrow_upward.svg?raw';
import build from '@material-symbols/svg-400/rounded/build.svg?raw';
import calendar from '@material-symbols/svg-400/rounded/calendar_today.svg?raw';
import cancel from '@material-symbols/svg-400/rounded/cancel.svg?raw';
import check from '@material-symbols/svg-400/rounded/check.svg?raw';
import checkCircle from '@material-symbols/svg-400/rounded/check_circle.svg?raw';
import chevronLeft from '@material-symbols/svg-400/rounded/chevron_left.svg?raw';
import chevronRight from '@material-symbols/svg-400/rounded/chevron_right.svg?raw';
import close from '@material-symbols/svg-400/rounded/close.svg?raw';
import contentCopy from '@material-symbols/svg-400/rounded/content_copy.svg?raw';
import doneAll from '@material-symbols/svg-400/rounded/done_all.svg?raw';
import filterList from '@material-symbols/svg-400/rounded/filter_list.svg?raw';
import info from '@material-symbols/svg-400/rounded/info.svg?raw';
import arrowDown from '@material-symbols/svg-400/rounded/keyboard_arrow_down.svg?raw';
import doubleLeft from '@material-symbols/svg-400/rounded/keyboard_double_arrow_left.svg?raw';
import doubleRight from '@material-symbols/svg-400/rounded/keyboard_double_arrow_right.svg?raw';
import menu from '@material-symbols/svg-400/rounded/menu.svg?raw';
import mic from '@material-symbols/svg-400/rounded/mic.svg?raw';
import moreHoriz from '@material-symbols/svg-400/rounded/more_horiz.svg?raw';
import openInNew from '@material-symbols/svg-400/rounded/open_in_new.svg?raw';
import schedule from '@material-symbols/svg-400/rounded/schedule.svg?raw';
import search from '@material-symbols/svg-400/rounded/search.svg?raw';
import stop from '@material-symbols/svg-400/rounded/stop.svg?raw';
import swapVert from '@material-symbols/svg-400/rounded/swap_vert.svg?raw';
import upload from '@material-symbols/svg-400/rounded/upload.svg?raw';
import viewColumn from '@material-symbols/svg-400/rounded/view_column.svg?raw';
import visibilityOff from '@material-symbols/svg-400/rounded/visibility_off.svg?raw';
import warning from '@material-symbols/svg-400/rounded/warning.svg?raw';

/** The drawing inside one icon file, and the box it is drawn in. */
function shapeOf(svg: string): { viewBox: string; inner: string } {
  return {
    viewBox: /viewBox="([^"]+)"/.exec(svg)?.[1] ?? '0 -960 960 960',
    inner: svg.replace(/^[\s\S]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, ''),
  };
}

/** One Google icon as an icon component: the design system gives it its size and its colour. */
export function symIcon(svg: string): IconType {
  const { viewBox, inner } = shapeOf(svg);
  return function SymIcon(props: SVGProps<SVGSVGElement>) {
    return <svg xmlns="http://www.w3.org/2000/svg" viewBox={viewBox} fill="currentColor" aria-hidden {...props} dangerouslySetInnerHTML={{ __html: inner }} />;
  };
}

/** One Google icon as a built-in icon: as large as the text around it, like the design system's own. */
function builtIn(svg: string): ReactNode {
  const { viewBox, inner } = shapeOf(svg);
  return <svg xmlns="http://www.w3.org/2000/svg" viewBox={viewBox} width="1em" height="1em" fill="currentColor" aria-hidden dangerouslySetInnerHTML={{ __html: inner }} />;
}

/** Every built-in icon of the design system, by the design system's own names. */
export const googleIcons: IconRegistry = {
  close: builtIn(close),
  chevronDown: builtIn(arrowDown),
  chevronLeft: builtIn(chevronLeft),
  chevronRight: builtIn(chevronRight),
  chevronsLeft: builtIn(doubleLeft),
  chevronsRight: builtIn(doubleRight),
  check: builtIn(check),
  success: builtIn(checkCircle),
  error: builtIn(cancel),
  warning: builtIn(warning),
  info: builtIn(info),
  calendar: builtIn(calendar),
  clock: builtIn(schedule),
  externalLink: builtIn(openInNew),
  menu: builtIn(menu),
  moreHorizontal: builtIn(moreHoriz),
  search: builtIn(search),
  upload: builtIn(upload),
  arrowUp: builtIn(arrowUpward),
  arrowDown: builtIn(arrowDownward),
  arrowsUpDown: builtIn(swapVert),
  funnel: builtIn(filterList),
  eyeSlash: builtIn(visibilityOff),
  viewColumns: builtIn(viewColumn),
  copy: builtIn(contentCopy),
  checkDouble: builtIn(doneAll),
  wrench: builtIn(build),
  stop: builtIn(stop),
  microphone: builtIn(mic),
};
