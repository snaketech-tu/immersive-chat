'use strict';

const { contextBridge, ipcRenderer } = require('electron');

const INVOKE = new Set([
  'app:init', 'reply:get-emotes', 'reply:send', 'settings:update', 'hotkeys:check', 'auth:start',
  'theme:export', 'theme:import', 'youtube:detect', 'diagnostics:get', 'diagnostics:copy', 'bug:report',
]);
const SEND = new Set([
  'overlay:set-size', 'overlay:edit-done', 'overlay:toggle-edit', 'overlay:reset-position', 'overlay:center', 'open-config-folder',
  'reply:close', 'reply:resize', 'reply:target', 'reply:open-settings',
  'hotkeys:suspend', 'auth:cancel', 'auth:logout', 'open-external',
]);
const RECEIVE = new Set([
  'chat:message', 'chat:remove', 'chat:state', 'chat:emotes', 'chat:avatar', 'settings:changed', 'settings:tab', 'app:update',
  'overlay:edit-mode', 'overlay:reply-mode', 'overlay:reply-target',
  'reply:open', 'reply:closed', 'auth:status',
]);

contextBridge.exposeInMainWorld('api', {
  invoke(channel, payload) {
    if (!INVOKE.has(channel)) throw new Error(`invoke not allowed: ${channel}`);
    return ipcRenderer.invoke(channel, payload);
  },
  send(channel, payload) {
    if (!SEND.has(channel)) throw new Error(`send not allowed: ${channel}`);
    ipcRenderer.send(channel, payload);
  },
  on(channel, fn) {
    if (!RECEIVE.has(channel)) throw new Error(`listen not allowed: ${channel}`);
    const handler = (_e, payload) => fn(payload);
    ipcRenderer.on(channel, handler);
    return () => ipcRenderer.removeListener(channel, handler);
  },
});
