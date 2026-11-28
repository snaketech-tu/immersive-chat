'use strict';

/** Minimal WebSocket stand-in: records sent frames, lets tests push server frames. */
class FakeSocket {
  static instances = [];
  constructor(url) {
    this.url = url;
    this.sent = [];
    this.readyState = 0;
    FakeSocket.instances.push(this);
    setImmediate(() => {
      this.readyState = 1;
      this.onopen?.();
    });
  }
  send(data) { this.sent.push(data); }
  close() {
    this.readyState = 3;
    this.onclose?.();
  }
  receive(data) { this.onmessage?.({ data }); }
  static last() { return FakeSocket.instances[FakeSocket.instances.length - 1]; }
  static reset() { FakeSocket.instances = []; }
}

/** fetch stub: routes is [ [urlSubstringOrRegex, responseFactory] ]. */
function fakeFetch(routes, calls = []) {
  return async (url, opts = {}) => {
    const u = String(url);
    calls.push({ url: u, opts });
    for (const [match, respond] of routes) {
      if (typeof match === 'string' ? u.includes(match) : match.test(u)) {
        const r = typeof respond === 'function' ? respond(u, opts) : respond;
        const status = r.status ?? 200;
        return {
          status,
          ok: status >= 200 && status < 300,
          json: async () => r.json ?? JSON.parse(r.text ?? '{}'),
          text: async () => r.text ?? JSON.stringify(r.json ?? {}),
        };
      }
    }
    return { status: 404, ok: false, json: async () => ({}), text: async () => '' };
  };
}

const tick = () => new Promise((r) => setImmediate(r));

module.exports = { FakeSocket, fakeFetch, tick };
