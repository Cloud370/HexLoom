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

test('quiet-start handles idle, lobby, non-idle, failure and user navigation', async () => {
  const source = read('../recipes/quiet-start/preload.js').replace('export default function', '(function');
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
    const client = await boot({ 'quiet-start/preload.js': init }, false, lcu);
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

function quickLoad(globals) {
  const source = read('../recipes/quick-load/preload.js').replace('export default function', '(function');
  const callbacks = {};
  const rcp = { postInit(name, fn) { callbacks[name] = fn; }, get: globals.get };
  const init = runInNewContext(source + ')', globals);
  init({ id: 'quick-load', lcu: { rcp } });
  return callbacks;
}

test('quick-load warms only installed modules without holding up RCP', async () => {
  const calls = [];
  const callbacks = quickLoad({ document: {
    querySelector: selector => selector.includes('lol-champ-select'),
  } });
  const libs = { getDataBinding: async id => base => ({
    get(path) { calls.push([id, base + path]); return new Promise(() => {}); },
  }) };
  assert.equal(callbacks['rcp-fe-common-libs'](libs), undefined);
  await tick();
  assert.deepEqual(calls, [['quick-load', '/fe/lol-champ-select/trans.json']]);
});

test('quick-load waits for visible teammates and a hit-testable control, then cleans up', () => {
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
    const callbacks = quickLoad({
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
