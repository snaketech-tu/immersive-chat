'use strict';
// Syntax check for every JS file (no bundler, so this catches typos before launching Electron).
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const files = [];
(function walk(dir) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p);
    else if (p.endsWith('.js')) files.push(p);
  }
})(path.join(__dirname, '..', 'src'));

let failed = 0;
for (const f of files) {
  try {
    execFileSync(process.execPath, ['--check', f], { stdio: 'pipe' });
  } catch (err) {
    failed++;
    process.stderr.write(err.stderr.toString());
  }
}
console.log(`${files.length - failed}/${files.length} Dateien ok`);
process.exit(failed ? 1 : 0);
