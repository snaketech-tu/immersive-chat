'use strict';

/* Shared rendering helpers for the overlay and reply windows (plain browser script). */
(function () {
  const BADGE_LABEL = { broadcaster: 'B', moderator: 'M', vip: 'V', subscriber: 'S', founder: 'F', staff: 'T', partner: 'P', bot: 'APP' };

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
    // A missing image becomes its name (emotes), a letter (known badges) or disappears.
    i.addEventListener('error', () => {
      if (i.classList.contains('emote') && alt) i.replaceWith(document.createTextNode(alt));
      else if (i.dataset.set && BADGE_LABEL[i.dataset.set]) i.replaceWith(badgeText(i.dataset.set));
      else if (i.dataset.set) i.remove();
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

  function badgeText(set) {
    return el('span', `badge badge-text badge-${set}`, BADGE_LABEL[set]);
  }

  function renderBadges(container, badges) {
    for (const b of badges || []) {
      if (b.url) {
        const i = img(b.url, b.url2x, b.title || b.set, 'badge');
        i.dataset.set = b.set;
        container.appendChild(i);
      } else if (BADGE_LABEL[b.set]) container.appendChild(badgeText(b.set));
    }
  }

  function time(ts) {
    const d = new Date(ts);
    return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  }

  const PLATFORM_NAME = { twitch: 'Twitch', youtube: 'YouTube', kick: 'Kick', chzzk: 'CHZZK', soop: 'SOOP', bilibili: 'Bilibili', discord: 'Discord' };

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
    // The user's colour, for themes that use it (accent bar, glow, name tags).
    if (m.color) row.style.setProperty('--user', m.color);

    if (m.kind === 'system') {
      row.appendChild(el('span', 'system-text', m.text));
      return row;
    }
    if ((m.kind === 'event' || m.kind === 'superchat' || m.kind === 'redemption') && m.system) {
      row.appendChild(el('div', 'event-text', (m.kind === 'redemption' ? '🎁 ' : m.kind === 'superchat' ? '💸 ' : '★ ') + m.system));
      // Events without a user message (raids, gift bombs …) stop here.
      if (!m.parts?.length) return row;
    }
    if (m.held) setHeld(row, m.held);
    if (m.reply) row.appendChild(el('div', 'reply-ctx', `↪ @${m.reply.parentDisplayName}: ${m.reply.parentBody}`));

    const line = el('div', 'line');
    if (opts.platformIcon && m.platform) {
      const pf = el('span', `pf pf-icon-${m.platform}`);
      pf.title = PLATFORM_NAME[m.platform] || m.platform;
      pf.setAttribute('aria-label', pf.title);
      line.appendChild(pf);
    }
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
    // Like Twitch: a display name in another script also shows the login, e.g. "ニンジャ (ninja)".
    if (m.platform === 'twitch' && m.login && m.displayName && m.displayName.toLowerCase() !== m.login) {
      line.appendChild(el('span', 'login-alt', ` (${m.login})`)).style.color = m.color;
    }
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

  /**
   * Messages AutoMod holds back: a note with the reason above the message, until a moderator
   * decides. `held` is { reason, state: pending | denied | expired, by }.
   */
  let heldT = (k) => k;
  function setHeldTranslator(t) {
    heldT = t;
  }

  function setHeld(row, held) {
    const st = held ? held.state : '';
    row.classList.toggle('is-held', st === 'pending');
    row.classList.toggle('held-denied', st === 'denied');
    row.classList.toggle('held-expired', st === 'expired');
    let note = row.querySelector('.held-note');
    if (!held) return note?.remove();
    if (!note) {
      note = el('div', 'held-note');
      row.prepend(note);
    }
    note.dataset.reason = held.reason;
    if (st === 'denied') note.textContent = `✕ ${held.by ? heldT('held.deniedBy', { name: held.by }) : heldT('held.denied')} · ${held.reason}`;
    else if (st === 'expired') note.textContent = `⌛ ${heldT('held.expired')} · ${held.reason}`;
    else note.textContent = `⏸ ${heldT('held.label')} · ${held.reason} · ${heldT('held.decide')}`;
  }

  /** Apply a theme ({ vars, classes }) to the document. */
  function applyTheme(css, target = document.documentElement) {
    const root = target.style;
    for (const [k, v] of Object.entries(css.vars)) root.setProperty(k, v);
    // Classes go on the element itself, so several previews can show different themes.
    const holder = target === document.documentElement ? document.body : target;
    for (const [k, on] of Object.entries(css.classes)) holder.classList.toggle(k, Boolean(on));
  }

  /** A key of an accelerator as it is written on the keyboard ("PageUp" → "Bild↑" in German). */
  const KEY_NAMES = {
    Control: ['Strg', 'Ctrl'], Shift: ['Umschalt', 'Shift'], PageUp: ['Bild↑', 'Page Up'], PageDown: ['Bild↓', 'Page Down'],
    Home: ['Pos1', 'Home'], End: ['Ende', 'End'], Escape: ['Esc', 'Esc'], Space: ['Leertaste', 'Space'],
  };
  function keyName(k, de) {
    const n = KEY_NAMES[k];
    return n ? n[de ? 0 : 1] : k;
  }

  function translator(strings, lang) {
    const table = strings[lang] || strings.en;
    return (key, vars = {}) => (table[key] ?? strings.en[key] ?? key).replace(/\{(\w+)\}/g, (m, k) => (vars[k] !== undefined ? String(vars[k]) : m));
  }

  window.UI = { keyName, el, img, renderParts, renderBadges, renderMessage, setDelivery, setRejectedText, setHeld, setHeldTranslator, time, applyTheme, translator };
})();
