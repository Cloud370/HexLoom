// Experimental, CN 16.24. LCU shares its static /fe cache across bindings.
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

export default function ({ id, lcu }) {
  const rcp = lcu?.rcp;
  if (!rcp?.postInit) return;
  rcp.postInit('rcp-fe-common-libs', libs => {
    warmTranslations(libs, id).catch(error => console.warn('[quick-load]', error));
  });
  rcp.postInit('rcp-fe-lol-parties', party => reveal(lcu, party, id));
}
