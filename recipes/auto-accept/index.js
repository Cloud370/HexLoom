// @name 自动接受
// @description 在房间里设置找到对局后的自动接受。
// @version 1.0.0
// @author Cloud370
// CN 16.24. No queue, lobby or champion-select actions.
const readyCheck = '/lol-matchmaking/v1/ready-check';
const delay = 4;

// The native button owns the layout. Only inspect new subtrees on remount.
function mountSwitch(root, id, checked, onChange) {
  const selector = '.find-match-button-container';
  const box = document.createElement('lol-uikit-flat-checkbox');
  const input = document.createElement('input');
  const label = document.createElement('label');
  box.dataset.hl = input.dataset.hl = label.dataset.hl = id;
  input.type = 'checkbox';
  input.slot = 'input';
  label.slot = 'label';
  input.ariaLabel = label.textContent = '自动接受';
  const tip = document.createElement('lc-tooltip');
  const content = document.createElement('lc-tooltip-content');
  tip.dataset.hl = content.dataset.hl = id;
  tip.setAttribute('direction', 'top');
  tip.setAttribute('type', 'system');
  content.textContent = '找到对局后等待 4 秒再接受。期间可拒绝，或点「本次手动」跳过一次。下次进房会记住此设置。';
  tip.append(content);
  box.addEventListener('click', event => event.stopPropagation());
  input.checked = checked;
  input.onchange = () => onChange(input.checked);
  box.append(input, label, tip);

  root.querySelector(selector)?.append(box);
  const observer = new MutationObserver(records => {
    if (root.contains(box)) return;
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (node.nodeType !== 1) continue;
        const host = node.matches(selector) ? node : node.querySelector(selector);
        if (host && root.contains(host)) return host.append(box);
      }
    }
  });
  observer.observe(root, { childList: true, subtree: true });
  return {
    set(value) { input.checked = value; },
    remove() { observer.disconnect(); box.remove(); },
  };
}

export default async function ({ id, lcu, storage, menu }) {
  if (!lcu?.rcp) return;
  if (!storage) throw Error('请更新 HexLoom 并重启 UX 以使用 storage');
  let enabled = false, visible = false, phase, current, screen, control;
  function setEnabled(value) {
    enabled = value;
    control?.set(value);
    storage.set('enabled', value).catch(() => console.warn('[HexLoom] 自动接受设置仅在当前页面生效'));
  }
  try {
    const saved = await storage.get('enabled');
    if (saved === undefined) {
      const old = localStorage.getItem('hexloom.' + id + '.enabled');
      if (old !== null) setEnabled(old === 'true');
    } else enabled = saved === true;
  } catch (error) {
    console.warn('[HexLoom] 无法读取自动接受设置，已默认关闭', error);
  }

  menu?.toggle?.('自动接受', () => enabled, setEnabled);

  function hide() {
    control?.remove();
    control = null;
  }
  function onShow() { visible = true; showLobby(); }
  function onHide() { visible = false; hide(); }
  function showLobby() {
    if (!visible || phase !== 'Lobby' || control) return;
    const root = screen?.getElement?.();
    if (root) control = mountSwitch(root, id, enabled, setEnabled);
  }
  lcu.rcp.postInit('rcp-fe-lol-parties', party => {
    screen = party?._screenRoot;
    visible = party?._showingState?.get?.('isInViewport') !== false;
    screen?.on?.('show', onShow);
    screen?.on?.('hide', onHide);
    showLobby();
  });

  const button = document.createElement('lol-uikit-flat-button-secondary');
  button.dataset.hl = id;
  function stop() {
    clearInterval(current?.timer);
    current?.off();
    document.removeEventListener('click', manual, true);
    button.onclick = null;
    current = null;
    button.remove();
  }
  function show(text, action) {
    button.textContent = text;
    button.onclick = action || null;
    button.toggleAttribute('disabled', !action);
    if (!button.isConnected) document.querySelector('.ready-check-root-element')?.append(button);
  }

  // Each action belongs to one ReadyCheck. Recheck after the asynchronous GET.
  async function submit(round, action) {
    clearInterval(round.timer);
    show(action === 'accept' ? '正在接受…' : '正在请求拒绝…');
    try {
      const res = await fetch(readyCheck);
      if (!res.ok) throw Error(res.status);
      const check = await res.json();
      if (current !== round) return;
      const expected = action === 'accept' ? 'None' : 'Accepted';
      if (check.state !== 'InProgress' || check.suppressUx || check.playerResponse !== expected) {
        return stop();
      }
      round.sent = action;
      const reply = await fetch(readyCheck + '/' + action, { method: 'POST' });
      if (current !== round) return;
      if (!reply.ok) throw Error(reply.status);
      if (action === 'accept') {
        show('尝试拒绝本局', () => submit(round, 'decline'));
      } else {
        show('已请求拒绝，等待确认');
      }
    } catch {
      if (current === round) show(action === 'accept' ? '请手动确认' : '未能确认拒绝');
    }
  }

  function onPhase(next) {
    if (next === phase) return;
    phase = next;
    stop();
    if (next === 'Lobby') return showLobby();
    hide();
    if (!enabled || next !== 'ReadyCheck') return;
    const round = current = { until: performance.now() + delay * 1000 };
    round.off = lcu.onEvent(readyCheck, ({ data, eventType }) => {
      if (current !== round) return;
      if (eventType === 'Delete' || data?.state !== 'InProgress' || data.suppressUx ||
          data.playerResponse === 'Declined' || (data.playerResponse === 'Accepted' && !round.sent)) stop();
    });
    function tick() {
      const ms = round.until - performance.now();
      if (ms < -2000) return stop(); // Do not act on a stale, throttled timer.
      if (ms <= 0) return void submit(round, 'accept');
      const label = `本次手动 · ${Math.ceil(ms / 1000)} s`;
      if (!button.isConnected || button.textContent !== label) show(label, stop);
    }
    document.addEventListener('click', manual, true);
    round.timer = setInterval(tick, 250);
    tick();
  }
  const offPhase = lcu.onGameflowPhase(onPhase);
  function manual(event) {
    if (event.target.closest?.('.ready-check-button-accept, .ready-check-button-decline')) stop();
  }
  window.addEventListener('pagehide', () => {
    stop();
    offPhase();
    screen?.off?.('show', onShow);
    screen?.off?.('hide', onHide);
    hide();
  }, { once: true });
}
