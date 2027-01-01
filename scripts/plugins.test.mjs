// No client or external packages required. Substitute only the CEF module transport.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { setImmediate as tick } from 'node:timers/promises';
import { runInNewContext } from 'node:vm';

const read = path => readFileSync(new URL(path, import.meta.url), 'utf8');
const loader = read('../crates/core/src/preload.js').replaceAll('import(', 'load(');

async function boot(entries, safeMode = false, lcu = {}, request, welcome, panel = () => {}) {
  const document = Object.assign(new EventTarget(), { readyState: 'loading' });
  const window = {};
  const timers = new Set();
  const errors = [];
  const loaded = [];
  const js = Object.keys(entries).map(path => ({ path, mtime: 1 }));
  runInNewContext(loader, {
    window, document, structuredClone,
    console: { info() {}, warn() {}, error: (...args) => errors.push(args) },
    setInterval() {},
    setTimeout(fn) { timers.add(fn); return fn; },
    clearTimeout(fn) { timers.delete(fn); },
    fetch: async (url, options) => url.endsWith('/manifest.json')
      ? { ok: true, json: async () => ({ js, safeMode }) }
      : request(url, options),
    load: async url => {
      const path = decodeURIComponent(new URL(url).pathname.slice(1));
      if (path === '__hexloom/panel.js') return { default: panel };
      if (path === '__hexloom/welcome.js') return { default: welcome };
      if (Object.hasOwn(entries, path)) loaded.push(path);
      return { default: path === '__hexloom/lcu.js' ? lcu : entries[path] };
    },
  });
  await tick();
  return {
    errors, loaded, timers, refresh: window.HexLoom.reloadCss,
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

test('bare root files load once without a default export or project folder', async () => {
  const client = await boot({ '独立脚本.js': undefined, 'demo.mjs': undefined });
  assert.deepEqual(client.loaded, []);
  await client.ready();
  await client.refresh();
  assert.deepEqual(client.loaded, ['独立脚本.js', 'demo.mjs']);
  assert.deepEqual(client.errors, []);
});

function installSettings(saved) {
  return async (url, options) => {
    assert.ok(url.startsWith('/data-store/v1/install-settings/hexloom-'));
    if (options.method === 'POST') {
      saved.set(url, JSON.parse(options.body));
      return { ok: true, status: 204 };
    }
    return { ok: true, status: saved.has(url) ? 200 : 204, json: async () => saved.get(url) };
  };
}

async function pluginStorage(id, saved) {
  let storage;
  await boot({ [id + '/preload.js']: ctx => { storage = ctx.storage; } }, false, {}, installSettings(saved));
  return storage;
}

test('panel accepts optional actions per project and shares settings with welcome', async () => {
  const saved = new Map();
  const lcu = { rcp: { whenReady: async () => {} } };
  let ui, remove, obsolete, welcomeStorage, refreshes = 0;
  const entries = {
    'theme/preload.js': ({ menu }) => { obsolete = menu('A', () => {}); },
    'theme/index.js': ({ menu }) => { remove = menu.panel('Appearance', () => 'theme'); },
    'test.js': ({ menu }) => menu.action('Appearance', () => 'test'),
  };
  const run = async safe => {
    const client = await boot(entries, safe, lcu, installSettings(saved),
      ctx => { welcomeStorage = ctx.storage; }, ctx => {
        ui = ctx;
        return () => { refreshes++; };
      });
    await client.ready();
    assert.deepEqual(client.errors, []);
  };
  await run(true);
  assert.equal(ui, undefined);
  await run(false);
  assert.equal(ui.storage, welcomeStorage);
  assert.equal(ui.menuItems.size, 2);
  const initial = refreshes;
  obsolete();
  assert.equal(refreshes, initial);
  assert.equal(ui.menuItems.get('theme').kind, 'panel');
  assert.equal(ui.menuItems.get('theme').run(), 'theme');
  remove();
  assert.equal(refreshes, initial + 1);
  assert.equal(ui.menuItems.size, 1);
  assert.equal(ui.menuItems.get('test.js').kind, 'action');
  assert.equal(ui.menuItems.get('test.js').run(), 'test');
  const menu = ui.projectMenu('switch');
  assert.throws(() => menu.toggle('Invalid', null, () => {}), /boolean/);
  assert.throws(() => menu.action(' ', () => {}), /label/);
  let active = false;
  const off = menu.toggle('Enabled', () => active, value => { active = value; });
  assert.equal(refreshes, initial + 2);
  const item = ui.menuItems.get('switch');
  assert.equal(item.kind, 'toggle');
  assert.equal(item.checked(), false);
  item.run(true);
  assert.equal(item.checked(), true);
  off();
  assert.equal(ui.menuItems.size, 1);
  await ui.storage.set('hideIcon', true);
  await welcomeStorage.set('welcomed', true);
  await run(false);
  assert.equal(await ui.storage.get('hideIcon'), true);
  assert.equal(await ui.storage.get('welcomed'), true);
});

test('panel mounts once even when navigation never reports readiness', async () => {
  for (const lcu of [{}, { rcp: { whenReady: () => new Promise(() => {}) } }]) {
    let mounts = 0, notices = 0;
    const client = await boot({}, false, lcu, installSettings(new Map()),
      () => { notices++; }, () => { mounts++; });
    assert.equal(mounts, 0);
    await client.ready();
    await client.refresh();
    assert.equal(mounts, 1);
    assert.equal(notices, 0);
  }
});

function panelHarness(sidebar, hidden = false) {
  let onMutation, label;
  const document = {
    body: { querySelector() { return sidebar; } },
    documentElement: { lang: '' },
    createElement() {
      return {
        dataset: {}, append() {}, setAttribute() {},
        get isConnected() { return sidebar.isConnected && sidebar.contains(this); },
        remove() { if (sidebar.contains(this)) sidebar.icon = null; },
      };
    },
    head: { append() {} }, addEventListener() {},
  };
  const mount = runInNewContext(read('../crates/core/src/panel.js')
    .replace('export default async function', 'async function') + '\nmount', {
    document, window: { addEventListener() {} },
    MutationObserver: class {
      constructor(fn) { onMutation = fn; }
      observe() {}
      disconnect() {}
    },
  });
  const done = mount({
    storage: { get: async () => hidden },
    projectMenu(id) { return { action(text) { if (id === 'open-plugins') label = text; } }; },
  });
  return { document, done, mutate: () => onMutation(), get label() { return label; } };
}

test('panel reads the client language only after the friends bar appears', async () => {
  let bar;
  const panel = panelHarness({ querySelector: () => bar, contains: () => false });
  await tick();
  assert.equal(panel.label, undefined);
  panel.document.documentElement.lang = 'zh-CN';
  bar = { before() {} };
  panel.mutate();
  await panel.done;
  assert.equal(panel.label, '插件目录');
});

test('champion select can detach and update the friends list without an icon insertion loop', async () => {
  let inserts = 0;
  const bar = { before(node) { sidebar.icon = node; inserts++; } };
  const sidebar = {
    isConnected: true, icon: null,
    contains(node) { return this.icon === node; },
    querySelector: () => bar,
  };
  const panel = panelHarness(sidebar);
  await panel.done;
  assert.equal(inserts, 1);
  const icon = sidebar.icon;
  sidebar.isConnected = false;
  assert.equal(icon.isConnected, false);
  panel.mutate();
  assert.equal(inserts, 1, 'a detached sidebar still owns its icon');

  // A real roster rebuild removes the icon. Inserting it queues another mutation.
  icon.remove();
  panel.mutate();
  panel.mutate();
  assert.equal(inserts, 2);
  sidebar.isConnected = true;
  assert.equal(icon.isConnected, true);
  panel.mutate();
  assert.equal(inserts, 2);
});

test('a hidden panel icon stays hidden while the sidebar is detached', async () => {
  const sidebar = {
    isConnected: false, contains: () => false,
    querySelector: () => ({ before() { assert.fail('unexpected icon insertion'); } }),
  };
  const panel = panelHarness(sidebar, true);
  await panel.done;
  panel.mutate();
  sidebar.isConnected = true;
  panel.mutate();
});

test('welcome waits for an idle, visible lobby and persists once across fresh loads', async () => {
  const saved = new Map(), cards = [];
  let loaded = 0, phase, mutation, splash = true, fail = true;
  const document = Object.assign(new EventTarget(), {
    hidden: true, documentElement: { lang: 'zh-CN' }, querySelector: () => splash,
  });
  const lcu = {
    rcp: { whenReady: async name => assert.equal(name, 'rcp-fe-lol-navigation') },
    onGameflowPhase(fn) { phase = fn; return () => { phase = null; }; },
  };
  const show = runInNewContext(read('../crates/core/src/welcome.js')
    .replace('export default function welcome', '(function welcome') + ')', {
    document,
    MutationObserver: class {
      constructor(fn) { this.fn = fn; }
      observe() { mutation = this.fn; }
      disconnect() { mutation = null; }
    },
    fetch: async (url, options) => {
      assert.equal(url, '/lol-rewards/v1/celebrations/fsc');
      assert.equal(options.method, 'POST');
      cards.push(JSON.parse(options.body));
      return { ok: !fail, status: fail ? 503 : 204 };
    },
  });
  const start = async (safe = false) => {
    const client = await boot({}, safe, lcu, installSettings(saved), ctx => { loaded++; show(ctx); });
    await client.ready();
    await client.refresh();
    await tick();
  };
  await start(true);
  assert.equal(loaded, 0);
  await start();
  phase('Lobby');
  assert.equal(cards.length, 0);
  document.hidden = false;
  document.dispatchEvent(new Event('visibilitychange'));
  phase('ChampSelect');
  splash = false;
  mutation();
  assert.equal(cards.length, 0);
  phase('None');
  await tick();
  assert.equal(saved.size, 0);
  assert.equal(phase, null);
  assert.equal(mutation, null);
  assert.equal(cards.length, 1);
  fail = false;
  await start();
  phase('Lobby');
  document.dispatchEvent(new Event('visibilitychange'));
  await tick();
  assert.equal(cards.length, 2);
  assert.equal(cards[1].canvas.title, 'HexLoom 已就绪');
  assert.equal(cards[1].rewards[0].image, 'https://plugins/__hexloom/logo.svg');
  assert.equal(saved.size, 1);
  await start();
  assert.equal(loaded, 2);
});

test('storage is lazy, scoped to the project and shared between both entries', async () => {
  const saved = new Map(), requests = [];
  let first, second, root;
  const client = await boot({
    '主题 #1/preload.js': ctx => { first = ctx.storage; },
    '主题 #1/index.js': ctx => { second = ctx.storage; },
    'test.js': ctx => { root = ctx.storage; },
  }, false, {}, (url, options) => {
    requests.push(url);
    return installSettings(saved)(url, options);
  });
  await client.ready();
  assert.equal(first, second);
  assert.deepEqual(requests, []);
  assert.equal(await first.get('empty', false), false);
  assert.equal(await first.get('constructor'), undefined);
  assert.equal(requests.length, 1);
  assert.equal(requests[0], '/data-store/v1/install-settings/hexloom-' + encodeURIComponent('主题 #1'));
  const input = { nested: [1] };
  const writing = first.set('theme', input);
  input.nested.push(2);
  await Promise.all([writing, first.set('__proto__', false), root.set('theme', null)]);
  (await second.get('theme')).nested.push(3);
  assert.deepEqual(await first.get('theme'), { nested: [1] });
  assert.equal(await root.get('theme', true), null);
  const fresh = await pluginStorage('主题 #1', saved);
  assert.equal(await fresh.get('__proto__', true), false);
  assert.deepEqual(await fresh.get('theme'), { nested: [1] });
  assert.equal(saved.size, 2);
});

test('failed storage operations preserve the last good state and allow retries', async () => {
  let storage, fail = true;
  const saved = new Map();
  await boot({ 'a/preload.js': ctx => { storage = ctx.storage; } }, false, {},
    (url, options) => fail ? { ok: false, status: 503 } : installSettings(saved)(url, options));
  await assert.rejects(storage.get('enabled', false), /503/);
  fail = false;
  await storage.set('enabled', true);
  fail = true;
  await assert.rejects(storage.set('enabled', false), /503/);
  fail = false;
  await assert.rejects(storage.set('key', undefined), /JSON/);
  await assert.rejects(storage.get(''), /key/);
  await storage.set('count', 0);
  const fresh = await pluginStorage('a', saved);
  assert.equal(await fresh.get('enabled'), true);
  assert.equal(await fresh.get('count', 1), 0);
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
async function readyCheckHarness(saved = new Map(), legacy = new Map()) {
  const source = read('../recipes/auto-accept/index.js').replace('export default async function', '(async function');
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
    localStorage: { getItem: k => legacy.get(k) ?? null },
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
  let toggle;
  const menu = { toggle(label, read, change) { toggle = { label, read, change }; } };
  await init({ id: 'auto-accept', menu, storage: await pluginStorage('auto-accept', saved), lcu: {
    rcp: { postInit: (_, fn) => fn({ _screenRoot: screen }) },
    onGameflowPhase(fn) { phase = fn; return () => {}; },
    onEvent(_, fn) { update = fn; return () => {}; },
  } });
  return {
    posts, state, phase, window, events, toggle,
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

test('auto-accept synchronizes panel and lobby in both directions across a restart', async () => {
  const saved = new Map();
  const h = await readyCheckHarness(saved);
  h.phase('Lobby');
  assert.equal(h.toggle.read(), false);
  h.toggle.change(true);
  assert.equal(h.checkbox.input.checked, true);
  h.set(false);
  assert.equal(h.toggle.read(), false);
  h.phase('None');
  h.toggle.change(true);
  h.phase('Lobby');
  assert.equal(h.checkbox.input.checked, true);
  await tick();
  assert.equal((await readyCheckHarness(saved)).toggle.read(), true);
  assert.deepEqual(h.posts, []);
});

test('auto-accept scopes DOM work to the visible lobby and handles button replacement', async () => {
  const h = await readyCheckHarness();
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
  const first = await readyCheckHarness(saved);
  first.phase('Lobby');
  assert.equal(first.checkbox.input.checked, false);
  first.set(true);
  first.phase('ReadyCheck');
  first.button.onclick();
  first.window.dispatchEvent(new Event('pagehide'));

  await tick();
  const second = await readyCheckHarness(saved);
  second.phase('None');
  second.phase('Lobby');
  assert.equal(second.checkbox.input.checked, true);
  second.phase('ReadyCheck');
  await second.advance(4000);
  assert.deepEqual(second.posts, ['accept']);
  second.phase('Lobby');
  second.set(false);
  second.window.dispatchEvent(new Event('pagehide'));

  await tick();
  const third = await readyCheckHarness(saved);
  third.phase('Lobby');
  assert.equal(third.checkbox.input.checked, false);
  third.phase('ReadyCheck');
  await third.advance(4000);
  assert.deepEqual(third.posts, []);
});

test('auto-accept migrates once and the latest toggle survives a fresh UX', async () => {
  const saved = new Map();
  const legacy = new Map([['hexloom.auto-accept.enabled', 'true']]);
  const h = await readyCheckHarness(saved, legacy);
  h.phase('Lobby');
  assert.equal(h.checkbox.input.checked, true);
  await tick();
  const fresh = await readyCheckHarness(saved);
  fresh.phase('Lobby');
  assert.equal(fresh.checkbox.input.checked, true);
  fresh.set(false);
  fresh.set(true);
  fresh.set(false);
  await tick();
  const next = await readyCheckHarness(saved, legacy);
  next.phase('Lobby');
  assert.equal(next.checkbox.input.checked, false);
});

test('auto-accept starts off and submits once, with explicit decline only while pending', async () => {
  const h = await readyCheckHarness();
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
    const h = await readyCheckHarness();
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
    load: async url => url.endsWith('panel.js') ? { default() {} } :
      url.endsWith('lcu.js') ? {} : { default(ctx) { api = ctx.files; } },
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
    fetch: async () => ({ ok: true, json: () => ({ css }) }),
    load: async url => url.endsWith('panel.js') ? { default() {} } : {},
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
  let player, library, native;
  const saved = new Map();
  const init = runInNewContext(source + ')', {
    document: { readyState: 'complete', getElementById: () => player },
    localStorage: { getItem: k => k.endsWith('.native') ? 'frame chat' : 'a.mp4' },
    getPanel: () => ({ default(ctx, lib, options) { library = lib; native = options; } }),
  });
  const wallpaper = {
    clear() { if (player) player.isConnected = false; player = null; },
    set({ url }) {
      this.clear();
      player = Object.assign(new EventTarget(), { url, localName: 'video', isConnected: true, dataset: {} });
    },
  };
  const entries = ['one.txt', 'a.mp4', 'b.WEBM'].map(name => ({ name, url: name }));
  const start = async () => init({ id: 'wallpaper', storage: await pluginStorage('wallpaper', saved),
    files: { list: async () => entries }, lcu: { wallpaper } });
  await start();
  assert.deepEqual([...native], ['frame', 'chat']);
  const first = player;
  first.dispatchEvent(new Event('playing'));
  assert.equal(first.url, 'a.mp4');
  await library.refresh(Promise.resolve(null));
  assert.equal(player, first);
  library.next();
  first.dispatchEvent(new Event('error'));
  player.dispatchEvent(new Event('playing'));
  assert.equal(player.url, 'b.WEBM');
  await tick();
  await start();
  assert.equal(player.url, 'b.WEBM');
  assert.deepEqual([...native], ['frame', 'chat']);
  await assert.rejects(library.refresh(Promise.reject(Error('read error'))));
  assert.equal(player.url, 'b.WEBM');
  player.dispatchEvent(new Event('error'));
  player.dispatchEvent(new Event('error'));
  assert.equal(player, null);
  assert.equal(library.index, -1);
});

test('automatic updates leave active games alone and only signal changed scripts', async () => {
  let phase = 'ChampSelect', updates = 0, reload;
  const fetch = async (url, options) => {
    if (url === '/lol-gameflow/v1/gameflow-phase') return { ok: true, json: async () => phase };
    assert.equal(url, 'https://plugins/__hexloom/actions/registry/auto');
    assert.equal(options.method, 'POST');
    updates++;
    return { ok: true, json: async () => ({ reload: ['demo'], failed: [] }) };
  };
  const { automatic } = runInNewContext(read('../crates/core/src/registry.js').replaceAll('export ', '') + '\n({ automatic })', { fetch });
  await automatic(() => assert.fail('no changes while busy'));
  assert.equal(updates, 0);
  phase = 'Lobby';
  await automatic(ids => { reload = ids; });
  assert.deepEqual(reload, ['demo']);
  assert.equal(updates, 1);
});

test('catalog rows pin the displayed package and cannot install twice or overwrite local files', async () => {
  let rows, calls = 0;
  const element = (tag, textContent) => ({
    tag, textContent, dataset: {}, isConnected: true,
    setAttribute() {}, removeAttribute() {}, append() {},
  });
  const fetch = async url => {
    const command = url.split('/registry/')[1];
    if (command === 'sources') return { ok: true, json: async () => ({ sources: ['official'] }) };
    if (command === 'catalog/official') return { ok: true, json: async () => ({ signed: true, plugins: [
      { id: 'demo.js', state: 'install', sha256: 'expected' },
      { id: 'local', state: 'local' }, { id: 'edited', state: 'modified' },
    ] }) };
    assert.equal(command, 'install/official/demo.js/expected');
    calls++;
    await tick();
    return { ok: true, json: async () => ({ installed: 'demo.js', reload: false }) };
  };
  const { browse } = runInNewContext(read('../crates/core/src/registry.js').replaceAll('export ', '') + '\n({ browse })', { fetch });
  await browse({ element, tr: (_, en) => en, hint() {}, title: {}, note: {}, current: () => true,
    showRows(items) { rows = items; }, updated(ids) { assert.equal(ids.length, 0); } });
  await rows[1].onclick();
  await rows[2].onclick();
  assert.equal(calls, 0);
  await Promise.all([rows[0].onclick(), rows[0].onclick()]);
  assert.equal(calls, 1);
  assert.equal(rows[0].onclick, null);
});
