// Synthetic input/DOM tests only: no browser server, game, or gameplay QA.
// node --test test/touch-gamepad.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import * as esbuild from 'esbuild';

class Target {
  listeners = new Map();
  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type).add(fn);
  }
  removeEventListener(type, fn) { this.listeners.get(type)?.delete(fn); }
  dispatchEvent(e) { for (const fn of this.listeners.get(e.type) ?? []) fn(e); return true; }
}
class Element extends Target {
  children = []; dataset = {}; attributes = new Set(); hidden = false;
  style = { setProperty() {}, removeProperty() {} };
  classList = { add() {}, remove() {} };
  append(...children) { for (const c of children) { c.parent = this; this.children.push(c); } }
  setAttribute(name) { this.attributes.add(name); }
  removeAttribute(name) { this.attributes.delete(name); }
  hasAttribute(name) { return this.attributes.has(name); }
  toggleAttribute(name, on) { if (on) this.attributes.add(name); else this.attributes.delete(name); }
  getBoundingClientRect() { return { left: 0, top: 0, width: 1024, height: 768 }; }
  closest(selector) {
    if (selector === '[data-ctl]' && this.dataset.ctl) return this;
    if (selector === '.stick' && this.className === 'stick') return this;
    return this.parent?.closest(selector) ?? null;
  }
}
class Canvas extends Element {}
let now = 100, pads = [];
const win = new Target();
Object.assign(globalThis, {
  addEventListener: (...a) => win.addEventListener(...a),
  removeEventListener: (...a) => win.removeEventListener(...a),
  dispatchEvent: e => win.dispatchEvent(e),
  HTMLElement: Element, HTMLCanvasElement: Canvas,
  document: { documentElement: new Element(), createElement: () => new Element(), visibilityState: 'visible' },
  localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
  innerWidth: 1024, innerHeight: 768,
  matchMedia: () => ({ matches: true }),
  getComputedStyle: () => ({}),
  requestAnimationFrame: () => 1, cancelAnimationFrame() {},
});
Object.defineProperty(globalThis, 'performance', { configurable: true, value: { now: () => now } });
Object.defineProperty(globalThis, 'navigator', {
  configurable: true, value: { getGamepads: () => pads },
});
const bundle = await esbuild.build({
  stdin: { contents: `
    export { TouchControls, setSteering } from './src/app/touch.ts';
    export { PadPoller } from './src/input/gamepad.ts';
    export * as P from './src/input/proto.ts';
  `, resolveDir: new URL('..', import.meta.url).pathname, loader: 'ts' },
  bundle: true, format: 'esm', write: false,
  plugins: [{
    name: 'test-translations',
    setup(build) {
      build.onResolve({ filter: /\/i18n$/ }, () => ({ path: 'i18n', namespace: 'test' }));
      build.onLoad({ filter: /.*/, namespace: 'test' }, () => ({
        contents: 'export const N = s => s, t = s => s, percent = n => String(n);',
      }));
    },
  }],
});
const { TouchControls, setSteering, PadPoller, P } = await import(
  'data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].text).toString('base64'));

const physical = (index = 0) => ({
  id: 'Xbox Wireless Controller', connected: true, mapping: 'standard', index,
  axes: [0, 0, 0, 0],
  buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })),
});
function fixture() {
  now += 1000; pads = [];
  const memory = new SharedArrayBuffer(4096), h = new Int32Array(memory), u8 = new Uint8Array(memory);
  const poller = new PadPoller(h, u8, 0, () => {}, () => {});
  const stage = new Element(), canvas = new Canvas();
  stage.append(canvas);
  const controls = new TouchControls(stage, { toast() {}, log() {} });
  const keys = [], touchPads = [];
  const status = new Map([['frames', 100], ['drive', 0]]);
  controls.start({
    status: { read: () => status },
    input: {
      padUsed: () => poller.lastUse, padPressed: () => poller.lastPress,
      key: (...a) => keys.push(a),
      touchPad(t) { touchPads.push(t); poller.setTouch(t); },
      menuScale() {}, viewRoll() {},
    },
  });
  const root = stage.children.find(el => el.className === 'touch');
  const frame = () => { now += 120; poller.poll(); controls.frame(); };
  const touch = () => {
    now++;
    stage.dispatchEvent({ type: 'pointerdown', pointerType: 'touch', target: canvas, stopPropagation() {} });
  };
  const pressTouch = (id, finger = 1) => {
    touch();
    const target = root.children.find(el => el.dataset.ctl === id);
    root.dispatchEvent({ type: 'pointerdown', pointerType: 'touch', pointerId: finger, target, preventDefault() {} });
  };
  const close = () => { controls.stop(); poller.dispose(); };
  return { poller, controls, stage, canvas, root, h, status, keys, touchPads, frame, touch, pressTouch, close };
}

test('buttons hide all overlays; touch restores them even while the same button stays held', () => {
  const f = fixture();
  try {
    f.frame();
    assert.equal(f.controls.state().menu, true);
    pads = [physical()];
    f.frame();
    assert.equal(f.poller.lastUse, 0, 'connection alone is not use');
    assert.equal(f.root.hidden, false);
    pads[0].buttons[0] = { pressed: true, value: 1 };
    f.frame();
    assert.equal(f.root.hidden, true);
    assert.equal(f.stage.hasAttribute('data-touch-away'), true, 'also hides the page touch-menu button');
    f.touch();
    assert.equal(f.root.hidden, false, 'restore on the touch itself, without waiting for another frame');
    assert.equal(f.stage.hasAttribute('data-touch-away'), false);
    f.frame();
    assert.equal(f.controls.state().menu, true, 'held A does not steal visibility back');
    pads = [];
    f.frame();
    assert.equal(f.root.hidden, false, 'disconnect is not use');
  } finally { f.close(); }
  assert.equal(f.stage.hasAttribute('data-touch-away'), false);
});

test('sticks/triggers switch overlays, ignoring drift, release, and newly connected off-centre axes', () => {
  const f = fixture();
  try {
    pads = [physical()];
    pads[0].axes[0] = 0.7;
    f.frame();
    assert.equal(f.poller.lastUse, 0, 'initial position is a baseline, not movement');
    pads[0].axes[0] = 0;
    f.frame();
    for (const v of [0.08, -0.12, 0.24, -0.24]) {
      pads[0].axes[0] = v;
      f.frame();
      assert.equal(f.root.hidden, false);
    }
    const axisBits = new Float32Array(1); const bits = new Int32Array(axisBits.buffer);
    bits[0] = Atomics.load(f.h, P.IM_PAD_AXIS + P.PAD_AXIS_LX);
    assert.ok(Math.abs(axisBits[0] + 0.24) < 1e-6, 'activity tracking must not modify driving axes');
    pads[0].axes[0] = 0.65;
    f.frame();
    assert.equal(f.root.hidden, true);
    f.touch(); f.frame();
    assert.equal(f.root.hidden, false, 'holding the stick does not steal visibility back');
    pads[0].axes[0] = 0;
    f.frame();
    assert.equal(f.root.hidden, false, 'returning to neutral is not new activity');
    pads[0].buttons[7] = { pressed: false, value: 0.4 };
    f.frame();
    assert.equal(f.root.hidden, true, 'analog trigger movement counts before a digital press');
    f.touch();
    pads[0].buttons[7].value = 0;
    f.frame();
    assert.equal(f.root.hidden, false);
    pads[0].buttons[7].value = 0.4;
    f.frame();
    assert.equal(f.root.hidden, true, 'a second trigger pull to the same position still counts');
  } finally { f.close(); }
});

test('hidden state survives menu/race transitions; switching to pad releases touch keys, buttons and steering', () => {
  const f = fixture();
  try {
    pads = [physical()]; f.frame();
    pads[0].buttons[0] = { pressed: true, value: 1 }; f.frame();
    f.status.set('drive', 1); f.frame();
    assert.equal(f.root.hidden, true, 'entering a race does not restore overlays');
    f.touch();
    assert.equal(f.controls.state().shown, true);
    f.pressTouch('gas');
    assert.deepEqual(f.keys.at(-1), ['ArrowUp', true]);
    f.pressTouch('nitro', 2);
    assert.notEqual(f.controls.state().buttons, 0);
    // Synthetic touch pad activity is not activity on the physical gamepad.
    const before = f.poller.lastUse;
    f.frame();
    assert.equal(f.poller.lastUse, before);
    assert.equal(f.root.hidden, false);
    pads[0].buttons[1] = { pressed: true, value: 1 }; f.frame();
    assert.equal(f.root.hidden, true);
    assert.ok(f.keys.some(([k, down]) => k === 'ArrowUp' && !down));
    assert.ok(f.keys.some(([k, down]) => k === 'AltLeft' && !down));
    assert.deepEqual(f.controls.state().keys, []);
    assert.equal(f.controls.state().buttons, 0);
    assert.equal(f.touchPads.at(-1), null, 'remove the synthetic controller when hidden');
    f.status.set('drive', 0); f.frame();
    assert.equal(f.root.hidden, true, 'returning to menus does not restore overlays');
    f.touch();
    assert.equal(f.controls.state().menu, true);
    f.status.set('drive', 1); f.frame();
    setSteering('stick');
    f.controls.stickDown({ pointerId: 3, clientX: 100, clientY: 100 });
    f.controls.stickMove({ clientX: 140 });
    assert.ok(f.controls.state().lx > 0);
    pads[0].buttons[2] = { pressed: true, value: 1 }; f.frame();
    assert.equal(f.controls.state().lx, 0);
    assert.equal(f.touchPads.at(-1), null);
  } finally { f.close(); setSteering('buttons'); }
});

test('one stage input-method flag hides the complete touch overlay and page menu button', async () => {
  const css = await readFile(new URL('../src/app/style.css', import.meta.url), 'utf8');
  assert.match(css, /\.stage\[data-touch-away\]\s+:is\(\.touch,\s*\.stage-menu\)\s*\{\s*display:\s*none;\s*\}/);
});
