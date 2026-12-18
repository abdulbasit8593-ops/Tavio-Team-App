// The Connect Claude button: the commands of the app core that add this app's agent door to Claude Code.
import { invoke } from './invoke';

export interface ConnectLine {
  /** The one line that connects Claude Code to this app. */
  line: string;
  /** The line that takes the connection out again. */
  undo_line: string;
  /** Whether the `claude` program is on this laptop. */
  claude_found: boolean;
  /** Whether the app's own `takes` program is next to the app. */
  takes_found: boolean;
  /** Whether that program is signed in as the person who is signed in to the app, so Claude's tools answer at once. */
  signed_in: boolean;
}

export function claudeConnectLine(): Promise<ConnectLine> {
  return invoke<ConnectLine>('claude_connect_line');
}

/**
 * Adds the app to Claude Code and signs Claude in as the person who is signed in to the app (the app core makes an
 * agent token with the app's own sign-in and keeps it in the keychain; it never reaches the web view). Resolves to one
 * sentence that says what happened; rejects with one sentence that says why not.
 */
export function claudeConnect(): Promise<string> {
  return invoke<string>('claude_connect');
}

/** Takes both back: Claude is signed out (its token stops working) and the app leaves Claude Code. */
export function claudeDisconnect(): Promise<string> {
  return invoke<string>('claude_disconnect');
}

/** One tool Claude has in this app, as the one table of the agent door holds it. */
export interface ClaudeTool {
  name: string;
  title: string;
  /** What it does and what it answers. */
  about: string;
  /** "everyone" or "managers and the owner". */
  for: string;
  /** "read", "change", "spend" or "outward". */
  risk: string;
  /** The JSON Schema of its input. */
  input: { properties?: Record<string, { type?: string | string[]; enum?: string[]; description?: string }>; required?: string[] };
}

/**
 * The tools Claude has in this app, printed by the `takes` program beside the app from the one table its door is made
 * from, so this list is always the real one. An editor gets the tools for everyone only.
 */
export function claudeTools(): Promise<{ tools: ClaudeTool[] }> {
  return invoke<{ tools: ClaudeTool[] }>('claude_tools');
}
