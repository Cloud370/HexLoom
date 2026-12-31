(() => {
  if (window.__hexloomLoaded) return;
  window.__hexloomLoaded = true;

  const MANIFEST_URL = 'https://plugins/__hexloom/manifest.json';
  const LCU_BUS_URL = 'https://plugins/__hexloom/lcu.js';
  const JS_INIT_TIMEOUT_MS = 10000;

  // path -> { activeLink, pendingLink, mtime, pendingMtime }
  const cssNodes = new Map();
  const hooks = new WeakMap();
  let initialJsTriggered = false;
  let manifestSyncInFlight = false;
  let inGamePaused = false;
  const domReady = document.readyState === 'loading'
    ? new Promise(resolve => document.addEventListener('DOMContentLoaded', resolve, { once: true }))
    : Promise.resolve();

  const busReady = import(LCU_BUS_URL)
    .then((m) => {
      const bus = m?.default ?? m;
      // Pause hot-reload polling while actively in a 3D game match
      if (bus?.onGameflowPhase) {
        bus.onGameflowPhase((phase) => {
          inGamePaused = phase === 'InProgress' || phase === 'Reconnect' || phase === 'GameStart';
        });
      }
      return bus;
    })
    .catch((err) => {
      console.warn('[HexLoom] Failed to preload shared lcu.js bus:', err);
      return null;
    });

  function encodePluginUrl(relPath, mtime) {
    const encoded = relPath
      .split('/')
      .map((seg) => encodeURIComponent(seg))
      .join('/');
    return `https://plugins/${encoded}?t=${mtime}`;
  }

  function ensureHead() {
    return document.head || document.documentElement;
  }

  function stylesheet(path, href) {
    const link = document.createElement('link');
    link.rel = 'stylesheet';
    link.dataset.hexloomCss = path;
    link.dataset.hl = path;
    link.href = href;
    return link;
  }

  function applyCssList(entries) {
    const wanted = new Set(entries.map(e => e.path));
    for (const [path, entry] of cssNodes) {
      // The client sometimes reconstructs <head> before a load event. Keep one
      // usable copy until its replacement loads. Stale callbacks check identity.
      if ((entry.activeLink && !entry.activeLink.isConnected) ||
          (entry.pendingLink && !entry.pendingLink.isConnected) || !wanted.has(path)) {
        const copies = [...document.querySelectorAll('link[data-hexloom-css="' + CSS.escape(path) + '"]')];
        const current = wanted.has(path) && copies.find(link => link.sheet &&
          link.href === (entry.pendingLink || entry.activeLink)?.href);
        const keep = current || (wanted.has(path) && copies.find(link => link.sheet));
        for (const link of copies) if (link !== keep) link.remove();
        if (!keep) cssNodes.delete(path);
        else {
          entry.mtime = keep.href === entry.pendingLink?.href ? entry.pendingMtime : entry.mtime;
          entry.activeLink = keep;
          entry.pendingLink = null;
          entry.pendingMtime = null;
        }
      }
    }
    for (const { path, mtime } of entries) {
      const entry = cssNodes.get(path) || {};
      if (entry.pendingMtime === mtime) continue;
      entry.pendingLink?.remove();
      entry.pendingLink = entry.pendingMtime = null;
      if (entry.mtime === mtime) continue;
      const link = stylesheet(path, encodePluginUrl(path, mtime));
      cssNodes.set(path, entry);
      entry.pendingLink = link;
      entry.pendingMtime = mtime;
      link.onload = link.onerror = event => {
        if (cssNodes.get(path) !== entry || entry.pendingLink !== link || !link.isConnected) return;
        entry.pendingLink = entry.pendingMtime = null;
        if (event.type === 'error') {
          link.remove();
          console.warn('[HexLoom] CSS load failed:', path);
          return;
        }
        entry.activeLink?.remove();
        entry.activeLink = link;
        entry.mtime = mtime;
      };
      if (entry.activeLink) entry.activeLink.after(link);
      else ensureHead().appendChild(link);
    }
  }

  // One dispatcher per target method. A snapshot lets a one-shot hook remove
  // itself without changing the rest of the current call.
  function hook(id, target, key, handler) {
    if (typeof handler !== 'function' || typeof target?.[key] !== 'function') {
      throw new TypeError('Expected a method and a hook function');
    }
    let methods = hooks.get(target);
    if (!methods) {
      methods = new Map();
      hooks.set(target, methods);
    }
    let chain = methods.get(key);
    if (!chain) {
      const original = target[key];
      const own = Object.getOwnPropertyDescriptor(target, key);
      if (own && !own.writable) throw new TypeError('Method is not writable');
      const steps = [];
      function dispatch(...args) {
        const snapshot = steps.slice();
        const invoke = (i, values) => {
          if (i === snapshot.length) return Reflect.apply(original, this, values);
          const step = snapshot[i];
          let forwarded = false;
          const next = (...rest) => {
            if (forwarded) throw new Error('next() already called');
            forwarded = true;
            return invoke(i + 1, rest);
          };
          const failed = error => {
            if (forwarded) throw error;
            console.error('[HexLoom] Hook failed', step.id, key, error);
            return next(...values);
          };
          try {
            const result = step.handler.call(this, next, ...values);
            return typeof result?.then === 'function' ? Promise.resolve(result).catch(failed) : result;
          } catch (error) {
            return failed(error);
          }
        };
        return invoke(0, args);
      }
      Object.defineProperty(target, key, own ? { value: dispatch } :
        { value: dispatch, writable: true, configurable: true });
      chain = { steps, dispatch, own };
      methods.set(key, chain);
    }
    if (target[key] !== chain.dispatch) throw new Error('Method replaced outside HexLoom');
    const step = { id, handler };
    chain.steps.push(step);
    chain.steps.sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
    return () => {
      const i = chain.steps.indexOf(step);
      if (i < 0) return;
      chain.steps.splice(i, 1);
      if (chain.steps.length) return;
      methods.delete(key);
      if (target[key] !== chain.dispatch) return;
      if (chain.own) Object.defineProperty(target, key, chain.own);
      else delete target[key];
    };
  }

  async function runEntry({ path, mtime }, context) {
    let timer;
    let expired = false;
    try {
      const mod = import(encodePluginUrl(path, mtime)).then(m => {
        if (!expired && typeof m.default === 'function') return m.default(context);
      });
      const timeout = new Promise((_, reject) => {
        timer = setTimeout(() => {
          expired = true;
          reject(new Error('Initialization timed out after ' + JS_INIT_TIMEOUT_MS + 'ms'));
        }, JS_INIT_TIMEOUT_MS);
      });
      await Promise.race([mod, timeout]);
      console.info('[HexLoom] JS loaded:', path);
      return true;
    } catch (error) {
      console.error('[HexLoom] JS failed:', path, error);
      return false;
    } finally {
      clearTimeout(timer);
    }
  }

  function projectFiles(id) {
    const base = 'https://plugins/__hexloom/files/' + encodeURIComponent(id) + '/';
    async function list() {
      const res = await fetch(base, { cache: 'no-store' });
      if (!res.ok) throw Error('Cannot list files: ' + res.status);
      return (await res.json()).map(name => ({ name, url: base + encodeURIComponent(name) }));
    }
    async function choose() {
      const res = await fetch(base, { method: 'POST' });
      if (res.status === 204) return null;
      if (!res.ok) throw Error('Cannot choose folder: ' + res.status);
      return list();
    }
    return Object.freeze({ list, choose });
  }

  // One small installation-settings document per project. Load only on first use.
  function projectStorage(id) {
    const url = '/data-store/v1/install-settings/hexloom-' + encodeURIComponent(id);
    let data, tail = Promise.resolve();
    function access(key, run) {
      const result = tail.then(async () => {
        if (typeof key !== 'string' || !key) throw TypeError('Expected a nonempty settings key');
        if (!data) {
          const res = await fetch(url, { cache: 'no-store' });
          if (!res.ok) throw Error('Cannot read settings: ' + res.status);
          const saved = res.status === 204 ? {} : await res.json();
          if (!saved || typeof saved !== 'object' || Array.isArray(saved)) throw Error('Invalid settings');
          data = saved;
        }
        return run();
      });
      // A failed operation rejects its caller without blocking later operations.
      tail = result.catch(() => {});
      return result;
    }
    function get(key, fallback) {
      return access(key, () => Object.hasOwn(data, key) ? structuredClone(data[key]) : fallback);
    }
    async function set(key, value) {
      const json = JSON.stringify(value);
      if (json === undefined) throw TypeError('Expected a JSON value');
      return access(key, async () => {
        const next = { ...data, [key]: JSON.parse(json) };
        const res = await fetch(url, {
          method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(next),
        });
        if (!res.ok) throw Error('Cannot save settings: ' + res.status);
        data = next;
      });
    }
    return Object.freeze({ get, set });
  }

  const menuItems = new Map();
  let refreshMenu;
  function projectMenu(id, items = menuItems) {
    function register(kind, label, run, checked) {
      if (typeof label !== 'string' || !label.trim() || typeof run !== 'function') {
        throw TypeError('Expected a menu label and a function');
      }
      const item = { kind, label: label.trim(), run, checked };
      items.set(id, item);
      refreshMenu?.();
      return () => {
        if (items.get(id) !== item) return;
        items.delete(id);
        refreshMenu?.();
      };
    }
    const panel = (label, open) => register('panel', label, open);
    return Object.freeze(Object.assign(panel, {
      panel,
      action: (label, run) => register('action', label, run),
      toggle(label, checked, onChange) {
        if (typeof checked !== 'boolean' && typeof checked !== 'function') {
          throw TypeError('Expected a boolean or a function returning a boolean');
        }
        return register('toggle', label, onChange, checked);
      },
    }));
  }

  async function startProject({ id, preload, main }) {
    const context = Object.freeze({
      id, lcu: await busReady, hook: hook.bind(null, id),
      files: projectFiles(id), storage: projectStorage(id), menu: projectMenu(id),
    });
    if (preload && !(await runEntry(preload, context))) return;
    if (main) {
      await domReady;
      await runEntry(main, context);
    }
  }

  function startProjects(entries) {
    const projects = new Map();
    for (const entry of entries) {
      const [id, file] = entry.path.split('/');
      if (!projects.has(id)) projects.set(id, { id });
      projects.get(id)[file === 'preload.js' ? 'preload' : 'main'] = entry;
    }
    for (const project of projects.values()) void startProject(project);
  }

  // Only the welcome card depends on League navigation. The panel watches for its own DOM anchor.
  async function startUi({ hotkeys = true, js = [], autoUpdate }) {
    const storage = projectStorage('__hexloom');
    import('https://plugins/__hexloom/panel.js')
      .then(({ default: mount }) => mount({ storage, menuItems, projectMenu, hotkeys, js, autoUpdate }))
      .then(refresh => { refreshMenu = refresh; })
      .catch(error => console.warn('[HexLoom] Panel unavailable', error));
    const lcu = await busReady;
    if (!lcu?.rcp) return;
    await lcu.rcp.whenReady('rcp-fe-lol-navigation');
    if (await storage.get('welcomed', false)) return;
    const { default: welcome } = await import('https://plugins/__hexloom/welcome.js');
    welcome({ lcu, storage });
  }

  async function syncManifest(force = false) {
    if (manifestSyncInFlight) return null;
    if (!force && (document.hidden || inGamePaused)) return null;
    manifestSyncInFlight = true;
    try {
      const res = await fetch(MANIFEST_URL, { cache: 'no-store' });
      if (!res.ok) return null;
      const manifest = await res.json();
      if (manifest.safeMode) {
        if (!initialJsTriggered) {
          initialJsTriggered = true;
          console.warn(
            '%c HexLoom ',
            'background:#78350f;color:#fde68a;font-weight:bold',
            'SAFE MODE active (Shift held): user plugins skipped. F12 & CDP remain available.'
          );
        }
        return manifest;
      }
      const css = manifest.css || [];
      if (!initialJsTriggered) {
        initialJsTriggered = true;
        startProjects(manifest.js || []);
        domReady.then(() => startUi(manifest)).catch(error => console.warn('[HexLoom] Welcome skipped', error));
      }
      if (css.length && !ensureHead()) {
        await new Promise(resolve => {
          const observer = new MutationObserver(() => {
            if (ensureHead()) {
              observer.disconnect();
              resolve();
            }
          });
          observer.observe(document, { childList: true });
        });
      }
      applyCssList(css);
      return manifest;
    } catch {
      return null;
    } finally {
      manifestSyncInFlight = false;
    }
  }

  window.HexLoom = Object.freeze({
    version: '__HEXLOOM_VERSION__',
    reloadCss: () => syncManifest(true),
    manifest: () => fetch(MANIFEST_URL, { cache: 'no-store' }).then((r) => r.json()),
    lcu: () => busReady,
  });

  void syncManifest(true);
  domReady.then(() => setInterval(() => syncManifest(false), 1000));
})();
