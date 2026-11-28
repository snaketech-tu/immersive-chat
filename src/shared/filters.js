'use strict';

/** Well-known chat bots, hidden when "Show bots" is off. */
const KNOWN_BOTS = new Set([
  'nightbot', 'streamelements', 'streamlabs', 'moobot', 'fossabot', 'wizebot', 'sery_bot', 'soundalerts',
  'botrixoficial', 'kofistreambot', 'pokemoncommunitygame', 'commanderroot', 'streamlootsbot', 'deepbot',
  'coebot', 'phantombot', 'ankhbot', 'stay_hydrated_bot', 'blerp', 'own3d', 'lumiastream', 'creatisbot',
  'tangiabot', 'frostytoolsdotcom', 'botisimo', 'restreambot', 'mixitupbot', 'songlistbot', 'buttsbot',
  'streamstickers', 'kickbot', 'botrix',
]);

/** Map Twitch USERNOTICE msg-id values to the event toggles in the settings. */
function twitchEventCategory(msgId) {
  if (['sub', 'resub', 'subgift', 'submysterygift', 'giftpaidupgrade', 'anongiftpaidupgrade', 'primepaidupgrade', 'communitypayforward', 'standardpayforward'].includes(msgId)) return 'subscriptions';
  if (msgId === 'raid' || msgId === 'unraid') return 'raids';
  if (msgId === 'announcement') return 'announcements';
  return 'other';
}

/**
 * Decide whether a rendered message should be shown.
 * @param {object} m   rendered message ({ platform, kind, login, displayName, text, eventCategory })
 * @param {object} s   full settings
 */
function shouldShow(m, s) {
  if (m.kind === 'system') return true;
  const p = s[m.platform];
  if (!p) return true;
  const login = (m.login || '').toLowerCase();
  const display = (m.displayName || '').toLowerCase();
  if (login && (p.blacklist.includes(login) || p.blacklist.includes(display))) return false;
  if (m.platform === 'twitch') {
    if (m.kind === 'chat') {
      if (!p.showBots && KNOWN_BOTS.has(login)) return false;
      if (p.hideCommands && /^\s*!/.test(m.text || '')) return false;
    }
    if (m.kind === 'event' && p.events[m.eventCategory || 'other'] === false) return false;
    if (m.kind === 'redemption' && !p.redemptions) return false;
  } else if (m.kind === 'event' || m.kind === 'superchat') {
    if (p.events === false) return false;
  }
  return true;
}

/** Seconds until the message fades, or 0 for "never". */
function fadeAfter(m, s) {
  const p = s[m.platform];
  if (!p) return m.kind === 'system' ? 15 : 0;
  return p.fade ? p.fadeTimeout : 0;
}

module.exports = { KNOWN_BOTS, twitchEventCategory, shouldShow, fadeAfter };
