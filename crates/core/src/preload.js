(() => {
  if (window.__hexloomLoaded) return;
  window.__hexloomLoaded = true;

  const MANIFEST_URL = 'https://plugins/__hexloom/manifest.json';
  const LCU_BUS_URL = 'https://plugins/__hexloom/lcu.js';
  const JS_INIT_TIMEOUT_MS = 10000;

  // path -> { activeLink, pendingLink, mtime, pendingMtime, gen }
  const cssNodes = new Map();
  const loadedJs = new Set();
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

  async function loadJsList(entries) {
    const lcu = await busReady;
    const TIMED_OUT = Symbol('timeout');
    for (const { path, mtime } of entries) {
      if (loadedJs.has(path)) continue;
      loadedJs.add(path);
      let timer = null;
      try {
        // Bound the complete import + default initializer so top-level await cannot stall other plugins
        const loadAndInit = (async () => {
          const mod = await import(encodePluginUrl(path, mtime));
          if (typeof mod.default === 'function') {
            await mod.default({ lcu });
          }
          return true;
        })();
        const timeout = new Promise((resolve) => {
          timer = setTimeout(() => resolve(TIMED_OUT), JS_INIT_TIMEOUT_MS);
        });
        const outcome = await Promise.race([loadAndInit, timeout]);
        if (outcome === TIMED_OUT) {
          console.warn(
            '%c HexLoom ',
            'background:#78350f;color:#fde68a;font-weight:bold',
            `JS timed out after ${JS_INIT_TIMEOUT_MS}ms (continuing): ${path}`
          );
          // Prevent unhandled rejection if the timed-out module rejects later
          loadAndInit.catch((err) => {
            console.error('%c HexLoom ', 'background:#7f1d1d;color:#fecaca;font-weight:bold', `JS failed late: ${path}`, err);
          });
        } else {
          console.info('%c HexLoom ', 'background:#0f172a;color:#a78bfa;font-weight:bold', `JS loaded: ${path}`);
        }
      } catch (err) {
        console.error('%c HexLoom ', 'background:#7f1d1d;color:#fecaca;font-weight:bold', `JS failed: ${path}`, err);
      } finally {
        if (timer !== null) clearTimeout(timer);
      }
    }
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
        const js = manifest.js || [];
        // Start each opt-in module independently. A pending hook must not delay
        // another plugin's registration or the DOM-ready phase.
        const regular = [];
        for (const entry of js) {
          if (entry.path.endsWith('/preload.js')) void loadJsList([entry]);
          else regular.push(entry);
        }
        domReady.then(() => loadJsList(regular));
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
