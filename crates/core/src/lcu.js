// HexLoom Open Shared Bus (https://plugins/__hexloom/lcu.js)
// Single source of truth for RCP hooks, WAMP WebSocket events, Shadow DOM CSS, and Wallpaper.

const BUS_KEY = '__hexloomLcuBus';
const RCP_CALLBACK_TIMEOUT_MS = 3000;

function createBus() {
  // --------------------------------------------------------------------------
  // 1. Unique RCP announce hook (error-isolated + bounded wait)
  // --------------------------------------------------------------------------
  const PREF = 'riotPlugin.announce:';
  const pluginRegistry = new Map(); // name -> { impl, state }
  const callbacks = new Map();      // name -> { before: [], after: [] }

  const origDispatchEvent = document.dispatchEvent;
  Object.defineProperty(document, 'dispatchEvent', {
    value: function dispatchEventWrap(event) {
      if (event && typeof event.type === 'string' && event.type.startsWith(PREF)) {
        const name = event.type.slice(PREF.length);
        const origReg = event.registrationHandler;
        if (typeof origReg === 'function') {
          Object.defineProperty(event, 'registrationHandler', {
            value: function (registrar) {
              return origReg.call(this, async function (provider) {
                const container = { impl: null, state: 'preInit' };
                pluginRegistry.set(name, container);
                const beforeP = runCbs('before', name, provider);
                if (beforeP) await beforeP;
                container.state = 'init';
                const api = (container.impl = await registrar(provider));
                container.state = 'postInit';
                const afterP = runCbs('after', name, api);
                if (afterP) await afterP;
                container.state = 'fulfilled';
                return api;
              });
            },
          });
        }
      }
      return origDispatchEvent.call(this, event);
    },
  });

  function runCbs(kind, name, arg) {
    const entry = callbacks.get(name);
    if (!entry || !entry[kind]?.length) return null;
    return (async () => {
      while (entry[kind].length > 0) {
        const batch = entry[kind].splice(0);
        const tasks = batch.map((fn) =>
          Promise.resolve()
            .then(() => fn(arg))
            .catch((err) => {
              console.error(`[HexLoom/rcp] ${kind}(${name}) callback error:`, err);
            })
        );
        await Promise.race([
          Promise.allSettled(tasks),
          new Promise((resolve) => setTimeout(resolve, RCP_CALLBACK_TIMEOUT_MS)),
        ]);
      }
    })();
  }

  function addCb(kind, name, fn) {
    let entry = callbacks.get(name);
    if (!entry) {
      entry = { before: [], after: [] };
      callbacks.set(name, entry);
    }
    entry[kind].push(fn);
  }

  const rcp = {
    preInit(name, fn) {
      if (typeof fn !== 'function') return false;
      const p = pluginRegistry.get(name);
      if (p && p.state !== 'preInit') return false;
      addCb('before', name, fn);
      return true;
    },
    postInit(name, fn) {
      if (typeof fn !== 'function') return false;
      const p = pluginRegistry.get(name);
      if (p && p.state === 'fulfilled') {
        queueMicrotask(() => {
          try { fn(p.impl); } catch (e) { console.error('[HexLoom/rcp]', e); }
        });
        return true;
      }
      addCb('after', name, fn);
      return true;
    },
    whenReady(name) {
      return new Promise((resolve) => this.postInit(name, resolve));
    },
    get(name) {
      const key = name.startsWith('rcp-') ? name : `rcp-${name}`;
      return pluginRegistry.get(key)?.impl ?? null;
    },
  };

  // --------------------------------------------------------------------------
  // 2. Shared WAMP WebSocket Event Bus with auto-reconnect & resubscribe
  // --------------------------------------------------------------------------
  let ws = null;
  let wsEndpoint = null;
  let reconnectTimer = null;
  let unloading = false;
  const listeners = new Map(); // topic -> Set<fn>

  window.addEventListener('beforeunload', () => {
    unloading = true;
    if (reconnectTimer) clearTimeout(reconnectTimer);
    try { ws?.close(); } catch {}
  }, { once: true });

  function toTopic(uri) {
    if (uri === '*' || uri === 'all') return 'OnJsonApiEvent';
    if (uri.startsWith('OnJsonApiEvent')) return uri;
    return 'OnJsonApiEvent_' + uri.replace(/^\/+|\/+$/g, '').toLowerCase().replace(/\//g, '_');
  }

  function ensureSocket(endpoint) {
    if (unloading) return;
    if (endpoint) wsEndpoint = endpoint;
    if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) return;

    const target = wsEndpoint || `${location.protocol === 'https:' ? 'wss:' : 'ws:'}//${location.host}/`;
    try {
      const sock = new WebSocket(target, 'wamp');
      ws = sock;
      sock.addEventListener('open', () => {
        // Reconstruct subscriptions strictly from currently active listeners
        for (const topic of listeners.keys()) {
          try { sock.send(JSON.stringify([5, topic])); } catch {}
        }
      });
      sock.addEventListener('message', (ev) => {
        try {
          const [msgType, topic, payload] = JSON.parse(ev.data);
          if (msgType !== 8) return;
          const set = listeners.get(topic);
          if (set) {
            for (const fn of [...set]) {
              queueMicrotask(() => {
                try { fn(payload); } catch (e) { console.error('[HexLoom/lcu]', e); }
              });
            }
          }
        } catch {}
      });
      sock.addEventListener('close', () => {
        if (ws === sock) ws = null;
        if (!unloading && listeners.size > 0 && !reconnectTimer) {
          reconnectTimer = setTimeout(() => {
            reconnectTimer = null;
            ensureSocket();
          }, 2000);
        }
      });
    } catch (e) {
      console.warn('[HexLoom/lcu] WebSocket init skipped:', e);
    }
  }

  rcp.preInit('rcp-fe-common-libs', (provider) => {
    const ep = provider?.context?.socket?._endpoint;
    if (ep) ensureSocket(ep);
  });

  function onEvent(uriOrTopic, fn) {
    if (typeof fn !== 'function') return () => {};
    const topic = toTopic(uriOrTopic);
    let set = listeners.get(topic);
    const isNewTopic = !set;
    if (!set) {
      set = new Set();
      listeners.set(topic, set);
    }
    set.add(fn);

    ensureSocket();
    if (isNewTopic && ws?.readyState === WebSocket.OPEN) {
      try { ws.send(JSON.stringify([5, topic])); } catch {}
    }

    let active = true;
    return () => {
      if (!active) return;
      active = false;
      const cur = listeners.get(topic);
      if (cur !== set) return;
      set.delete(fn);
      if (set.size === 0) {
        listeners.delete(topic);
        if (ws?.readyState === WebSocket.OPEN) {
          try { ws.send(JSON.stringify([6, topic])); } catch {}
        }
      }
    };
  }

  let gameflowSeq = 0;

  function onGameflowPhase(fn) {
    if (typeof fn !== 'function') return () => {};
    let active = true;
    const startSeq = gameflowSeq;
    const unsubEvent = onEvent('/lol-gameflow/v1/gameflow-phase', (ev) => {
      if (!active) return;
      if (typeof ev?.data === 'string') {
        gameflowSeq += 1;
        fn(ev.data);
      }
    });
    fetch('/lol-gameflow/v1/gameflow-phase')
      .then((r) => (r.ok ? r.json() : null))
      .then((phase) => {
        if (active && gameflowSeq === startSeq && typeof phase === 'string') {
          fn(phase);
        }
      })
      .catch(() => {});
    return () => {
      if (!active) return;
      active = false;
      unsubEvent();
    };
  }

  // --------------------------------------------------------------------------
  // 3. Unique Shadow DOM CSS Registry (Constructable Stylesheets)
  // --------------------------------------------------------------------------
  const shadowSheets = new Map();
  const trackedRoots = new Set();
  const seenRoots = new WeakSet();

  function trackRoot(root) {
    if (!root || seenRoots.has(root)) return;
    seenRoots.add(root);
    trackedRoots.add(new WeakRef(root));
  }

  function applySheetsToRoot(root) {
    if (!root || !('adoptedStyleSheets' in root)) return;
    const managed = [...shadowSheets.values()];
    const existing = [...root.adoptedStyleSheets].filter((s) => !s.__hexloomManaged);
    root.adoptedStyleSheets = [...existing, ...managed];
  }

  function syncAllShadowRoots() {
    for (const ref of trackedRoots) {
      const root = ref.deref();
      if (!root) {
        trackedRoots.delete(ref);
      } else {
        applySheetsToRoot(root);
      }
    }
  }

  const origAttachShadow = Element.prototype.attachShadow;
  Element.prototype.attachShadow = function (init) {
    const root = origAttachShadow.call(this, init);
    trackRoot(root);
    if (shadowSheets.size > 0) applySheetsToRoot(root);
    return root;
  };

  function collectExistingShadowRoots(node = document) {
    try {
      for (const el of node.querySelectorAll('*')) {
        if (el.shadowRoot) {
          trackRoot(el.shadowRoot);
        }
      }
    } catch {}
  }

  const shadowCss = {
    set(id, cssText) {
      let sheet = shadowSheets.get(id);
      if (!sheet) {
        sheet = new CSSStyleSheet();
        sheet.__hexloomManaged = true;
        shadowSheets.set(id, sheet);
      }
      sheet.replaceSync(cssText);
      collectExistingShadowRoots();
      syncAllShadowRoots();
    },
    remove(id) {
      if (shadowSheets.delete(id)) {
        syncAllShadowRoots();
      }
    },
  };

  // --------------------------------------------------------------------------
  // 4. Shared Live Wallpaper Layer (auto-pauses in-game for 0 FPS impact)
  // --------------------------------------------------------------------------
  let bgEl = null;
  let unsubPhase = null;

  const wallpaper = {
    set({ url, opacity = 1, blur = 0, dimInChampSelect = 0.35, pauseInGame = true } = {}) {
      this.clear();
      if (!url) return;

      const isVideo = /\.(mp4|webm|ogg)(\?.*)?$/i.test(url);
      const el = document.createElement(isVideo ? 'video' : 'img');
      el.id = 'hexloom-wallpaper';
      el.dataset.hlManaged = 'wallpaper';
      el.src = url;
      if (isVideo) {
        el.autoplay = true;
        el.loop = true;
        el.muted = true;
        el.playsInline = true;
      }
      Object.assign(el.style, {
        position: 'fixed',
        inset: '0',
        width: '100vw',
        height: '100vh',
        objectFit: 'cover',
        zIndex: '-1',
        pointerEvents: 'none',
        opacity: String(opacity),
        filter: blur > 0 ? `blur(${blur}px)` : 'none',
        transition: 'opacity 0.35s ease, filter 0.35s ease',
      });
      document.body.prepend(el);
      bgEl = el;

      if (isVideo || dimInChampSelect < 1) {
        unsubPhase = onGameflowPhase((phase) => {
          if (!bgEl) return;
          const inGame = phase === 'InProgress' || phase === 'Reconnect' || phase === 'GameStart';
          const inSelect = phase === 'ChampSelect';
          if (isVideo && pauseInGame) {
            if (inGame) bgEl.pause();
            else bgEl.play().catch(() => {});
          }
          bgEl.style.opacity = String(inSelect ? Math.min(opacity, dimInChampSelect) : opacity);
        });
      }
    },
    clear() {
      if (unsubPhase) { unsubPhase(); unsubPhase = null; }
      // The client may recreate the initial DOM. Dispose its copy as well.
      const players = new Set(document.querySelectorAll('#hexloom-wallpaper[data-hl-managed="wallpaper"]'));
      if (bgEl) players.add(bgEl);
      bgEl = null;
      for (const player of players) {
        player.pause?.();
        player.remove();
        player.removeAttribute('src');
        player.load?.();
      }
    },
  };

  return Object.freeze({ rcp, onEvent, onGameflowPhase, shadowCss, wallpaper });
}

const bus = window[BUS_KEY] || (window[BUS_KEY] = createBus());
export const { rcp, onEvent, onGameflowPhase, shadowCss, wallpaper } = bus;
export default bus;
