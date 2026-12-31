(() => {
  if (window.__hexloomLoaded) return;
  window.__hexloomLoaded = true;

  const MANIFEST_URL = 'https://plugins/__hexloom/manifest.json';
  const LCU_BUS_URL = 'https://plugins/__hexloom/lcu.js';
  const JS_INIT_TIMEOUT_MS = 10000;

  // path -> { activeLink, pendingLink, mtime, pendingMtime, gen }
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
    const activePaths = new Set();
    for (const { path, mtime } of entries) {
      activePaths.add(path);
      const entry = cssNodes.get(path);
      const href = encodePluginUrl(path, mtime);

      if (!entry) {
        const link = stylesheet(path, href);
        const record = {
          activeLink: null,
          pendingLink: link,
          mtime: -1,
          pendingMtime: mtime,
          gen: 1,
        };
        cssNodes.set(path, record);
        link.onload = () => {
          const cur = cssNodes.get(path);
          if (!cur || cur.gen !== 1) {
            link.remove();
            return;
          }
          cur.activeLink = link;
          cur.pendingLink = null;
          cur.mtime = mtime;
          cur.pendingMtime = null;
          console.info('%c HexLoom ', 'background:#0f172a;color:#38bdf8;font-weight:bold', `CSS loaded: ${path}`);
        };
        link.onerror = () => {
          const cur = cssNodes.get(path);
          link.remove();
          if (cur && cur.gen === 1) {
            cur.pendingLink = null;
            cur.pendingMtime = null;
          }
        };
        ensureHead().appendChild(link);
      } else if (entry.mtime !== mtime && entry.pendingMtime !== mtime) {
        // Cancel any earlier in-flight replacement so out-of-order loads cannot orphan links
        if (entry.pendingLink) {
          entry.pendingLink.remove();
          entry.pendingLink = null;
        }
        const gen = ++entry.gen;
        entry.pendingMtime = mtime;

        const next = stylesheet(path, href);
        entry.pendingLink = next;

        next.onload = () => {
          const cur = cssNodes.get(path);
          if (!cur || cur.gen !== gen) {
            next.remove();
            return;
          }
          if (cur.activeLink && cur.activeLink !== next) {
            cur.activeLink.remove();
          }
          cur.activeLink = next;
          cur.pendingLink = null;
          cur.mtime = mtime;
          cur.pendingMtime = null;
          console.info('%c HexLoom ', 'background:#0f172a;color:#34d399;font-weight:bold', `CSS hot-reloaded: ${path}`);
        };
        next.onerror = () => {
          const cur = cssNodes.get(path);
          next.remove();
          if (cur && cur.gen === gen) {
            cur.pendingLink = null;
            cur.pendingMtime = null;
          }
          console.warn('[HexLoom] CSS reload failed, keeping previous stylesheet:', path);
        };

        if (entry.activeLink && entry.activeLink.parentNode) {
          entry.activeLink.after(next);
        } else {
          ensureHead().appendChild(next);
        }
      }
    }

    for (const [path, entry] of cssNodes.entries()) {
      if (!activePaths.has(path)) {
        entry.gen += 1;
        if (entry.pendingLink) entry.pendingLink.remove();
        if (entry.activeLink) entry.activeLink.remove();
        cssNodes.delete(path);
        console.info('%c HexLoom ', 'background:#0f172a;color:#fbbf24;font-weight:bold', `CSS removed: ${path}`);
      }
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

  async function startProject({ id, preload, main }) {
    const context = Object.freeze({ id, lcu: await busReady, hook: hook.bind(null, id) });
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
