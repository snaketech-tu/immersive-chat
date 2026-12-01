'use strict';

// Test build only: buttons for the Kick and YouTube send test (see src-tauri/src/lab.rs).
(function () {
  const $ = (id) => document.getElementById(id);
  const logEl = $('log');
  const lines = [];

  function log(title, data) {
    const time = new Date().toLocaleTimeString();
    const text = typeof data === 'string' ? data : JSON.stringify(data, null, 2);
    lines.push(`[${time}] ${title}\n${text}`);
    logEl.textContent = lines.join('\n\n');
    logEl.scrollTop = logEl.scrollHeight;
  }

  async function run(button, title, channel, payload) {
    const b = $(button);
    b.disabled = true;
    log(title, '…');
    try {
      const r = await window.api.invoke(channel, payload);
      log(`${title}: result`, r);
      return r;
    } catch (e) {
      log(`${title}: error`, String(e));
      return null;
    } finally {
      b.disabled = false;
    }
  }

  const redirect = () => `http://localhost:${$('k-port').value.trim()}${$('k-path').value.trim() || '/callback'}`;
  const showRedirect = () => { $('k-redirect-show').textContent = redirect(); };
  $('k-port').addEventListener('input', showRedirect);
  $('k-path').addEventListener('input', showRedirect);

  $('k-login').addEventListener('click', () => run('k-login', 'Kick login (browser opens, approve there)', 'lab:kick-login', {
    clientId: $('k-id').value, clientSecret: $('k-secret').value, port: Number($('k-port').value), path: $('k-path').value,
  }));
  $('k-refresh').addEventListener('click', () => run('k-refresh', 'Kick token refresh', 'lab:kick-refresh'));
  $('k-lookup').addEventListener('click', () => run('k-lookup', 'Kick channel lookup', 'lab:kick-channel', { slug: $('k-channel').value }));
  $('k-send').addEventListener('click', () => run('k-send', 'Kick send', 'lab:kick-send', { text: $('k-text').value, replyTo: $('k-reply').value }));
  $('k-emote').addEventListener('click', () => run('k-emote', 'Kick send with emote', 'lab:kick-send', { text: `${$('k-text').value} [emote:37226:KEKW]`, replyTo: '' }));
  $('k-pusher').addEventListener('click', () => run('k-pusher', 'Kick chat connection (old and new key)', 'lab:kick-pusher'));
  $('k-recent').addEventListener('click', async () => {
    const list = await run('k-recent', 'Recent Kick messages', 'lab:kick-recent');
    const sel = $('k-reply');
    sel.innerHTML = '<option value="">No reply</option>';
    for (const m of list || []) {
      const o = document.createElement('option');
      o.value = m.id;
      o.textContent = `${m.name}: ${m.text}`.slice(0, 90);
      sel.appendChild(o);
    }
  });

  $('y-login').addEventListener('click', () => run('y-login', 'YouTube sign-in window', 'lab:yt-login'));
  $('y-check').addEventListener('click', () => run('y-check', 'YouTube sign-in check', 'lab:yt-check'));
  $('y-open').addEventListener('click', () => run('y-open', 'YouTube chat page', 'lab:yt-open-chat', { source: $('y-source').value }));
  $('y-info').addEventListener('click', () => run('y-info', 'YouTube chat page info', 'lab:yt-chat-info'));
  $('y-type').addEventListener('click', () => run('y-type', 'YouTube send by typing', 'lab:yt-send-type', { text: $('y-text').value }));
  $('y-fetch').addEventListener('click', () => run('y-fetch', 'YouTube send by page request', 'lab:yt-send-fetch', { text: $('y-text').value }));
  $('y-off').addEventListener('click', () => run('y-off', 'Chat window off-screen', 'lab:yt-offscreen', { on: true }));
  $('y-on').addEventListener('click', () => run('y-on', 'Chat window back', 'lab:yt-offscreen', { on: false }));
  $('y-logout').addEventListener('click', () => run('y-logout', 'YouTube sign out', 'lab:yt-logout'));

  $('copy').addEventListener('click', async () => {
    const text = lines.join('\n\n');
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      const ta = document.createElement('textarea');
      ta.value = text;
      document.body.appendChild(ta);
      ta.select();
      document.execCommand('copy');
      ta.remove();
    }
    log('Log copied', `${text.length} characters`);
  });
  $('clear').addEventListener('click', () => { lines.length = 0; logEl.textContent = ''; });

  window.api.invoke('lab:defaults').then((d) => {
    $('k-channel').value = d.kickChannel || '';
    $('y-source').value = d.youtubeSource || '';
  }).catch(() => {});
  showRedirect();
})();
