// @name 快速启动
// @description 空闲时打开模式选择，有房间时保留房间。
// @version 1.0.0
// @author Cloud370
// Tested on CN 16.24. Uses private LCU interfaces. Leave the original routing
// alone if the expected APIs are missing. Never create, join or leave a lobby.
const wait = () => new Promise(resolve => setTimeout(resolve, 60));

async function deferHome(hub, signal) {
  // The hub's native "show" handler re-enables the iframe on first visit.
  for (let i = 0; i < 160 && !signal.aborted && !hub._isVisible; i++) {
    const container = hub._appInstance?.__container__;
    if (container) {
      const ctrl = container.lookup('controller:hub');
      if (ctrl?.get?.('canRunIframeProcesses') === true) {
        ctrl.set('canRunIframeProcesses', false);
      }
      return;
    }
    await wait();
  }
}

async function openWhenIdle(rcp, nav, signal) {
  // Resolve gameflow in parallel with the client populating its queue list.
  const state = fetch('/lol-gameflow/v1/gameflow-phase', { signal })
    .then(res => res.ok ? res.json() : null)
    .catch(() => null);
  for (let i = 0; i < 120 && !signal.aborted; i++) {
    const party = rcp.get('rcp-fe-lol-parties');
    const phase = nav._gameflowData?.phase;
    // The client restores existing rooms and owns every non-idle flow.
    if (party?._currentParty || (phase && phase !== 'None')) return true;
    if (party?._currentPlayer && party._queues?.get('orderedQueueIds')?.length) {
      const current = await state;
      if (!current) return false;
      const latest = nav._gameflowData?.phase;
      if (!signal.aborted && current === 'None' && (!latest || latest === 'None') && !party._currentParty) {
        party._playButtonClicked(); // Native last queue selection and eligibility checks.
      }
      return true;
    }
    await wait();
  }
  return false;
}

function setupNavigation(nav, rcp, hook) {
  const hub = nav.activityCenter?._activityCenterApi;
  if (!hub || hub._isVisible || typeof nav.showHome !== 'function') return;
  const controller = new AbortController();
  const { signal } = controller;
  // Prepare the picker under the existing splash. The initial Home request
  // and the parties callback share one attempt, regardless of their order.
  let opening;
  function prepare() {
    return opening ??= openWhenIdle(rcp, nav, signal).catch(() => false);
  }
  const remove = hook(nav, 'showHome', async (next, ...args) => {
    remove();
    if (!(await prepare()) && !signal.aborted) return next(...args);
  });
  function stop() {
    remove();
    controller.abort();
  }
  function onNavigation(event) {
    if (event.target.closest?.('.main-navigation-menu-item, .play-button-component')) stop();
  }
  document.addEventListener('pointerdown', onNavigation, { capture: true, signal });
  document.addEventListener('keydown', onNavigation, { capture: true, signal });
  setTimeout(stop, 30000);
  // Do not block navigation initialization while the Ember app is mounting.
  deferHome(hub, signal).catch(error => console.warn('[quick-start]', error));
  return prepare;
}

async function warmTranslations(libs, id) {
  if (typeof libs?.getDataBinding !== 'function') return;
  const binding = await libs.getDataBinding(id);
  const assets = binding('/fe');
  await Promise.all(['lol-champ-select', 'lol-highlights'].map(name => {
    if (document.querySelector(`script[src^="/fe/${name}/rcp-fe-${name}.js"]`)) {
      return assets.get(`/${name}/trans.json`);
    }
  }));
}

function readyControl(root, party, phase) {
  // Navigation can have no session at all while idle on the CN client.
  if ((!phase || phase === 'None') && !party._currentParty && party._currentPlayer) {
    return root.querySelector('.game-type-card[data-map-id]');
  }
  if (phase !== 'Lobby') return;
  const count = party._currentParty?.members?.length;
  if (!count || !root.querySelector('.lobby-banner.local')) return;
  const names = root.querySelectorAll('.lobby-banner .player-name__game-name');
  if (names.length !== count || ![...names].every(n =>
    n.textContent.trim() && n.offsetWidth && getComputedStyle(n).visibility === 'visible'
  )) return;
  return root.querySelector('.find-match-button');
}

function reveal({ rcp, onEvent }, party, id) {
  const lock = rcp.get('fe-lol-lock-and-load');
  const nav = rcp.get('fe-lol-navigation');
  const root = party?._screenRoot?.getElement?.();
  if (!lock?.isLocked || !root || !nav) return;

  // Keep the native logo until the destination exists. The marker belongs
  // only to this plugin. Never remove client nodes or resolve an LCU lock.
  const marker = document.createElement('meta');
  marker.dataset.hl = id;
  document.head.append(marker);
  const timeout = setTimeout(() => marker.remove(), 3500);
  function check() {
    if (!marker.isConnected) return;
    const phase = nav._gameflowData?.phase;
    if (phase && phase !== 'None' && phase !== 'Lobby') {
      clearTimeout(timeout);
      marker.remove();
      return;
    }
    const control = readyControl(root, party, phase);
    if (control?.offsetWidth && +getComputedStyle(root).opacity > .8) {
      marker.dataset.ready = '';
      const rect = control.getBoundingClientRect();
      const hit = document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2);
      if (control.contains(hit)) {
        clearTimeout(timeout);
        // LCU may mount a second splash during the same startup.
        const finish = () => {
          marker.remove();
          unsubscribe?.();
          clearTimeout(timer);
        };
        const timer = setTimeout(finish, 2400);
        const unsubscribe = onEvent?.('/lol-gameflow/v1/gameflow-phase', event => {
          if (event.data !== (phase || 'None')) finish();
        });
        return;
      }
      delete marker.dataset.ready;
    }
    requestAnimationFrame(check);
  }
  requestAnimationFrame(check);
}

export default function ({ id, lcu, hook }) {
  const rcp = lcu?.rcp;
  if (!rcp?.postInit) return;
  rcp.postInit('rcp-fe-common-libs', libs => {
    warmTranslations(libs, id).catch(error => console.warn('[quick-start]', error));
  });
  let prepare;
  rcp.postInit('rcp-fe-lol-navigation', nav => {
    if (hook) prepare = setupNavigation(nav, rcp, hook);
  });
  rcp.postInit('rcp-fe-lol-parties', party => {
    if (rcp.get('fe-lol-lock-and-load')?.isLocked) void prepare?.();
    reveal(lcu, party, id);
  });
}
