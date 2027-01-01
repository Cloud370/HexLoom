const bar = '.alpha-version-panel .lol-social-version-bar';
const blocked = '.modal:not(:empty), .dialog-alert, dialog[open], [aria-modal="true"], .ready-check-root-element, .vignette-celebration';
const logo = 'https://plugins/__hexloom/logo.svg';

function element(tag, text) {
  const node = document.createElement(tag);
  node.dataset.hl = '__hexloom';
  if (text) node.textContent = text;
  return node;
}

function waitFor(root, selector) {
  const found = root.querySelector(selector);
  if (found) return found;
  return new Promise(resolve => {
    const observer = new MutationObserver(() => {
      const node = root.querySelector(selector);
      if (!node) return;
      observer.disconnect();
      resolve(node);
    });
    observer.observe(root, { childList: true, subtree: true });
  });
}

export default async function mount({ storage, menuItems, projectMenu, hotkeys, js = [], autoUpdate }) {
  // DOMContentLoaded can precede the client's language and UI kit.
  const sidebar = await waitFor(document.body, '.rcp-fe-viewport-sidebar');
  await waitFor(sidebar, bar);
  const zh = document.documentElement.lang.startsWith('zh');
  const tr = (cn, en) => zh ? cn : en;
  const shortcut = hotkeys ? 'Alt + H' : tr('右键点击版本号', 'Right-click the version');
  const icon = element('button');
  icon.ariaLabel = 'HexLoom';
  icon.type = 'button';
  icon.className = 'hl-launcher';
  function hint(target, text) {
    const tip = element('lc-tooltip');
    tip.setAttribute('direction', 'left');
    tip.setAttribute('type', 'system');
    tip.append(element('lc-tooltip-content', text));
    target.append(tip);
  }
  hint(icon, 'HexLoom · ' + shortcut);
  icon.onclick = toggle;
  const style = element('style');
  style.textContent = `
    button[data-hl="__hexloom"].hl-launcher {
      background: url("${logo}") center / 20px no-repeat;
      cursor: pointer; flex: 0 0 24px; height: 32px; border: 0; padding: 0;
      opacity: .83; transition: filter .15s, opacity .15s;
    }
    button[data-hl="__hexloom"].hl-launcher:is(:hover,:focus-visible,[aria-expanded=true]) {
      opacity: 1; filter: brightness(1.35);
    }
    section[data-hl="__hexloom"] {
      position: fixed; right: 6px; bottom: 40px; width: 234px; padding: 16px; display: flex; flex-direction: column;
      color: #a09b8c; background: #010a13; border: 2px solid #463714;
      box-shadow: 0 5px 22px #0009; z-index: 1; max-height: calc(100vh - 100px);
      font: 12px/16px var(--font-body);
    }
    section[data-hl="__hexloom"] header {
      color: #f0e6d2; font: 700 15px/20px var(--font-display); margin-bottom: 12px;
    }
    section[data-hl="__hexloom"] small { float: right; color: #a09b8c; font: 12px/20px var(--font-body); }
    section[data-hl="__hexloom"] nav {
      display: grid; grid-template-columns: repeat(2,minmax(0,1fr)); gap: 6px; flex: none;
    }
    section[data-hl="__hexloom"] nav > * { width: 100%; min-width: 0; height: 32px; white-space: nowrap; }
    section[data-hl="__hexloom"] h4 {
      margin: 14px 0 4px; color: #c8aa6e; font: bold 12px/18px var(--font-display);
      display: flex; align-items: center; gap: 10px;
    }
    section[data-hl="__hexloom"] h4::after { content: ''; flex: 1; height: 1px; background: #463714; }
    section[data-hl="__hexloom"] .hl-tools { display: flex; align-items: center; gap: 8px; }
    section[data-hl="__hexloom"] .hl-tools small { font-size: 11px; white-space: nowrap; }
    section[data-hl="__hexloom"] .hl-tools lol-uikit-flat-button-secondary {
      margin-left: auto; flex: 0 0 90px; height: 32px;
    }
    section[data-hl="__hexloom"] .hl-tools .hl-compact { flex-basis: 80px; min-width: 0; height: 24px; }
    section[data-hl="__hexloom"] .hl-tools .hl-compact:lang(en) { flex-basis: 100px; }
    section[data-hl="__hexloom"] .hl-reload { flex: none; height: 32px; margin-top: 8px; }
    section[data-hl="__hexloom"] lol-uikit-scrollable { height: auto; max-height: 204px; overflow-x: hidden; min-height: 0; }
    section[data-hl="__hexloom"] lol-uikit-scrollable > * {
      display: flex; align-items: center; justify-content: space-between; color: #cdbe91;
      height: 34px; width: 100%; background: none; border: 0; padding: 0 6px; box-sizing: border-box;
      cursor: pointer; font: 13px/18px var(--font-body); text-align: left;
    }
    section[data-hl="__hexloom"] lol-uikit-scrollable > :is(:hover,:focus-visible,:focus-within) {
      color: #f0e6d2; background: linear-gradient(90deg,#c8aa6e20,#c8aa6e0a);
    }
    section[data-hl="__hexloom"] lol-uikit-scrollable :is(label,span) {
      flex: 1; order: -1; margin: 0; white-space: nowrap; text-overflow: ellipsis; overflow: hidden;
    }
    section[data-hl="__hexloom"] lol-uikit-scrollable [data-kind=panel]::after {
      content: ''; width: 6px; height: 6px; margin-right: 4px;
      border: solid #c8aa6e; border-width: 1px 1px 0 0; transform: rotate(45deg);
    }
    section[data-hl="__hexloom"] > lol-uikit-framed-dropdown { width: 100%; margin: 4px 0 8px; }
    section[data-hl="__hexloom"] [data-package] small { color: #c8aa6e; margin-left: 6px; }
    section[data-hl="__hexloom"] [data-package][aria-disabled=true] { cursor: default; }
    section[data-hl="__hexloom"] [data-package][aria-disabled=true] small { color: #a09b8c; }
    section[data-hl="__hexloom"] footer {
      margin-top: 12px; border-top: 1px solid #3c3c41; padding-top: 10px;
    }
    section[data-hl="__hexloom"] output:not(:empty) { display: block; margin-top: 8px; color: #c8aa6e; }
    body:has(${blocked}) section[data-hl="__hexloom"] { display: none; }
  `;
  document.head.append(style);
  let hidden = await storage.get('hideIcon', false).catch(() => false);
  let closeChild;
  const panel = element('section');
  panel.ariaLabel = 'HexLoom';
  function close() {
    managing = null;
    panel.remove();
    icon.setAttribute('aria-expanded', 'false');
    document.removeEventListener('pointerdown', outside, true);
  }
  function outside(event) {
    if (event.button === 2 && event.target.closest?.(bar)) return;
    if (!panel.contains(event.target) && !icon.contains(event.target)) close();
  }
  const shortcuts = new Map();
  const note = element('output');
  const list = element('lol-uikit-scrollable');
  list.setAttribute('overflow-masks', 'enabled');
  function showRows(rows, empty = '') {
    list.replaceChildren(...rows);
    if (!rows.length) list.textContent = empty;
    list.scrollTop = 0;
    list.updateScrollableAttributes?.();
  }
  const title = element('h4');
  const manage = element('lol-uikit-flat-button-secondary');
  const tools = element('div');
  tools.className = 'hl-tools';
  manage.tabIndex = 0;
  manage.setAttribute('role', 'button');
  manage.onkeydown = event => {
    if (event.key !== 'Enter' && event.key !== ' ') return;
    event.preventDefault();
    if (!event.repeat) manage.click();
  };
  const started = new Set(js.map(entry => entry.path.split('/')[0]));
  const pending = new Set();
  let scriptsChanged = false;
  const registry = () => import('https://plugins/__hexloom/registry.js');
  function updated(ids) {
    if (ids.length) scriptsChanged = true;
    updateReload();
  }
  if (autoUpdate) setTimeout(() => {
    registry().then(m => m.automatic(updated)).catch(e => console.warn('[HexLoom] Update check skipped', e));
  }, 30000);
  let managing = null;
  const reload = element('lol-uikit-flat-button-secondary', tr('刷新客户端', 'Reload client'));
  reload.className = 'hl-reload';
  reload.onclick = async () => {
    try { if (await idle()) location.reload(); }
    catch (error) { failed(error); }
  };
  function updateReload() {
    if (pending.size || scriptsChanged) list.after(reload);
    else reload.remove();
  }
  function track(plugin) {
    if (!plugin.js) return;
    if (started.has(plugin.id) === (plugin.file === plugin.id)) pending.delete(plugin.id);
    else pending.add(plugin.id);
  }
  function managementRow(plugin) {
    const { id, name, version, description } = plugin;
    const row = checkbox(name || id, plugin.file === id, async enabled => {
      const verb = enabled ? 'enable' : 'disable';
      const r = await fetch('https://plugins/__hexloom/actions/' + verb + '/' + encodeURIComponent(plugin.file), { method: 'POST' });
      if (!r.ok) throw Error(r.status);
      plugin.file = enabled ? id : '.' + id;
      track(plugin);
      updateReload();
      if (!managing) renderPlugins();
      void window.HexLoom.reloadCss();
    });
    row.dataset.file = id;
    if (name || version || description) hint(row, [id, version, description].filter(Boolean).join(' · '));
    return row;
  }
  const getPlugins = element('lol-uikit-flat-button-secondary');
  getPlugins.className = 'hl-reload';
  getPlugins.onclick = async () => {
    if (managing?.browse) {
      const r = await fetch('https://plugins/__hexloom/actions/open-config', { method: 'POST' }).catch(() => null);
      if (!r?.ok) note.textContent = tr('请在数据目录编辑 hexloom.conf', 'Edit hexloom.conf in the data folder.');
      return;
    }
    const view = managing = { browse: true };
    const current = () => managing === view;
    note.textContent = '';
    title.textContent = tr('获取插件', 'Get plugins');
    manage.textContent = tr('返回', 'Back');
    getPlugins.textContent = tr('配置来源', 'Configure sources');
    showRows([], tr('读取中…', 'Loading…'));
    try {
      const { browse } = await registry();
      if (current()) await browse({ element, tr, hint, title, showRows, note, current, updated });
    } catch (error) { if (current()) failed(error); }
  };
  manage.onclick = async () => {
    note.textContent = '';
    panel.querySelector('lol-uikit-framed-dropdown')?.remove();
    if (managing && !managing.browse) {
      getPlugins.remove();
      managing = null;
      return renderPlugins();
    }
    const request = managing = {};
    getPlugins.textContent = tr('获取插件', 'Get plugins');
    note.before(getPlugins);
    title.style.display = '';
    title.textContent = tr('插件管理', 'Manage plugins');
    manage.textContent = tr('完成', 'Done');
    list.replaceChildren(tr('读取中…', 'Loading…'));
    try {
      const response = await fetch('https://plugins/__hexloom/plugins.json', { cache: 'no-store' });
      if (!response.ok) throw Error(response.status);
      const plugins = await response.json();
      if (managing !== request) return;
      plugins.sort((a, b) => a.id.localeCompare(b.id));
      pending.clear();
      for (const id of started) pending.add(id);
      for (const plugin of plugins) {
        if (plugin.js && plugin.file === plugin.id) track(plugin);
      }
      updateReload();
      showRows(plugins.map(managementRow), tr('暂无插件，可拖到启动器导入', 'Drop plugins onto the launcher to import.'));
    } catch (error) {
      if (managing !== request) return;
      list.replaceChildren();
      failed(error);
    }
  };
  function desktop(command, label) {
    projectMenu(command, shortcuts).action(label, async () => {
      const r = await fetch('https://plugins/__hexloom/actions/' + command, { method: 'POST' });
      if (!r.ok) throw Error(r.status);
      if (command === 'copy-prompt') note.textContent = tr('已复制到剪贴板', 'Copied to clipboard');
      else close();
    });
  }
  desktop('open-plugins', tr('插件目录', 'Plugins'));
  async function idle() {
    const phase = await fetch('/lol-gameflow/v1/gameflow-phase', { cache: 'no-store' });
    if (!phase.ok || !['None', 'Lobby'].includes(await phase.json())) {
      note.textContent = tr('请在空闲大厅或房间中操作', 'Available while idle or in a lobby.');
      return false;
    }
    return true;
  }
  projectMenu('restart-ux', shortcuts).action(tr('重启 UX', 'Restart UX'), async () => {
    if (!await idle()) return;
    const response = await fetch('/riotclient/kill-and-restart-ux', { method: 'POST' });
    if (!response.ok) throw Error(response.status);
    close();
  });
  desktop('open-data', tr('数据目录', 'Data folder'));
  desktop('copy-prompt', tr('复制 AI 提示词', 'Copy AI prompt'));

  function failed(error) {
    console.warn('[HexLoom] Menu action failed', error);
    note.textContent = error?.message === '409'
      ? tr('存在同名插件，请先处理重名', 'Resolve the name conflict first.')
      : tr('操作失败，请重试', 'Action failed. Try again.');
  }
  function checkbox(text, checked, change) {
    const box = element('lol-uikit-flat-checkbox');
    const input = element('input');
    input.type = 'checkbox';
    input.slot = 'input';
    input.checked = checked;
    input.ariaLabel = text;
    input.onchange = async () => {
      const value = input.checked;
      input.disabled = true;
      note.textContent = '';
      try { await change(value); }
      catch (error) { input.checked = !value; failed(error); }
      finally { input.disabled = false; }
    };
    const label = element('label', text);
    label.slot = 'label';
    box.append(input, label);
    return box;
  }
  function control(item, tag = 'button') {
    if (item.kind === 'toggle') {
      const read = typeof item.checked === 'function';
      const checked = read ? item.checked() : item.checked;
      if (typeof checked !== 'boolean') throw TypeError('Expected a synchronous boolean getter');
      const row = checkbox(item.label, item.pending ?? checked, async value => {
        item.pending = value;
        try {
          await item.run(value);
          if (!read) item.checked = value;
        } finally {
          delete item.pending;
          // A plugin may have registered another row while the save was pending.
          if (panel.isConnected && !row.isConnected) renderPlugins();
        }
      });
      if (item.pending !== undefined) row.querySelector('input').disabled = true;
      return row;
    }
    const button = element(tag);
    button.dataset.kind = item.kind;
    if (tag === 'button') button.append(element('span', item.label));
    else button.textContent = item.label;
    button.onclick = async () => {
      if (button.hasAttribute('disabled')) return;
      button.setAttribute('disabled', '');
      note.textContent = '';
      try {
        if (item.kind === 'panel') close();
        const cleanup = await item.run();
        if (item.kind === 'panel' && typeof cleanup === 'function') {
          if (panel.isConnected) cleanup();
          else closeChild = cleanup;
        }
      } catch (error) { failed(error); }
      finally { button.removeAttribute('disabled'); }
    };
    return button;
  }
  function renderPlugins() {
    if (!panel.isConnected || managing) return;
    manage.textContent = tr('插件管理', 'Manage plugins');
    title.textContent = tr('插件', 'Plugins');
    const rows = [];
    for (const [id, item] of [...menuItems].sort(([a], [b]) => a.localeCompare(b))) {
      try {
        if (pending.has(id)) continue;
        const row = control(item);
        row.title = id;
        rows.push(row);
      } catch (error) { console.warn('[HexLoom] Invalid menu item', id, error); }
    }
    title.style.display = rows.length ? '' : 'none';
    updateReload();
    showRows(rows);
  }
  function toggle() {
    if (panel.isConnected) return close();
    if (!sidebar.isConnected || !sidebar.querySelector(bar) || document.querySelector(blocked)) return;
    try { closeChild?.(); } catch (error) { console.warn('[HexLoom] Panel cleanup failed', error); }
    closeChild = null;
    const heading = element('header', 'HexLoom');
    heading.append(element('small', 'v' + window.HexLoom.version));
    const grid = element('nav');
    for (const item of shortcuts.values()) {
      const tag = grid.childElementCount < 2 ? 'lol-uikit-flat-button' : 'lol-uikit-flat-button-secondary';
      grid.append(control(item, tag));
    }
    note.textContent = '';
    const footer = element('footer');
    const box = checkbox(tr('显示入口', 'Show icon'), !hidden, async show => {
      await storage.set('hideIcon', !show);
      hidden = !show;
      place();
      if (hidden) note.textContent = tr('右键点击版本号可重新打开面板。', 'Right-click the version to reopen.');
    });
    // Keep Manage and Done at the same screen position as the list grows upward.
    tools.replaceChildren(box);
    if (hotkeys) tools.append(element('small', shortcut));
    tools.append(manage);
    footer.append(tools);
    panel.replaceChildren(heading, grid, title, list, note, footer);
    sidebar.append(panel);
    // Relax only this button's minimum size. Keep the native frame and interaction states.
    const frame = manage.shadowRoot?.querySelector('.lol-uikit-flat-button-secondary-wrapper');
    manage.classList.toggle('hl-compact', !!frame);
    if (frame) frame.style.minWidth = frame.style.minHeight = '0';
    renderPlugins();
    icon.setAttribute('aria-expanded', 'true');
    document.addEventListener('pointerdown', outside, true);
  }

  function place() {
    // Champion select detaches the whole sidebar. Moving an icon it still
    // contains would queue another mutation while isConnected stays false.
    if (hidden) icon.remove();
    else if (!sidebar.contains(icon)) sidebar.querySelector(bar)?.before(icon);
  }
  place();
  new MutationObserver(place).observe(sidebar, { childList: true, subtree: true });
  document.addEventListener('contextmenu', event => {
    if (!event.target.closest?.(bar)) return;
    event.preventDefault();
    toggle();
  });
  window.addEventListener('keydown', event => {
    if (event.key === 'Escape') return close();
    if (!hotkeys || event.defaultPrevented || event.repeat || !event.altKey || event.code !== 'KeyH' ||
        event.ctrlKey || event.shiftKey || event.metaKey || event.isComposing || event.target.isContentEditable) return;
    const field = event.target.closest?.('input:not([type=checkbox]),textarea,select');
    // The social client can leave focus in its collapsed chat window.
    const chat = field?.closest('lol-social-chat-window');
    if (field && (!chat || getComputedStyle(chat).pointerEvents !== 'none')) return;
    event.preventDefault();
    toggle();
  });
  return renderPlugins;
}
