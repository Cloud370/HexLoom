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

export default function ({ lcu, hook }) {
  const rcp = lcu?.rcp;
  if (!rcp || !hook) return;
  rcp.postInit('rcp-fe-lol-navigation', nav => {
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
    rcp.postInit('rcp-fe-lol-parties', () => {
      if (!signal.aborted && rcp.get('rcp-fe-lol-lock-and-load')?.isLocked) void prepare();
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
    deferHome(hub, signal).catch(error => console.warn('[quiet-start]', error));
  });
}
