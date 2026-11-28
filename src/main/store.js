'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { sanitize } = require('../shared/settings-schema');

const isObj = (v) => v && typeof v === 'object' && !Array.isArray(v);

/** Merge plain objects recursively; arrays and scalars in `patch` replace the old value. */
function deepMerge(base, patch) {
  if (!isObj(base) || !isObj(patch)) return patch === undefined ? base : patch;
  const out = { ...base };
  for (const [k, v] of Object.entries(patch)) out[k] = isObj(v) && isObj(base[k]) ? deepMerge(base[k], v) : v;
  return out;
}

/** JSON settings file plus an encrypted token file in the app's userData folder. */
class Store {
  constructor(dir, safeStorage) {
    this.dir = dir;
    this.safeStorage = safeStorage;
    this.settingsFile = path.join(dir, 'settings.json');
    this.tokenFile = path.join(dir, 'auth.bin');
    fs.mkdirSync(dir, { recursive: true });
    this.settings = sanitize(this._readJson(this.settingsFile));
    this.saveTimer = null;
  }

  _readJson(file) {
    try {
      return JSON.parse(fs.readFileSync(file, 'utf8'));
    } catch {
      return null;
    }
  }

  _writeAtomic(file, data) {
    const tmp = `${file}.tmp`;
    fs.writeFileSync(tmp, data);
    fs.renameSync(tmp, file);
  }

  get() {
    return this.settings;
  }

  /** Deep-merge a partial update, sanitize, persist (debounced). Returns the new settings. */
  update(patch) {
    this.settings = sanitize(deepMerge(this.settings, patch || {}));
    clearTimeout(this.saveTimer);
    this.saveTimer = setTimeout(() => this.flush(), 300);
    return this.settings;
  }

  flush() {
    clearTimeout(this.saveTimer);
    try {
      this._writeAtomic(this.settingsFile, JSON.stringify(this.settings, null, 2));
    } catch (err) {
      console.error('Einstellungen konnten nicht gespeichert werden:', err);
    }
  }

  loadTokens() {
    try {
      const buf = fs.readFileSync(this.tokenFile);
      const json = this.safeStorage?.isEncryptionAvailable() ? this.safeStorage.decryptString(buf) : buf.toString('utf8');
      return JSON.parse(json);
    } catch {
      return null;
    }
  }

  saveTokens(tokens) {
    try {
      if (!tokens) {
        fs.rmSync(this.tokenFile, { force: true });
        return;
      }
      const json = JSON.stringify(tokens);
      const data = this.safeStorage?.isEncryptionAvailable() ? this.safeStorage.encryptString(json) : Buffer.from(json, 'utf8');
      this._writeAtomic(this.tokenFile, data);
    } catch (err) {
      console.error('Login konnte nicht gespeichert werden:', err);
    }
  }
}

module.exports = { Store, deepMerge };
