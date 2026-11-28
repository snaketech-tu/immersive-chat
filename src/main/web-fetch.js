'use strict';

const { net, session, BrowserWindow } = require('electron');

/**
 * Network helpers for YouTube and Kick. They use Chromium's network stack (like a normal
 * browser) instead of Node's, which some sites treat as a bot.
 */

/** Pre-accept YouTube's cookie consent so EU users don't get the consent page. */
async function prepareSession() {
  const cookies = session.defaultSession.cookies;
  const expirationDate = Math.floor(Date.now() / 1000) + 365 * 24 * 3600;
  for (const [name, value] of [['SOCS', 'CAI'], ['CONSENT', 'YES+1']]) {
    await cookies.set({ url: 'https://www.youtube.com', domain: '.youtube.com', name, value, secure: true, expirationDate }).catch(() => {});
  }
}

function webFetch(url, opts = {}) {
  const headers = { ...(opts.headers || {}) };
  delete headers.Cookie; // cookies come from the session (see prepareSession)
  return net.fetch(String(url), { ...opts, headers, credentials: 'include' });
}

/**
 * Last resort for JSON endpoints behind a bot check (Kick uses Cloudflare): open the URL in a
 * hidden browser window, let the check pass, read the JSON text from the page.
 */
async function browserJson(url, timeoutMs = 20000) {
  const win = new BrowserWindow({ show: false, width: 800, height: 600, webPreferences: { sandbox: true, contextIsolation: true, javascript: true } });
  try {
    const deadline = Date.now() + timeoutMs;
    await win.loadURL(url).catch(() => {});
    while (Date.now() < deadline) {
      const text = await win.webContents.executeJavaScript('document.body ? document.body.innerText : ""', true).catch(() => '');
      const trimmed = text.trim();
      if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
        try { return JSON.parse(trimmed); } catch { /* still loading */ }
      }
      await new Promise((r) => setTimeout(r, 750));
    }
    throw new Error('Zeitüberschreitung beim Laden');
  } finally {
    win.destroy();
  }
}

module.exports = { prepareSession, webFetch, browserJson };
