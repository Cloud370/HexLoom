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
  for (const phase of ['None', 'Lobby', 'ChampSelect', 'Matchmaking', 'ReadyCheck', 'InProgress', 'error', 'click']) {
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
      fetch: async () => ({ ok: phase !== 'error', json: async () => phase }),
    });
    const lcu = { rcp: { postInit: (_, fn) => fn(nav), get: () => party } };
    const client = await boot({ 'quiet-start/preload.js': init }, false, lcu);
    if (phase === 'click') {
      document.closest = () => true;
      document.dispatchEvent(new Event('pointerdown'));
    }
    await nav.showHome();
    await nav.showHome();
    assert.deepEqual(calls.shift(), ['canRunIframeProcesses', false]);
    const expected = phase === 'None' ? ['play'] : ['error','click'].includes(phase) ? ['home'] : [];
    assert.deepEqual(calls, [...expected, 'home'], phase);
    assert.equal(client.errors.length, 0);
  }
});
