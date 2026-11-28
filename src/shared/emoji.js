'use strict';

/** A compact emoji set with shortcodes for `:name` autocomplete and the picker. */
const GROUPS = {
  Smileys: [
    ['😀', 'grinning'], ['😁', 'grin'], ['😂', 'joy'], ['🤣', 'rofl'], ['😅', 'sweat_smile'], ['😆', 'laughing'],
    ['😉', 'wink'], ['😊', 'blush'], ['🙂', 'slight_smile'], ['🙃', 'upside_down'], ['😍', 'heart_eyes'],
    ['🥰', 'smiling_hearts'], ['😘', 'kiss'], ['😎', 'sunglasses'], ['🤓', 'nerd'], ['🤔', 'thinking'],
    ['🤨', 'raised_eyebrow'], ['😐', 'neutral'], ['😑', 'expressionless'], ['🙄', 'eye_roll'], ['😏', 'smirk'],
    ['😬', 'grimace'], ['😮', 'open_mouth'], ['😲', 'astonished'], ['😳', 'flushed'], ['🥺', 'pleading'],
    ['😢', 'cry'], ['😭', 'sob'], ['😤', 'triumph'], ['😠', 'angry'], ['😡', 'rage'], ['🤬', 'cursing'],
    ['🤯', 'exploding_head'], ['😱', 'scream'], ['🥶', 'cold'], ['🥵', 'hot'], ['😴', 'sleeping'],
    ['🤤', 'drool'], ['🤢', 'nauseated'], ['🤮', 'vomit'], ['🤡', 'clown'], ['💀', 'skull'], ['👻', 'ghost'],
    ['👽', 'alien'], ['🤖', 'robot'], ['😈', 'smiling_imp'], ['🫡', 'salute'], ['🫠', 'melting'], ['🤫', 'shush'],
    ['🤭', 'hand_over_mouth'], ['🥲', 'smiling_tear'], ['😇', 'innocent'], ['🤑', 'money_mouth'],
  ],
  Gesten: [
    ['👍', 'thumbsup'], ['👎', 'thumbsdown'], ['👌', 'ok_hand'], ['✌️', 'v'], ['🤞', 'crossed_fingers'],
    ['🤙', 'call_me'], ['👋', 'wave'], ['👏', 'clap'], ['🙌', 'raised_hands'], ['🙏', 'pray'], ['💪', 'muscle'],
    ['🤝', 'handshake'], ['👀', 'eyes'], ['🫶', 'heart_hands'], ['🤘', 'metal'], ['👉', 'point_right'],
    ['👈', 'point_left'], ['☝️', 'point_up'], ['🫵', 'point_at_you'], ['🤷', 'shrug'], ['🤦', 'facepalm'],
  ],
  Herzen: [
    ['❤️', 'heart'], ['🧡', 'orange_heart'], ['💛', 'yellow_heart'], ['💚', 'green_heart'], ['💙', 'blue_heart'],
    ['💜', 'purple_heart'], ['🖤', 'black_heart'], ['🤍', 'white_heart'], ['💔', 'broken_heart'],
    ['💕', 'two_hearts'], ['💖', 'sparkling_heart'], ['💯', '100'], ['🔥', 'fire'], ['✨', 'sparkles'],
    ['⭐', 'star'], ['💥', 'boom'], ['💤', 'zzz'], ['💩', 'poop'],
  ],
  Gaming: [
    ['🎮', 'video_game'], ['🕹️', 'joystick'], ['🏆', 'trophy'], ['🥇', 'first_place'], ['🎯', 'dart'],
    ['🎲', 'game_die'], ['⚔️', 'swords'], ['🛡️', 'shield'], ['🏹', 'bow'], ['💣', 'bomb'], ['🔫', 'gun'],
    ['🧠', 'brain'], ['👑', 'crown'], ['💎', 'gem'], ['🚀', 'rocket'], ['⏰', 'alarm'], ['🎉', 'tada'],
    ['🎊', 'confetti'], ['🎵', 'music'], ['📢', 'loudspeaker'], ['🔔', 'bell'], ['💰', 'moneybag'],
    ['🍕', 'pizza'], ['🍔', 'burger'], ['🍿', 'popcorn'], ['☕', 'coffee'], ['🍺', 'beer'], ['🥤', 'drink'],
  ],
  Symbole: [
    ['✅', 'check'], ['❌', 'x'], ['⚠️', 'warning'], ['❓', 'question'], ['❗', 'exclamation'], ['➡️', 'arrow_right'],
    ['⬅️', 'arrow_left'], ['⬆️', 'arrow_up'], ['⬇️', 'arrow_down'], ['🔴', 'red_circle'], ['🟢', 'green_circle'],
    ['🆗', 'ok'], ['🆕', 'new'], ['🔝', 'top'], ['🚫', 'no_entry'], ['💬', 'speech'], ['🐍', 'snake'],
    ['🐐', 'goat'], ['🐸', 'frog'], ['🐱', 'cat'], ['🐶', 'dog'], ['🦊', 'fox'], ['🐧', 'penguin'], ['🦆', 'duck'],
  ],
};

const EMOJI = [];
for (const [group, list] of Object.entries(GROUPS)) {
  for (const [char, name] of list) EMOJI.push({ char, name, group });
}

/** Emoji whose shortcode contains the query (prefix matches first). */
function searchEmoji(query, limit = 40) {
  const q = (query || '').toLowerCase().replace(/^:/, '');
  if (!q) return EMOJI.slice(0, limit);
  const pre = [], sub = [];
  for (const e of EMOJI) {
    if (e.name.startsWith(q)) pre.push(e);
    else if (e.name.includes(q)) sub.push(e);
  }
  return pre.concat(sub).slice(0, limit);
}

/** Replace complete shortcodes like ":joy:" with their emoji. Unknown codes stay untouched. */
function replaceShortcodes(text) {
  return String(text).replace(/:([a-z0-9_+-]{1,32}):/gi, (m, name) => {
    const e = EMOJI.find((x) => x.name === name.toLowerCase());
    return e ? e.char : m;
  });
}

module.exports = { EMOJI, GROUPS: Object.keys(GROUPS), searchEmoji, replaceShortcodes };
