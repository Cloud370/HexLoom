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

async function openWhenIdle(rcp, nav, signal, fallback) {
  for (let i = 0; i < 120 && !signal.aborted; i++) {
    const party = rcp.get('rcp-fe-lol-parties');
    const phase = nav._gameflowData?.phase;
    // The client restores existing rooms and owns every non-idle flow.
    if (party?._currentParty || (phase && phase !== 'None')) return;
    if (party?._currentPlayer && party._queues?.get('orderedQueueIds')?.length) {
      const res = await fetch('/lol-gameflow/v1/gameflow-phase', { signal });
      if (!res.ok) return fallback();
      const current = await res.json();
      if (!signal.aborted && current === 'None' && !party._currentParty) {
        party._playButtonClicked(); // Native last queue selection and eligibility checks.
      }
      return;
    }
    await wait();
  }
  if (!signal.aborted) return fallback();
}

export default function ({ lcu, hook }) {
  const rcp = lcu?.rcp;
  if (!rcp || !hook) return;
  rcp.postInit('rcp-fe-lol-navigation', nav => {
    const hub = nav.activityCenter?._activityCenterApi;
    if (!hub || hub._isVisible || typeof nav.showHome !== 'function') return;
    const controller = new AbortController();
    const { signal } = controller;
    const remove = hook(nav, 'showHome', async (next, ...args) => {
      remove();
      try {
        return await openWhenIdle(rcp, nav, signal, () => next(...args));
      } catch (error) {
        if (!signal.aborted) throw error; // The dispatcher falls back to the original chain.
      }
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
