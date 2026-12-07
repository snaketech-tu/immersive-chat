'use strict';

/**
 * Same `window.api` the pages used under Electron, on top of Tauri's IPC:
 * every request goes to the single Rust command `ipc(channel, payload)`, which only
 * accepts the known channels; events come from the Rust side as Tauri events.
 */
(function () {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const call = (channel, payload) => invoke('ipc', { request: { channel, payload: payload === undefined ? null : payload } });
  const registering = [];

  window.api = {
    async invoke(channel, payload) {
      if (channel === 'diagnostics:copy') {
        // The clipboard is written here; Rust only provides the text.
        const text = await call('diagnostics:get');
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
        return true;
      }
      return call(channel, payload);
    },
    send(channel, payload) {
      call(channel, payload).catch((e) => console.warn(channel, e));
    },
    on(channel, fn) {
      let unlisten = null;
      let cancelled = false;
      registering.push(
        listen(channel, (e) => fn(e.payload)).then((u) => {
          if (cancelled) u();
          else unlisten = u;
        }).catch((e) => console.warn(channel, e)),
      );
      return () => {
        cancelled = true;
        if (unlisten) unlisten();
      };
    },
    /** Resolves once every `on` so far really receives events (registering takes a moment). */
    listening() {
      return Promise.all(registering.splice(0));
    },
  };
})();
