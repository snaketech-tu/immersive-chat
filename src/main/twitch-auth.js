'use strict';

/**
 * Twitch login via the OAuth "Device Code Grant Flow" for public clients.
 * No client secret and no local web server are needed: the user opens a Twitch page,
 * confirms a code, and the app polls until the token arrives.
 * https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/#device-code-grant-flow
 */

const SCOPES = ['chat:read', 'chat:edit', 'user:read:emotes', 'channel:read:redemptions'];
const ID_BASE = 'https://id.twitch.tv/oauth2';

class AuthError extends Error {
  constructor(message, code) {
    super(message);
    this.code = code;
  }
}

function form(params) {
  return new URLSearchParams(params).toString();
}

async function postForm(fetchImpl, url, params) {
  const res = await fetchImpl(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body: form(params),
  });
  let body = {};
  try { body = await res.json(); } catch { /* empty body */ }
  return { status: res.status, ok: res.ok, body };
}

/** Step 1: ask Twitch for a device code. */
async function startDeviceFlow(clientId, { fetchImpl = fetch, scopes = SCOPES } = {}) {
  if (!clientId) throw new AuthError('Keine Client-ID eingetragen.', 'no_client_id');
  const r = await postForm(fetchImpl, `${ID_BASE}/device`, { client_id: clientId, scopes: scopes.join(' ') });
  if (!r.ok) {
    throw new AuthError(
      r.body.message === 'invalid client'
        ? 'Twitch kennt diese Client-ID nicht. Bitte prüfen (und als Client-Typ „Öffentlich“ anlegen).'
        : `Twitch-Login fehlgeschlagen: ${r.body.message || r.status}`,
      'device_failed',
    );
  }
  return {
    deviceCode: r.body.device_code,
    userCode: r.body.user_code,
    verificationUri: r.body.verification_uri,
    expiresIn: r.body.expires_in,
    interval: r.body.interval || 5,
  };
}

const sleep = (ms, signal) =>
  new Promise((resolve, reject) => {
    const t = setTimeout(resolve, ms);
    signal?.addEventListener('abort', () => { clearTimeout(t); reject(new AuthError('Abgebrochen.', 'aborted')); }, { once: true });
  });

/** Step 2: poll until the user confirmed the code. Resolves with the token set. */
async function pollDeviceToken(clientId, device, { fetchImpl = fetch, signal, scopes = SCOPES, now = Date.now } = {}) {
  let interval = (device.interval || 5) * 1000;
  const deadline = now() + (device.expiresIn || 1800) * 1000;
  while (now() < deadline) {
    await sleep(interval, signal);
    const r = await postForm(fetchImpl, `${ID_BASE}/token`, {
      client_id: clientId,
      scopes: scopes.join(' '),
      device_code: device.deviceCode,
      grant_type: 'urn:ietf:params:oauth:grant-type:device_code',
    });
    if (r.ok) return toTokens(r.body, now);
    const message = String(r.body.message || '').toLowerCase();
    if (message.includes('authorization_pending')) continue;
    if (message.includes('slow_down')) { interval += 5000; continue; }
    if (message.includes('invalid device code') || message.includes('expired')) break;
    if (message.includes('access_denied') || message.includes('denied')) throw new AuthError('Anmeldung auf Twitch abgelehnt.', 'denied');
    throw new AuthError(`Twitch-Login fehlgeschlagen: ${r.body.message || r.status}`, 'token_failed');
  }
  throw new AuthError('Der Code ist abgelaufen. Bitte erneut anmelden.', 'expired');
}

function toTokens(body, now = Date.now) {
  return {
    accessToken: body.access_token,
    refreshToken: body.refresh_token || '',
    expiresAt: now() + (Number(body.expires_in) || 3600) * 1000,
    scopes: body.scope || [],
  };
}

/** Public clients refresh without a secret. Refresh tokens are single-use. */
async function refreshTokens(clientId, refreshToken, { fetchImpl = fetch, now = Date.now } = {}) {
  const r = await postForm(fetchImpl, `${ID_BASE}/token`, {
    client_id: clientId,
    grant_type: 'refresh_token',
    refresh_token: refreshToken,
  });
  if (!r.ok) throw new AuthError('Sitzung abgelaufen. Bitte erneut mit Twitch anmelden.', 'refresh_failed');
  return toTokens(r.body, now);
}

/** Returns { login, userId, scopes, expiresIn } or null when the token is invalid. */
async function validateToken(accessToken, { fetchImpl = fetch } = {}) {
  const res = await fetchImpl(`${ID_BASE}/validate`, { headers: { Authorization: `OAuth ${accessToken}` } });
  if (res.status === 401) return null;
  if (!res.ok) throw new AuthError(`Token-Prüfung fehlgeschlagen (${res.status}).`, 'validate_failed');
  const b = await res.json();
  return { login: b.login, userId: b.user_id, scopes: b.scopes || [], expiresIn: b.expires_in };
}

/**
 * Keeps a token set valid: validates on start and hourly (required by Twitch),
 * refreshes when it expires. `save` persists tokens, `onChange` reports the user.
 */
class AuthManager {
  constructor({ getClientId, load, save, onChange, fetchImpl = fetch }) {
    this.getClientId = getClientId;
    this.load = load;
    this.save = save;
    this.onChange = onChange || (() => {});
    this.fetchImpl = fetchImpl;
    this.tokens = null;
    this.user = null; // { login, userId }
    this.timer = null;
    this.pending = null;
  }

  async init() {
    this.initializing = true;
    this.tokens = this.load() || null;
    if (this.tokens) await this.ensureValid().catch(() => {});
    this.initializing = false;
    this.timer = setInterval(() => this.ensureValid().catch(() => {}), 60 * 60 * 1000);
    this.timer.unref?.();
    this.onChange(this.user);
  }

  /** Validate (and refresh if necessary). Resolves with the access token or null. */
  ensureValid() {
    if (!this.pending) this.pending = this._ensureValid().finally(() => { this.pending = null; });
    return this.pending;
  }

  async _ensureValid() {
    if (!this.tokens?.accessToken) return this._setUser(null);
    let info = await validateToken(this.tokens.accessToken, { fetchImpl: this.fetchImpl });
    if (!info && this.tokens.refreshToken) {
      try {
        this.tokens = await refreshTokens(this.getClientId(), this.tokens.refreshToken, { fetchImpl: this.fetchImpl });
        this.save(this.tokens);
        info = await validateToken(this.tokens.accessToken, { fetchImpl: this.fetchImpl });
      } catch {
        info = null;
      }
    }
    if (!info) {
      this.tokens = null;
      this.save(null);
      this._setUser(null);
      return null;
    }
    this._setUser({ login: info.login, userId: info.userId, scopes: info.scopes });
    return this.tokens.accessToken;
  }

  _setUser(user) {
    const changed = (user?.login || null) !== (this.user?.login || null);
    this.user = user;
    if (changed && !this.initializing) this.onChange(user);
    return user ? this.tokens?.accessToken : null;
  }

  async loginWithTokens(tokens) {
    this.tokens = tokens;
    this.save(tokens);
    return this.ensureValid();
  }

  logout() {
    const token = this.tokens?.accessToken;
    const clientId = this.getClientId();
    this.tokens = null;
    this.save(null);
    this._setUser(null);
    if (token && clientId) {
      postForm(this.fetchImpl, `${ID_BASE}/revoke`, { client_id: clientId, token }).catch(() => {});
    }
  }

  get accessToken() {
    return this.tokens?.accessToken || null;
  }

  dispose() {
    clearInterval(this.timer);
  }
}

module.exports = { SCOPES, AuthError, AuthManager, startDeviceFlow, pollDeviceToken, refreshTokens, validateToken };
