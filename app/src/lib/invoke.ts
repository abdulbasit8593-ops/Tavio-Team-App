// The one door to the app's Rust core. Inside the desktop app this is Tauri; in a plain browser (the Vite page) the
// same calls are answered by small fake data (`dev.ts`), so a page can be looked at without the app or a server.
import { invoke as tauriInvoke } from '@tauri-apps/api/core';
import type { InvokeArgs, InvokeOptions } from '@tauri-apps/api/core';
import { listen as tauriListen } from '@tauri-apps/api/event';
import type { EventCallback } from '@tauri-apps/api/event';

export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export async function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  if (inTauri) return tauriInvoke<T>(cmd, args, options);
  const { devInvoke } = await import('./dev');
  return devInvoke(cmd, args) as Promise<T>;
}

/** In a browser the sample data fires its events on the window, as `dev:<event>` with the payload as the detail. */
export function listen<T>(event: string, cb: EventCallback<T>): Promise<() => void> {
  if (inTauri) return tauriListen<T>(event, cb);
  const on = (e: Event) => cb({ event, id: 0, payload: (e as CustomEvent<T>).detail });
  window.addEventListener(`dev:${event}`, on);
  return Promise.resolve(() => window.removeEventListener(`dev:${event}`, on));
}
