'use strict';

/** Keeps the last log lines in memory for the "report a bug" diagnostics. */
const MAX = 200;
const buf = [];

function push(level, args) {
  const text = args.map((a) => (a instanceof Error ? a.message : typeof a === 'string' ? a : JSON.stringify(a))).join(' ');
  // Never keep anything that looks like a token.
  const safe = text.replace(/(oauth:|Bearer |OAuth )\S+/gi, '$1***');
  buf.push(`${new Date().toISOString().slice(11, 19)} ${level} ${safe}`);
  if (buf.length > MAX) buf.shift();
}

function install() {
  for (const level of ['log', 'warn', 'error']) {
    const orig = console[level].bind(console);
    console[level] = (...args) => {
      push(level.toUpperCase(), args);
      orig(...args);
    };
  }
}

module.exports = { install, lines: () => buf.slice(), push };
