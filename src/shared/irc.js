'use strict';

/**
 * Minimal parser for the Twitch flavour of IRC (RFC 1459 + IRCv3 message tags).
 */

const TAG_ESCAPES = { ':': ';', s: ' ', '\\': '\\', r: '\r', n: '\n' };

function unescapeTagValue(value) {
  let out = '';
  for (let i = 0; i < value.length; i++) {
    const ch = value[i];
    if (ch !== '\\') {
      out += ch;
      continue;
    }
    const next = value[i + 1];
    if (next === undefined) break; // a lone trailing backslash is dropped
    out += TAG_ESCAPES[next] ?? next;
    i++;
  }
  return out;
}

function escapeTagValue(value) {
  return String(value)
    .replace(/\\/g, '\\\\')
    .replace(/;/g, '\\:')
    .replace(/ /g, '\\s')
    .replace(/\r/g, '\\r')
    .replace(/\n/g, '\\n');
}

/**
 * Parse one IRC line (without the trailing CRLF).
 * @returns {{tags: Object<string,string>, prefix: string|null, nick: string|null, command: string, params: string[]}|null}
 */
function parseLine(line) {
  if (!line) return null;
  const msg = { tags: {}, prefix: null, nick: null, command: '', params: [] };
  let pos = 0;

  if (line[0] === '@') {
    const end = line.indexOf(' ');
    if (end === -1) return null;
    for (const part of line.slice(1, end).split(';')) {
      if (!part) continue;
      const eq = part.indexOf('=');
      if (eq === -1) msg.tags[part] = '';
      else msg.tags[part.slice(0, eq)] = unescapeTagValue(part.slice(eq + 1));
    }
    pos = end + 1;
  }
  while (line[pos] === ' ') pos++;

  if (line[pos] === ':') {
    const end = line.indexOf(' ', pos);
    if (end === -1) return null;
    msg.prefix = line.slice(pos + 1, end);
    const bang = msg.prefix.indexOf('!');
    msg.nick = bang === -1 ? (msg.prefix.includes('.') ? null : msg.prefix) : msg.prefix.slice(0, bang);
    pos = end + 1;
  }
  while (line[pos] === ' ') pos++;

  let end = line.indexOf(' ', pos);
  if (end === -1) end = line.length;
  msg.command = line.slice(pos, end).toUpperCase();
  pos = end;

  while (pos < line.length) {
    while (line[pos] === ' ') pos++;
    if (pos >= line.length) break;
    if (line[pos] === ':') {
      msg.params.push(line.slice(pos + 1));
      break;
    }
    let next = line.indexOf(' ', pos);
    if (next === -1) next = line.length;
    msg.params.push(line.slice(pos, next));
    pos = next;
  }
  if (!msg.command) return null;
  return msg;
}

/**
 * Parse the `emotes` tag, e.g. "25:0-4,12-16/1902:6-10".
 * Positions are indices into the message's Unicode code points (not UTF-16 units).
 * @returns {{id: string, start: number, end: number}[]} sorted by start
 */
function parseEmotesTag(tag) {
  if (!tag) return [];
  const ranges = [];
  for (const group of tag.split('/')) {
    const colon = group.indexOf(':');
    if (colon === -1) continue;
    const id = group.slice(0, colon);
    for (const range of group.slice(colon + 1).split(',')) {
      const [a, b] = range.split('-').map(Number);
      if (Number.isInteger(a) && Number.isInteger(b) && b >= a) ranges.push({ id, start: a, end: b });
    }
  }
  return ranges.sort((x, y) => x.start - y.start);
}

/** Parse a `badges` tag, e.g. "broadcaster/1,subscriber/12". */
function parseBadgesTag(tag) {
  if (!tag) return [];
  return tag
    .split(',')
    .filter(Boolean)
    .map((b) => {
      const slash = b.indexOf('/');
      return slash === -1 ? { set: b, version: '' } : { set: b.slice(0, slash), version: b.slice(slash + 1) };
    });
}

const ACTION_RE = /^\u0001ACTION (.*?)\u0001?$/s;

/** Strip the CTCP ACTION wrapper used by /me. */
function parseAction(text) {
  const m = ACTION_RE.exec(text);
  return m ? { action: true, text: m[1] } : { action: false, text };
}

module.exports = { parseLine, parseEmotesTag, parseBadgesTag, parseAction, unescapeTagValue, escapeTagValue };
