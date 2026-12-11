/** Text logic of the reply box without the page around it, so it can be tested on its own. */

/** Items whose name starts with `query` first, then those that contain it; shorter names first. */
export function matchByName<T>(list: readonly T[], query: string, name: (item: T) => string, limit: number): T[] {
  const q = query.toLowerCase();
  const pre: T[] = [];
  const sub: T[] = [];
  for (const item of list) {
    const n = name(item).toLowerCase();
    if (n.startsWith(q)) pre.push(item);
    else if (q && n.includes(q)) sub.push(item);
  }
  const byLen = (a: T, b: T): number => name(a).length - name(b).length;
  return [...pre.toSorted(byLen), ...sub.toSorted(byLen)].slice(0, limit);
}

/** The word that ends at the caret `pos` in `value`. */
export function wordAt(value: string, pos: number): { start: number; end: number; word: string } {
  const word = value.slice(0, pos).split(/\s/).at(-1) ?? '';
  return { start: pos - word.length, end: pos, word };
}

/** `value` with `start`…`end` replaced by `text` and one space after it (unless one follows already). */
export function withReplaced(value: string, start: number, end: number, text: string): { value: string; caret: number } {
  const after = value.slice(end);
  return { value: value.slice(0, start) + text + (after.startsWith(' ') ? '' : ' ') + after, caret: start + text.length + 1 };
}

/** The length the platform counts: characters, not UTF-16 units. A YouTube reply goes out as
 *  "@Name text" (no reply threads there), so that counts too unless it was typed already. */
export function sentLength(value: string, youtubeReplyTo?: string): number {
  let n = Array.from(value).length;
  if (youtubeReplyTo !== undefined && !value.trim().toLowerCase().startsWith(`@${youtubeReplyTo}`.toLowerCase())) {
    n += Array.from(youtubeReplyTo).length + 2;
  }
  return n;
}

/** Stepping through the messages sent before: -1 is the empty field after the newest one. */
export function recallIndex(index: number, count: number, dir: number): number {
  const next = dir < 0 ? (index === -1 ? count - 1 : Math.max(0, index - 1)) : index + 1;
  return next >= count ? -1 : next;
}
