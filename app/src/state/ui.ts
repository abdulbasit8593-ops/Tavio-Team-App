import { create } from 'zustand';
import { runningCount } from '../lib/ipc';

export interface RefPreview {
  src: string;
  label: string;
}

/** A button in the toast, such as Show in folder after a download. */
export interface ToastAction {
  label: string;
  run(): void;
}

interface UiState {
  toast: string | null;
  /** The toast's button; every new message replaces it (a plain one clears it). */
  toastAction: ToastAction | null;
  /** Shows the message for 2.8 s; with an action, 6 s and a button that runs it. */
  say(message: string, action?: ToastAction): void;
  /** Closes the toast at once. */
  hush(): void;
  running: number;
  refreshRunning(): Promise<void>;
  refPreview: RefPreview | null;
  showRef(p: RefPreview | null): void;
}

let toastTimer: ReturnType<typeof setTimeout> | undefined;

export const useUi = create<UiState>((set) => ({
  toast: null,
  toastAction: null,
  say(message, action) {
    clearTimeout(toastTimer);
    set({ toast: message, toastAction: action ?? null });
    toastTimer = setTimeout(() => set({ toast: null, toastAction: null }), action ? 6000 : 2800);
  },
  hush() {
    clearTimeout(toastTimer);
    set({ toast: null, toastAction: null });
  },
  running: 0,
  async refreshRunning() {
    set({ running: await runningCount() });
  },
  refPreview: null,
  showRef(p) {
    set({ refPreview: p });
  },
}));
