// Unit tests only: fake document/tracker, no game or browser sessions.
import test from 'node:test';
import assert from 'node:assert/strict';
import * as esbuild from 'esbuild';

const js = (await esbuild.build({ entryPoints: ['src/app/analytics.ts'], bundle: true, format: 'esm', write: false })).outputFiles[0].text;
let serial = 0;
async function setup({ id = '12a59d79-c8fb-4cab-bcf7-49b0f9b8d01a', dnt = '0', gpc = false, disabled = false, offline = false } = {}) {
  const scripts = [], calls = [], timers = new Map();
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { doNotTrack: dnt, globalPrivacyControl: gpc } });
  globalThis.window = {};
  globalThis.location = { origin: 'https://game.example' };
  globalThis.localStorage = { getItem: () => disabled ? '1' : null };
  globalThis.document = {
    createElement: () => ({ dataset: {} }),
    head: { append: script => scripts.push(script) },
  };
  globalThis.fetch = async (...args) => {
    calls.push(args);
    if (offline) throw new Error('offline');
    return { ok: true, json: async () => ({ website_id: id }) };
  };
  const realSet = globalThis.setTimeout, realClear = globalThis.clearTimeout;
  globalThis.setTimeout = f => { const id = timers.size + 1; timers.set(id, f); return id; };
  globalThis.clearTimeout = id => timers.delete(id);
  const mod = await import(`data:text/javascript;base64,${Buffer.from(js + `\n// ${serial++}`).toString('base64')}`);
  return { ...mod, scripts, calls, timers, restore() { globalThis.setTimeout = realSet; globalThis.clearTimeout = realClear; } };
}
const tick = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };

test('enabled tracker loads once on this origin, with official automatic pageviews and privacy options', async () => {
  const a = await setup();
  try {
    a.initAnalytics(); a.initAnalytics();
    a.trackAnalytics('play_clicked');
    await tick();
    assert.equal(a.scripts.length, 1);
    const script = a.scripts[0];
    assert.equal(script.src, '/metrics.js');
    assert.equal(script.dataset.hostUrl + '/api/send', 'https://game.example/metrics/api/send');
    assert.equal(script.dataset.autoTrack, undefined, 'official tracker defaults to automatic pageviews');
    assert.equal(script.dataset.doNotTrack, 'true');
    assert.equal(script.dataset.excludeSearch, 'true');
    assert.equal(script.dataset.excludeHash, 'true');
    assert.equal(script.dataset.errors, 'false');
    assert.equal(script.dataset.performance, 'false');
    assert.equal(script.dataset.fetchCredentials, 'omit');
    assert.equal(a.calls[0][0], '/metrics/config.json');
    const events = [];
    window.umami = { track: (...args) => { events.push(args); return Promise.resolve(); } };
    script.onload();
    assert.deepEqual(events, [['play_clicked', {}]], 'early action delivered once after script initialization');
    a.trackAnalytics('game_loaded', { loading_time_ms: 12 });
    assert.equal(events.length, 2);
  } finally { a.restore(); }
});

test('disabled config, offline, DNT, GPC and Umami opt-out do not load the tracker', async () => {
  for (const opts of [{ id: null }, { offline: true }, { dnt: '1' }, { dnt: 'yes' }, { gpc: true }, { disabled: true }]) {
    const a = await setup(opts);
    try {
      a.initAnalytics(); a.trackAnalytics('play_clicked'); await tick();
      assert.equal(a.scripts.length, 0);
      if (opts.dnt || opts.gpc || opts.disabled) assert.equal(a.calls.length, 0);
    } finally { a.restore(); }
  }
});

test('missing, blocked, throwing and rejecting trackers never escape; pending events are bounded and expire', async () => {
  const a = await setup();
  try {
    a.initAnalytics();
    for (let i = 0; i < 100; i++) a.trackAnalytics('play_clicked');
    await tick();
    const events = [];
    window.umami = { track: (...args) => events.push(args) };
    a.scripts[0].onload();
    assert.equal(events.length, 24);
    window.umami.track = () => { throw new Error('blocked'); };
    assert.doesNotThrow(() => a.trackAnalytics('game_loaded'));
    window.umami.track = () => Promise.reject(new Error('offline'));
    a.trackAnalytics('game_loaded'); await tick();
    delete window.umami;
    assert.doesNotThrow(() => a.trackAnalytics('game_loaded'));
  } finally { a.restore(); }
  const b = await setup();
  try {
    b.initAnalytics(); b.trackAnalytics('play_clicked'); await tick();
    for (const expire of b.timers.values()) expire();
    const events = [];
    window.umami = { track: (...args) => events.push(args) };
    b.scripts[0].onload();
    assert.equal(events.length, 0, 'late script does not replay expired actions');
  } finally { b.restore(); }
});

test('each attempt has one measured terminal outcome, never both success and failure', async () => {
  const a = await setup();
  try {
    a.initAnalytics(); await tick();
    const events = [];
    window.umami = { track: (name, data) => events.push({ name, data }) };
    a.scripts[0].onload();
    const first = new a.LoadingAttempt();
    first.data = { renderer: 'webgpu', release: 'abc123', cached: true };
    first.loaded(); first.loaded(); first.failed();
    const second = new a.LoadingAttempt();
    second.stage = 'initialization'; second.failed('renderer_initialization'); second.loaded();
    assert.deepEqual(events.map(e => e.name), ['game_loading_started', 'game_loaded', 'game_loading_started', 'game_loading_failed']);
    assert.equal(events[1].data.cached, true);
    assert.equal(events[3].data.error_category, 'renderer_initialization');
    for (const e of [events[1], events[3]]) assert.ok(e.data.loading_time_ms >= 0);
  } finally { a.restore(); }
});

test('page and referrer queries, fragments, credentials and identity are not collected', async () => {
  const a = await setup();
  try {
    assert.deepEqual(a.sanitizePayload('event', {
      url: 'https://user:password@game.example/?token=secret#private',
      referrer: 'https://someone:secret@referrer.example/private?email=secret#secret',
      id: 'player', salt: 'persistent',
    }), { url: '/', referrer: 'https://referrer.example' });
    assert.equal(a.sanitizePayload('identify', {}), null);
  } finally { a.restore(); }
});
