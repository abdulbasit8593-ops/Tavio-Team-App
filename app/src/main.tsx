import React, { useMemo } from 'react';
import type { ReactNode } from 'react';
import ReactDOM from 'react-dom/client';
// First, before anything that loads Astryx or theme styles: it names the order of the style layers.
import './styles/globals.css';
// The app's typeface, Geist (an open font, from its npm package): the theme `tavio` names it for body and headings.
import '@fontsource-variable/geist';
import { LayerProvider } from '@astryxdesign/core/Layer';
import { Theme } from '@astryxdesign/core/theme';
import { themes, defaultThemeSlug, themeModes } from './astryx-themes';
import { AppRoot } from './v2/AppRoot';
import { guardWindow } from './v2/browserGuard';
import { closeAsksOnOutsideClick } from './v2/dialogs';
import { googleIcons } from './v2/symIcon';
import { useToastPlace } from './v2/project/ToastBridge';

/**
 * One place for everything that floats over the page: toasts show in its viewport, in the window's bottom right
 * corner, or beside the viewer of a project page while that is open (never over its buttons).
 */
function Layers({ children }: { children: ReactNode }) {
  const aside = useToastPlace((s) => s.aside);
  const toast = useMemo(() => (aside > 0 ? { inset: { end: aside } } : undefined), [aside]);
  return <LayerProvider toast={toast}>{children}</LayerProvider>;
}

// The theme `tavio` with Google's icons (Material Symbols) in place of the base theme's own: the "x" of a dialog, the
// arrow of a list, the search glass and the other icons the design system draws by itself. A theme's icons are not a
// setting of the theme editor, so they are put on here, where the theme is handed to the app.
const tavio = themes[defaultThemeSlug];
const theme = { ...tavio, icons: { ...tavio.icons, ...googleIcons } };

// The app is a window, not a web page: a browser's own keys, menu and habits are off before anything is drawn.
guardWindow();
// A click beside an open question closes it, as it closes every other dialog.
closeAsksOnOutsideClick();

ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  <React.StrictMode>
    <Theme theme={theme} mode={themeModes[defaultThemeSlug] ?? 'system'}>
      <Layers>
        <AppRoot />
      </Layers>
    </Theme>
  </React.StrictMode>,
);
