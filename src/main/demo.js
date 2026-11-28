'use strict';

/**
 * Demo messages for trying out layouts and themes without a live chat.
 * Enabled with the environment variable IMMERSIVE_CHAT_DEMO=1.
 */
const { readableColor } = require('../shared/color');

const KAPPA = 'https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/1.0';
const LINES = [
  ['twitch', 'Gamer42', '#FF7F50', [{ type: 'text', text: 'Was für ein Clutch!! ' }, { type: 'emote', name: 'Kappa', url: KAPPA }]],
  ['youtube', 'Mia', '#2BA640', [{ type: 'text', text: 'Hallo aus YouTube 👋' }]],
  ['kick', 'Lena', '#53FC18', [{ type: 'text', text: 'Kick-Chat ist auch da 🔥' }]],
  ['twitch', 'NightOwl', '#8A2BE2', [{ type: 'mention', text: '@SnakeTech', login: 'snaketech' }, { type: 'text', text: ' welche Maus benutzt du?' }]],
  ['twitch', 'Pixel', '#1E90FF', [{ type: 'text', text: 'GG, nächste Runde!' }]],
];

function startDemo(hub) {
  let i = 0;
  const push = () => {
    const [platform, name, color, parts] = LINES[i % LINES.length];
    i++;
    hub.sources[platform].emit('message', {
      platform,
      kind: 'chat',
      id: `demo-${i}`,
      login: name.toLowerCase(),
      displayName: name,
      color: readableColor(color, name),
      badges: i % 3 === 0 ? [{ set: 'moderator' }] : [],
      parts,
      text: parts.map((p) => p.text || p.name).join(''),
      timestamp: Date.now(),
      mention: parts.some((p) => p.type === 'mention'),
      canReply: platform === 'twitch',
    });
    if (i === 6) {
      hub.sources.twitch.emit('message', { platform: 'twitch', kind: 'event', id: 'demo-sub', login: 'gamer42', displayName: 'Gamer42', badges: [], parts: [], system: 'Gamer42 hat für 12 Monate abonniert!', timestamp: Date.now(), eventCategory: 'subscriptions' });
    }
  };
  for (let k = 0; k < 6; k++) push();
  return setInterval(push, 4000);
}

module.exports = { startDemo };
