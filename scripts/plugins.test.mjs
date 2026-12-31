// No client or external packages required. Substitute only the CEF module transport.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { setImmediate as tick } from 'node:timers/promises';
import { runInNewContext } from 'node:vm';

const read = path => readFileSync(new URL(path, import.meta.url), 'utf8');
const loader = read('../crates/core/src/preload.js').replaceAll('import(', 'load(');

async function boot(entries, safeMode = false, lcu = {}) {
  const document = Object.assign(new EventTarget(), { readyState: 'loading' });
  const window = {};
  const timers = new Set();
  const errors = [];
  const js = Object.keys(entries).map(path => ({ path, mtime: 1 }));
  runInNewContext(loader, {
    window, document,
    console: { info() {}, warn() {}, error: (...args) => errors.push(args) },
    setInterval() {},
    setTimeout(fn) { timers.add(fn); return fn; },
    clearTimeout(fn) { timers.delete(fn); },
    fetch: async () => ({ ok: true, json: async () => ({ js, safeMode }) }),
    load: async url => {
      const path = decodeURIComponent(new URL(url).pathname.slice(1));
      return { default: path === '__hexloom/lcu.js' ? lcu : entries[path] };
    },
  });
  await tick();
  return {
    errors, timers, refresh: window.HexLoom.reloadCss,
    async ready() { document.dispatchEvent(new Event('DOMContentLoaded')); await tick(); },
  };
}

test('independent directories, shared context within one directory, no repeated init', async () => {
  let finish, early, main;
  const seen = [];
  const client = await boot({
    'slow/index.js': ctx => { main = ctx; },
    'slow/preload.js': ctx => { early = ctx; return new Promise(r => { finish = r; }); },
    'broken/preload.js': () => { throw Error('test'); },
    'broken/index.js': () => seen.push('broken'),
    '快/index.js': ctx => seen.push(ctx.id),
    'preload.js': ctx => seen.push(ctx.id),
  });
  assert.equal(early.id, 'slow');
  assert.deepEqual(seen, []);
  await client.ready();
  assert.deepEqual(seen, ['快', 'preload.js']);
  assert.equal(main, undefined);
  finish();
  await tick();
  assert.equal(early, main);
  assert.equal(client.errors.length, 1);
  await client.refresh();
  await tick();
  assert.equal(seen.length, 2);
});

test('safe mode and preload timeout', async () => {
  const calls = [];
  const entries = {
    'a/preload.js': () => { calls.push('a'); return new Promise(() => {}); },
    'a/index.js': () => calls.push('skipped'),
    'b/index.js': () => calls.push('b'),
  };
  await (await boot(entries, true)).ready();
  assert.deepEqual(calls, []);
  const client = await boot(entries);
  for (const expire of client.timers) expire();
  await client.ready();
  assert.deepEqual(calls, ['a', 'b']);
  assert.equal(client.errors.length, 1);
});

test('shared method preserves receiver, stable order, one-shot removal, error fallback', async () => {
  const calls = [];
  const target = Object.create({ run(x) { calls.push('original'); return x + this.n; } });
  target.n = 3;
  let remove, first;
  const client = await boot({
    'z/preload.js': ({ hook }) => {
      remove = hook(target, 'run', (next, x) => { calls.push('z'); return next(2 * x); });
    },
    'a/preload.js': ({ hook }) => {
      first = hook(target, 'run', async () => { first(); calls.push('a'); throw Error('test'); });
    },
  });
  assert.equal(await target.run(2), 7);
  assert.equal(target.run(4), 11);
  assert.deepEqual(calls, ['a', 'z', 'original', 'z', 'original']);
  assert.equal(client.errors.length, 1);
  remove();
  remove();
  assert.equal(Object.hasOwn(target, 'run'), false);
});

test('a hook cannot forward twice or undo a later external replacement', async () => {
  let n = 0, remove;
  const target = { run() { ++n; } };
  await boot({ 'a/preload.js': ({ hook }) => {
    remove = hook(target, 'run', next => { next(); next(); });
  } });
  assert.throws(() => target.run(), /already called/);
  assert.equal(n, 1);
  const newer = target.run = () => 42;
  remove();
  assert.equal(target.run, newer);
});

test('quick-start handles idle, lobby, non-idle, failure and user navigation', async () => {
  const source = read('../recipes/quick-start/preload.js').replace('export default function', '(function');
  for (const phase of ['None', 'Lobby', 'ChampSelect', 'Matchmaking', 'ReadyCheck', 'InProgress', 'error', 'click', 'late']) {
    const calls = [];
    const document = new EventTarget();
    const party = {
      _currentPlayer: {}, _currentParty: phase === 'Lobby', _queues: { get: () => [1] },
      _playButtonClicked: () => calls.push('play'),
    };
    const nav = {
      activityCenter: { _activityCenterApi: { _appInstance: { __container__: {
        lookup: () => ({ get: () => true, set: (k, v) => calls.push([k, v]) }),
      } } } },
      showHome() { calls.push('home'); },
    };
    const init = runInNewContext(source + ')', {
      document, AbortController, setTimeout() {},
      fetch: async () => ({ ok: phase !== 'error', json: async () => phase === 'late' ? 'None' : phase }),
    });
    const lcu = { rcp: {
      postInit: (key, fn) => fn(key.endsWith('navigation') ? nav : party),
      get: key => key.endsWith('lock-and-load') ? { isLocked: !['click', 'late'].includes(phase) } : party,
    } };
    const client = await boot({ 'quick-start/preload.js': init }, false, lcu);
    assert.equal(calls.includes('play'), phase === 'None', 'only pre-open for idle startup');
    if (phase === 'click') {
      document.closest = () => true;
      document.dispatchEvent(new Event('pointerdown'));
    }
    await nav.showHome();
    await nav.showHome();
    assert.deepEqual(calls.shift(), ['canRunIframeProcesses', false]);
    const expected = ['None', 'late'].includes(phase) ? ['play'] : ['error','click'].includes(phase) ? ['home'] : [];
    assert.deepEqual(calls, [...expected, 'home'], phase);
    assert.equal(client.errors.length, 0);
  }
});

function quickStart(globals) {
  const source = read('../recipes/quick-start/preload.js').replace('export default function', '(function');
  const callbacks = {};
  const rcp = { postInit(name, fn) { callbacks[name] = fn; }, get: globals.get };
  const init = runInNewContext(source + ')', globals);
  init({ id: 'quick-start', lcu: { rcp } });
  return callbacks;
}

test('quick-start warms only installed modules without holding up RCP', async () => {
  const calls = [];
  const callbacks = quickStart({ document: {
    querySelector: selector => selector.includes('lol-champ-select'),
  } });
  const libs = { getDataBinding: async id => base => ({
    get(path) { calls.push([id, base + path]); return new Promise(() => {}); },
  }) };
  assert.equal(callbacks['rcp-fe-common-libs'](libs), undefined);
  await tick();
  assert.deepEqual(calls, [['quick-start', '/fe/lol-champ-select/trans.json']]);
});

test('quick-start waits for visible teammates and a hit-testable control, then cleans up', () => {
  for (const phase of ['Lobby', 'None', undefined, 'ReadyCheck', 'ChampSelect', 'timeout']) {
    const marker = { dataset: {}, remove() { this.isConnected = false; } };
    const lock = Object.freeze({ isLocked: true });
    const control = {
      offsetWidth: 40, contains: el => el === control,
      getBoundingClientRect: () => ({ x: 10, y: 10, width: 40, height: 20 }),
    };
    const names = [{ textContent: 'One', offsetWidth: 30 }];
    const root = { querySelector: () => control, querySelectorAll: () => names };
    const party = {
      _screenRoot: { getElement: () => root }, _currentPlayer: {},
      _currentParty: !phase || phase === 'None' ? null : { members: [{}, {}] },
    };
    const nav = { _gameflowData: { phase: phase === 'timeout' ? 'Lobby' : phase } };
    let frame, timeout, hit = null;
    const callbacks = quickStart({
      document: {
        createElement: () => marker, head: { append(node) { node.isConnected = true; } },
        elementFromPoint: () => hit,
      },
      get: key => key === 'fe-lol-navigation' ? nav : lock,
      getComputedStyle: () => ({ visibility: 'visible', opacity: '1' }),
      requestAnimationFrame(fn) { frame = fn; },
      setTimeout(fn) { timeout = fn; }, clearTimeout() { timeout = null; },
    });
    callbacks['rcp-fe-lol-parties'](party);
    frame();
    assert.equal(marker.dataset.ready, undefined);
    if (!phase || phase === 'Lobby' || phase === 'None') {
      hit = control;
      if (phase === 'Lobby') {
        frame();
        assert.equal(marker.dataset.ready, undefined);
        names.push({ textContent: 'Two', offsetWidth: 30 });
      }
      frame();
      assert.equal(marker.dataset.ready, '');
    }
    if (phase === 'ReadyCheck' || phase === 'ChampSelect') {
      assert.equal(marker.isConnected, false);
    } else {
      assert.equal(marker.isConnected, true);
      timeout();
    }
    assert.equal(marker.isConnected, false);
  }
});

// Exercise the recipe with a virtual clock and a mock LCU. No matchmaking calls.
function readyCheckHarness(saved = new Map()) {
  const source = read('../recipes/auto-accept/index.js').replace('export default function', '(function');
  const posts = [];
  const window = new EventTarget();
  const document = new EventTarget();
  let phase, update, tickTimer, now = 0, button, checkbox;
  let observing = false, checks = 0, mutations;
  const events = {};
  const hall = { append(box) { checkbox = box; box.isConnected = true; } };
  const app = {
    contains: node => node === hall || node.isConnected,
    querySelector() { checks++; return hall; },
  };
  const screen = {
    getElement: () => app, on(key, fn) { events[key] = fn; }, off(key) { delete events[key]; },
  };
  const state = { state: 'InProgress', playerResponse: 'None' };
  const modal = { append(node) { node.isConnected = true; button = node; } };
  document.querySelector = () => modal;
  document.createElement = () => ({
    dataset: {}, addEventListener() {}, toggleAttribute() {}, setAttribute() {},
    append(input) { this.input = input; }, querySelector() { return this.input; },
    remove() { this.isConnected = false; },
  });
  const init = runInNewContext(source + ')', {
    document, window, performance: { now: () => now },
    localStorage: { getItem: k => saved.get(k), setItem: (k, v) => saved.set(k, v) },
    MutationObserver: class {
      constructor(fn) { mutations = fn; }
      observe() { observing = true; }
      disconnect() { observing = false; }
    },
    setInterval(fn) { tickTimer = fn; return fn; },
    clearInterval(fn) { if (fn === tickTimer) tickTimer = null; },
    fetch: async (url, options) => {
      if (options?.method === 'POST') posts.push(url.split('/').pop());
      return { ok: true, json: async () => ({ ...state }) };
    },
  });
  init({ id: 'auto-accept', lcu: {
    rcp: { postInit: (_, fn) => fn({ _screenRoot: screen }) },
    onGameflowPhase(fn) { phase = fn; return () => {}; },
    onEvent(_, fn) { update = fn; return () => {}; },
  } });
  return {
    posts, state, phase, window, events,
    update(data) { update(data); },
    get observing() { return observing; },
    get checks() { return checks; },
    get checkbox() { return checkbox; },
    remount() {
      checkbox.remove();
      mutations([{ addedNodes: [{ nodeType: 1, matches: () => false, querySelector: () => hall }] }]);
    },
    set(value) { checkbox.input.checked = value; checkbox.input.onchange(); },
    get button() { return button; },
    async advance(ms) { now += ms; tickTimer?.(); await tick(); },
  };
}

test('auto-accept scopes DOM work to the visible lobby and handles button replacement', () => {
  const h = readyCheckHarness();
  h.phase('None');
  assert.equal(h.checks, 0);
  h.events.hide();
  h.phase('Lobby');
  assert.equal(h.observing, false);
  h.events.show();
  h.events.show();
  assert.equal(h.checks, 1);
  h.set(true);
  h.remount();
  assert.equal(h.checkbox.isConnected, true);
  assert.equal(h.checks, 1);
  h.events.hide();
  assert.equal(h.checkbox.isConnected, false);
  assert.equal(h.observing, false);
  h.events.show();
  assert.equal(h.checkbox.input.checked, true);
  h.phase('Matchmaking');
  assert.equal(h.observing, false);
  h.phase('None');
  h.phase('Lobby');
  assert.equal(h.checkbox.input.checked, true);
  h.window.dispatchEvent(new Event('pagehide'));
  assert.deepEqual(h.events, {});
  assert.equal(h.observing, false);
});

test('auto-accept remembers both choices across reloads without saving a one-round skip', async () => {
  const saved = new Map();
  const first = readyCheckHarness(saved);
  first.phase('Lobby');
  assert.equal(first.checkbox.input.checked, false);
  first.set(true);
  first.phase('ReadyCheck');
  first.button.onclick();
  first.window.dispatchEvent(new Event('pagehide'));

  const second = readyCheckHarness(saved);
  second.phase('None');
  second.phase('Lobby');
  assert.equal(second.checkbox.input.checked, true);
  second.phase('ReadyCheck');
  await second.advance(4000);
  assert.deepEqual(second.posts, ['accept']);
  second.phase('Lobby');
  second.set(false);
  second.window.dispatchEvent(new Event('pagehide'));

  const third = readyCheckHarness(saved);
  third.phase('Lobby');
  assert.equal(third.checkbox.input.checked, false);
  third.phase('ReadyCheck');
  await third.advance(4000);
  assert.deepEqual(third.posts, []);
});

test('auto-accept starts off and submits once, with explicit decline only while pending', async () => {
  const h = readyCheckHarness();
  h.phase('ReadyCheck');
  await h.advance(4000);
  assert.deepEqual(h.posts, []);
  h.phase('Lobby');
  h.set(true);
  h.phase('ReadyCheck');
  await h.advance(3500);
  assert.deepEqual(h.posts, []);
  h.phase('ReadyCheck');
  await h.advance(500);
  await h.advance(300);
  assert.deepEqual(h.posts, ['accept']);
  h.state.playerResponse = 'Accepted';
  h.update({ data: h.state });
  await h.button.onclick();
  assert.deepEqual(h.posts, ['accept', 'decline']);
  h.phase('ChampSelect');
  assert.equal(h.button.isConnected, false);
});

test('auto-accept respects cancellation, stale timers, manual responses and round changes', async () => {
  for (const scenario of ['off', 'manual', 'responded', 'hidden', 'expired', 'deleted', 'changed', 'unload']) {
    const h = readyCheckHarness();
    h.phase('Lobby');
    h.set(true);
    if (scenario === 'off') h.set(false);
    h.phase('ReadyCheck');
    if (scenario === 'manual') h.button.onclick();
    if (scenario === 'responded') h.state.playerResponse = 'Declined';
    if (scenario === 'hidden') h.state.suppressUx = true;
    if (scenario === 'deleted') h.update({ eventType: 'Delete' });
    if (scenario === 'unload') h.window.dispatchEvent(new Event('pagehide'));
    const pending = h.advance(scenario === 'expired' ? 8000 : 4000);
    if (scenario === 'changed') h.phase('Matchmaking');
    await pending;
    assert.deepEqual(h.posts, [], scenario);
  }
});

test('file lists are requested only on demand and a cancelled picker leaves the caller alone', async () => {
  let api, chosen = false;
  const requests = [];
  const document = Object.assign(new EventTarget(), { readyState: 'complete' });
  const window = {};
  runInNewContext(loader, {
    document, window, console, setTimeout, clearTimeout, setInterval() {},
    fetch: async (url, options) => {
      if (url.endsWith('manifest.json')) return { ok: true, json: () => ({ js: [{ path: '测试/index.js', mtime: 1 }] }) };
      requests.push([url, options.method || 'GET']);
      if (options.method === 'POST') return { ok: true, status: chosen ? 200 : 204 };
      return { ok: true, json: () => ['a #1.txt'] };
    },
    load: async url => url.endsWith('lcu.js') ? {} : { default(ctx) { api = ctx.files; } },
  });
  await tick();
  assert.equal(requests.length, 0);
  const dir = 'https://plugins/__hexloom/files/' + encodeURIComponent('测试') + '/';
  assert.equal((await api.list())[0].url, dir + 'a%20%231.txt');
  assert.equal(await api.choose(), null);
  chosen = true;
  assert.equal((await api.choose())[0].name, 'a #1.txt');
  assert.deepEqual(requests.map(r => r[1]), ['GET', 'POST', 'POST', 'GET']);
});

test('CSS edits and disable clean up a reconstructed head, even before the first load callback', async () => {
  let css = [{ path: 'a/theme.css', mtime: 1 }];
  const live = new Set();
  function link() {
    return {
      dataset: {}, after(node) { live.add(node); },
      get isConnected() { return live.has(this); },
      remove() { live.delete(this); },
    };
  }
  const document = {
    readyState: 'complete', head: { appendChild(node) { live.add(node); } },
    createElement: link, querySelectorAll: () => live,
  };
  const window = {};
  runInNewContext(loader, {
    document, window, console, CSS: { escape: x => x }, setInterval() {},
    fetch: async () => ({ ok: true, json: () => ({ css }) }), load: async () => ({}),
  });
  await tick();
  const [original] = live;
  original.remove();
  const clone = Object.assign(link(), { href: original.href, sheet: {} });
  live.add(clone);
  css[0].mtime = 2;
  await window.HexLoom.reloadCss();
  original.onload({ type: 'load' });
  const next = [...live].find(node => node.href.endsWith('=2'));
  next.onload({ type: 'load' });
  assert.deepEqual([...live], [next]);
  css = [];
  await window.HexLoom.reloadCss();
  assert.equal(live.size, 0);
});

test('wallpaper filters non-media, preserves playback on cancel, and ignores stale events', async () => {
  const source = read('../recipes/wallpaper/preload.js')
    .replace('export default function', '(function')
    .replace('export default async function', '(async function')
    .replace("import('./panel.js')", 'getPanel()');
  let player, library;
  const saved = new Map();
  const init = runInNewContext(source + ')', {
    document: { readyState: 'complete', getElementById: () => player },
    localStorage: { getItem: k => saved.get(k), setItem: (k, v) => saved.set(k, v) },
    getPanel: () => ({ default(id, lcu, lib) { library = lib; } }),
  });
  const wallpaper = {
    clear() { if (player) player.isConnected = false; player = null; },
    set({ url }) {
      this.clear();
      player = Object.assign(new EventTarget(), { url, localName: 'video', isConnected: true, dataset: {} });
    },
  };
  const entries = ['one.txt', 'a.mp4', 'b.WEBM'].map(name => ({ name, url: name }));
  await init({ id: 'wallpaper', files: { list: async () => entries }, lcu: { wallpaper } });
  const first = player;
  first.dispatchEvent(new Event('playing'));
  assert.equal(first.url, 'a.mp4');
  await library.refresh(Promise.resolve(null));
  assert.equal(player, first);
  library.next();
  first.dispatchEvent(new Event('error'));
  player.dispatchEvent(new Event('playing'));
  assert.equal(player.url, 'b.WEBM');
  assert.equal(saved.get('hexloom.wallpaper.file'), 'b.WEBM');
  await assert.rejects(library.refresh(Promise.reject(Error('read error'))));
  assert.equal(player.url, 'b.WEBM');
  player.dispatchEvent(new Event('error'));
  player.dispatchEvent(new Event('error'));
  assert.equal(player, null);
  assert.equal(library.index, -1);
});
