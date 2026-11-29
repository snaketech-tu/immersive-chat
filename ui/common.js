'use strict';

/* Shared rendering helpers for the overlay and reply windows (plain browser script). */
(function () {
  const BADGE_LABEL = { broadcaster: 'B', moderator: 'M', vip: 'V', subscriber: 'S', staff: 'T', partner: 'P' };

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  }

  function img(src, src2x, alt, cls) {
    const i = el('img', cls);
    i.src = src;
    if (src2x) i.srcset = `${src} 1x, ${src2x} 2x`;
    i.alt = alt;
    i.title = alt;
    i.decoding = 'async';
    i.draggable = false;
    i.referrerPolicy = 'no-referrer';
    // A missing image becomes its name (emotes) or disappears (badges, avatars).
    i.addEventListener('error', () => {
      if (i.classList.contains('emote') && alt) i.replaceWith(document.createTextNode(alt));
      else i.style.visibility = 'hidden';
    }, { once: true });
    return i;
  }

  /** Render message parts into `container`. Zero-width emotes stack on the previous emote. */
  function renderParts(container, parts) {
    let lastEmote = null;
    for (const p of parts) {
      if (p.type === 'emote') {
        if (p.zeroWidth && lastEmote) {
          lastEmote.classList.add('stack');
          lastEmote.appendChild(img(p.url, p.url2x, p.name, 'emote zw'));
          continue;
        }
        const wrap = el('span', 'emote-wrap');
        wrap.appendChild(img(p.url, p.url2x, p.name, 'emote'));
        container.appendChild(wrap);
        lastEmote = wrap;
      } else if (p.type === 'mention') {
        container.appendChild(el('span', 'mention', p.text));
        lastEmote = null;
      } else {
        container.appendChild(document.createTextNode(p.text));
        if (p.text.trim()) lastEmote = null;
      }
    }
  }

  function renderBadges(container, badges) {
    for (const b of badges || []) {
      if (b.url) container.appendChild(img(b.url, b.url2x, b.title || b.set, 'badge'));
      else if (BADGE_LABEL[b.set]) container.appendChild(el('span', `badge badge-text badge-${b.set}`, BADGE_LABEL[b.set]));
    }
  }

  function time(ts) {
    const d = new Date(ts);
    return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  }

  const PLATFORM_LETTER = { twitch: 'T', youtube: 'Y', kick: 'K' };

  /**
   * Build the DOM node for one chat message.
   * opts: { timestamps, platformIcon }
   */
  function renderMessage(m, opts = {}) {
    const row = el('div', `msg kind-${m.kind} pf-${m.platform || 'none'}`);
    row.dataset.id = m.id;
    if (m.platform) row.dataset.platform = m.platform;
    if (m.login) row.dataset.login = m.login;
    if (m.mention) row.classList.add('is-mention');
    if (m.isSelf || m.self) row.classList.add('is-self');
    if (m.highlighted) row.classList.add('is-highlighted');
    if (m.firstMessage) row.classList.add('is-first');
    if (m.highlightColor) row.style.setProperty('--hl', m.highlightColor);

    if (m.kind === 'system') {
      row.appendChild(el('span', 'system-text', m.text));
      return row;
    }
    if ((m.kind === 'event' || m.kind === 'superchat' || m.kind === 'redemption') && m.system) {
      row.appendChild(el('div', 'event-text', (m.kind === 'redemption' ? '🎁 ' : m.kind === 'superchat' ? '💸 ' : '★ ') + m.system));
      // Events without a user message (raids, gift bombs …) stop here.
      if (!m.parts?.length) return row;
    }
    if (m.reply) row.appendChild(el('div', 'reply-ctx', `↪ @${m.reply.parentDisplayName}: ${m.reply.parentBody}`));

    const line = el('div', 'line');
    if (opts.platformIcon && m.platform) line.appendChild(el('span', `pf pf-icon-${m.platform}`, PLATFORM_LETTER[m.platform] || '?'));
    if (opts.timestamps) line.appendChild(el('span', 'ts', time(m.timestamp)));
    const av = img(m.avatar || 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7', '', '', 'avatar');
    if (!m.avatar) av.classList.add('empty');
    line.appendChild(av);
    if (m.badges?.length) {
      const b = el('span', 'badges');
      renderBadges(b, m.badges);
      line.appendChild(b);
    }
    const name = el('span', 'name', m.displayName);
    name.style.color = m.color;
    line.appendChild(name);
    line.appendChild(el('span', m.action ? 'sep' : 'sep sep-colon', m.action ? ' ' : ':'));
    line.appendChild(document.createTextNode(' '));
    const body = el('span', 'body');
    if (m.action) body.style.color = m.color;
    let parts = m.parts || [];
    // Twitch puts "@parent " in front of replies; the reply context already shows it.
    if (m.reply && parts[0]?.type === 'mention' && parts[0].login === (m.reply.parentLogin || '').toLowerCase()) {
      parts = parts.slice(1);
      if (parts[0]?.type === 'text') parts = [{ type: 'text', text: parts[0].text.replace(/^\s+/, '') }, ...parts.slice(1)];
    }
    renderParts(body, parts);
    line.appendChild(body);
    row.appendChild(line);
    setDelivery(row, m.delivery, m.deliveryNote);
    return row;
  }

  /**
   * Own messages: "pending" (sent, waiting for Twitch), "rejected" (Twitch refused it,
   * e.g. duplicate or slow mode) or empty (delivered).
   */
  let rejectedText = 'Refused by Twitch.';
  function setRejectedText(text) {
    rejectedText = text;
  }

  function setDelivery(row, state, note) {
    row.classList.toggle('is-pending', state === 'pending');
    row.classList.toggle('is-rejected', state === 'rejected');
    row.querySelector('.delivery-note')?.remove();
    if (state === 'rejected') row.appendChild(el('div', 'delivery-note', `⚠ ${note || rejectedText}`));
  }

  /** Apply a theme ({ vars, classes }) to the document. */
  function applyTheme(css, target = document.documentElement) {
    const root = target.style;
    for (const [k, v] of Object.entries(css.vars)) root.setProperty(k, v);
    for (const [k, on] of Object.entries(css.classes)) document.body.classList.toggle(k, Boolean(on));
  }

  function translator(strings, lang) {
    const table = strings[lang] || strings.de;
    return (key, vars = {}) => (table[key] ?? strings.de[key] ?? key).replace(/\{(\w+)\}/g, (m, k) => (vars[k] !== undefined ? String(vars[k]) : m));
  }

  window.UI = { el, img, renderParts, renderBadges, renderMessage, setDelivery, setRejectedText, time, applyTheme, translator };
})();
