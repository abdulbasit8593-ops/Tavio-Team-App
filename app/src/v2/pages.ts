// The name and the icon of every page, in one place: the left menu and the row of tabs show the same ones. The icons
// are Google's (Material Symbols, drawn with ui/Sym): `icon` is the outlined shape, `iconOn` the filled one, which the
// left menu shows for the page that is open.
import payments from '@material-symbols/svg-400/rounded/payments.svg?raw';
import paymentsOn from '@material-symbols/svg-400/rounded/payments-fill.svg?raw';
import folder from '@material-symbols/svg-400/rounded/folder.svg?raw';
import folderOn from '@material-symbols/svg-400/rounded/folder-fill.svg?raw';
import folderOpen from '@material-symbols/svg-400/rounded/folder_open.svg?raw';
import folderOpenOn from '@material-symbols/svg-400/rounded/folder_open-fill.svg?raw';
import group from '@material-symbols/svg-400/rounded/group.svg?raw';
import groupOn from '@material-symbols/svg-400/rounded/group-fill.svg?raw';
import history from '@material-symbols/svg-400/rounded/history.svg?raw';
import inventory from '@material-symbols/svg-400/rounded/inventory_2.svg?raw';
import inventoryOn from '@material-symbols/svg-400/rounded/inventory_2-fill.svg?raw';
import key from '@material-symbols/svg-400/rounded/key.svg?raw';
import keyOn from '@material-symbols/svg-400/rounded/key-fill.svg?raw';
import memory from '@material-symbols/svg-400/rounded/memory.svg?raw';
import memoryOn from '@material-symbols/svg-400/rounded/memory-fill.svg?raw';
import menuBook from '@material-symbols/svg-400/rounded/menu_book.svg?raw';
import menuBookOn from '@material-symbols/svg-400/rounded/menu_book-fill.svg?raw';
import movie from '@material-symbols/svg-400/rounded/movie.svg?raw';
import movieOn from '@material-symbols/svg-400/rounded/movie-fill.svg?raw';
import notifications from '@material-symbols/svg-400/rounded/notifications.svg?raw';
import notificationsOn from '@material-symbols/svg-400/rounded/notifications-fill.svg?raw';
import settings from '@material-symbols/svg-400/rounded/settings.svg?raw';
import settingsOn from '@material-symbols/svg-400/rounded/settings-fill.svg?raw';
import type { Page } from './nav';

export const PAGE: Record<Page, { label: string; icon: string; iconOn: string }> = {
  projects: { label: 'Projects', icon: folder, iconOn: folderOn },
  // an open project: a tab shows the project's own name in place of this one
  project: { label: 'Project', icon: folderOpen, iconOn: folderOpenOn },
  library: { label: 'Library', icon: movie, iconOn: movieOn },
  needs: { label: 'Needs you', icon: notifications, iconOn: notificationsOn },
  docs: { label: 'Docs', icon: menuBook, iconOn: menuBookOn },
  settings: { label: 'Settings', icon: settings, iconOn: settingsOn },
  production: { label: 'Production', icon: inventory, iconOn: inventoryOn },
  // the clock with its arrow has one shape only
  history: { label: 'History', icon: history, iconOn: history },
  people: { label: 'People', icon: group, iconOn: groupOn },
  models: { label: 'Models and APIs', icon: memory, iconOn: memoryOn },
  keys: { label: 'Keys', icon: key, iconOn: keyOn },
  costs: { label: 'Costs', icon: payments, iconOn: paymentsOn },
};
