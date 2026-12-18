// @-mentions in the prompt: '@Image1', '@Video2', '@Audio1' name a reference by its kind and its place (from 1).

export interface Part {
  text: string;
  kind: 'plain' | 'ok' | 'bad';
}

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** The prompt cut into plain text and mentions: ok when the tag names a reference, bad when it names none. */
export function highlight(text: string, tags: string[], words: string[]): Part[] {
  if (text === '') return [];
  const parts: Part[] = [];
  const push = (t: string, kind: Part['kind']) => {
    if (t === '') return;
    const last = parts[parts.length - 1];
    if (last && last.kind === 'plain' && kind === 'plain') last.text += t;
    else parts.push({ text: t, kind });
  };
  if (words.length === 0) {
    push(text, 'plain');
    return parts;
  }
  const re = new RegExp(`@(${words.map(escape).join('|')})([0-9]+)`, 'g');
  let from = 0;
  for (let m = re.exec(text); m; m = re.exec(text)) {
    push(text.slice(from, m.index), 'plain');
    const n = Number(m[2]); // read like the rules do: @Image01 is the first image
    push(m[0], n > 0 && m[2].length <= 15 && tags.includes(`${m[1]}${n}`) ? 'ok' : 'bad');
    from = m.index + m[0].length;
  }
  push(text.slice(from), 'plain');
  return parts;
}

/**
 * What kind of file a mention names, read from its word ('@Video1', '@video_2', '@Audio1'): the mention's colour
 * says it (a video orange, a picture green, sound quiet). A word that says neither video nor sound is a picture's.
 */
export function mentionKind(mention: string): 'image' | 'video' | 'audio' {
  if (/video|clip|movie/i.test(mention)) return 'video';
  return /audio|sound|music|voice/i.test(mention) ? 'audio' : 'image';
}

/** True when the character before the caret is an '@' that starts a word. */
export function atTrigger(text: string, caret: number): boolean {
  if (caret < 1 || text[caret - 1] !== '@') return false;
  return caret === 1 || /\s/.test(text[caret - 2]);
}

/** Puts '@<tag> ' at the caret (a typed '@' is replaced), with a space before it unless one is there. */
export function insertMention(text: string, caret: number, tag: string, typed: boolean): { text: string; caret: number } {
  const at = Math.max(0, Math.min(caret, text.length));
  let before = text.slice(0, at);
  const after = text.slice(at);
  if (typed && before.endsWith('@')) before = before.slice(0, -1);
  const inserted = (before !== '' && !/\s$/.test(before) ? ' ' : '') + `@${tag} `;
  return { text: before + inserted + after, caret: (before + inserted).length };
}

/**
 * What is typed behind the '@' at `at`, up to the caret: '' right behind it, then the letters that narrow the list.
 * Null when the caret has left it (it is before the '@', or a space or a new line lies between), or the '@' is gone.
 */
export function mentionQuery(text: string, at: number, caret: number): string | null {
  if (at < 0 || text[at] !== '@' || caret <= at) return null;
  const typed = text.slice(at + 1, caret);
  return /\s/.test(typed) ? null : typed;
}

/** Puts `word` in the place of the '@' at `at` and what was typed behind it (up to the caret), with a space after it unless one is there. */
export function replaceMention(text: string, at: number, caret: number, word: string): { text: string; caret: number } {
  const before = text.slice(0, at);
  const after = text.slice(Math.max(at, Math.min(caret, text.length)));
  const inserted = word + (/^\s/.test(after) ? '' : ' ');
  return { text: before + inserted + after, caret: (before + inserted).length };
}

/**
 * Takes the mention that stands at `from` to `to` out of the prompt, with one of the spaces around it, so that
 * neither two spaces nor a space at the start of a line is left behind. The caret goes where the mention stood.
 */
export function removeMention(text: string, from: number, to: number): { text: string; caret: number } {
  let a = Math.max(0, Math.min(from, text.length));
  let b = Math.max(a, Math.min(to, text.length));
  const before = a > 0 ? text[a - 1] : '';
  const after = b < text.length ? text[b] : '';
  if (after === ' ' && (before === '' || before === ' ' || before === '\n')) b += 1;
  else if (before === ' ' && (after === '' || after === '\n' || /[.,;:!?)]/.test(after))) a -= 1;
  return { text: text.slice(0, a) + text.slice(b), caret: a };
}

/**
 * A reference of kind `word` ('Image') was removed from place `removed`: each later mention moves up one, so it still
 * names the same file. The mention of the removed file becomes '@Image0', which names nothing and stops Generate.
 */
export function renumber(text: string, word: string, removed: number): string {
  const re = new RegExp(`@${escape(word)}([0-9]+)`, 'g');
  return text.replace(re, (whole, digits: string) => {
    if (digits.length > 15) return whole; // far beyond any reference count: left for the rules to reject
    const n = Number(digits);
    if (n < removed) return whole;
    return `@${word}${n === removed ? 0 : n - 1}`;
  });
}
