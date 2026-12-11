/** The texts of every page, from the one table the app ships (src-tauri/i18n). */
import type { Lang } from './bindings/Lang';
import { all, keyName } from './dom.js';

export type Vars = Record<string, string | number>;
export type Translate = (key: string, vars?: Vars) => string;
export type Strings = Partial<Record<string, Partial<Record<string, string>>>>;

export const escape = (v: string): string => v.replace(/[&<>"']/g, (c) => `&#${String(c.charCodeAt(0))};`);

/** `{name}` placeholders filled in; `html` escapes the values for texts that carry markup. */
export function translator(strings: Strings, lang: Lang, html = false): Translate {
  return (key, vars = {}) => {
    const text = strings[lang]?.[key] ?? strings['en']?.[key] ?? key;
    return text.replace(/\{(\w+)\}/g, (m, k: string) => {
      const v = vars[k];
      if (v === undefined) return m;
      return html ? escape(String(v)) : String(v);
    });
  };
}

/** The system the page runs on, for notes that only apply to one (`data-os`). */
const UA = navigator.userAgent;
const OS = UA.includes('Mac') ? 'mac' : UA.includes('Linux') || UA.includes('X11') ? 'linux' : 'windows';

/** Fill `data-t` (HTML), `data-tp` (placeholder) and `kbd[data-key]` from the table, and show
 *  `data-os` elements only on their system. */
export function translatePage(strings: Strings, lang: Lang): void {
  const t = translator(strings, lang);
  for (const node of all('[data-os]')) node.hidden = node.dataset['os'] !== OS;
  for (const node of all('[data-t]')) node.innerHTML = t(node.dataset['t'] ?? '');
  for (const node of all<HTMLInputElement>('[data-tp]')) node.placeholder = t(node.dataset['tp'] ?? '');
  for (const node of all('kbd[data-key]')) node.textContent = keyName(node.dataset['key'] ?? '', lang === 'de');
  document.documentElement.lang = lang;
}

/** "Control+Shift+Enter" → "Strg + Umschalt + Enter" */
export const prettyKeys = (accel: string, lang: Lang): string =>
  accel
    .split('+')
    .map((k) => keyName(k, lang === 'de'))
    .join(' + ');
