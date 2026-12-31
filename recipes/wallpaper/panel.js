// The native sidebar owns the trigger, so it leaves with the sidebar.
export default function (id, lcu, library, files) {
  const options = { frame: '房间头像框', banner: '房间旗帜', progress: '活动进度', chat: '原版聊天框' };
  const key = 'hexloom.' + id + '.native';
  const native = new Set((localStorage.getItem(key) || '').split(' ').filter(Boolean));
  const root = document.documentElement;
  const inputs = new Map();
  const blocked = '.modal:not(:empty), .dialog-alert, dialog[open], [aria-modal="true"], .ready-check-root-element';
  function apply() {
    for (const name of Object.keys(options)) {
      root.toggleAttribute('data-hl-wallpaper-' + name, !native.has(name));
      inputs.get(name).checked = native.has(name);
    }
  }
  function toggle(name) {
    if (!native.delete(name)) native.add(name);
    apply();
    localStorage.setItem(key, [...native].join(' '));
  }
  function element(tag, text) {
    const node = document.createElement(tag);
    node.dataset.hl = id;
    if (text) node.textContent = text;
    return node;
  }
  function hint(target, text) {
    const tip = element('lc-tooltip');
    tip.setAttribute('direction', 'left');
    tip.setAttribute('type', 'system');
    tip.append(element('lc-tooltip-content', text));
    target.append(tip);
  }
  const button = element('lol-uikit-flat-button-secondary', '外观');
  button.setAttribute('aria-expanded', 'false');
  hint(button, '选择动态壁纸，调整房间的显示内容。');
  const panel = element('section');
  panel.setAttribute('aria-label', '外观');
  // Same elements, option slots and "selected" event as Settings > Window Size.
  const menu = element('lol-uikit-framed-dropdown');
  menu.setAttribute('aria-label', '壁纸');
  menu.setAttribute('direction', 'upward');
  menu.addEventListener('selected', event => {
    const index = Number(event.selected.getAttribute('value'));
    if (index !== library.index && library.entries[index]) library.play(index);
  });
  library.rebuild = () => {
    const available = library.entries.length > 0;
    menu.toggleAttribute('disabled', !available);
    const labels = available ? library.entries.map(file => file.name) : ['文件夹里没有可用壁纸'];
    menu.replaceChildren(...labels.map((text, index) => {
      const item = element('lol-uikit-dropdown-option', text);
      item.slot = 'lol-uikit-dropdown-option';
      item.setAttribute('value', index);
      item.toggleAttribute('selected', index === Math.max(0, library.index));
      return item;
    }));
    if (menu.isConnected) menu.select(String(Math.max(0, library.index)));
  };
  library.rebuild();
  library.changed = index => {
    menu.querySelector('[value="-1"]')?.remove();
    if (index >= 0) {
      note.textContent = '';
      if (menu.isConnected) menu.select(String(index));
      else library.rebuild();
    } else {
      note.textContent = '无法播放，请检查文件格式';
      const empty = element('lol-uikit-dropdown-option', '未播放');
      empty.slot = 'lol-uikit-dropdown-option';
      empty.setAttribute('value', '-1');
      empty.setAttribute('selected', '');
      menu.prepend(empty);
      if (menu.isConnected) menu.select('-1');
    }
  };
  const actions = element('div');
  const choose = element('lol-uikit-flat-button-secondary', '选择文件夹');
  const refresh = element('lol-uikit-flat-button-secondary', '刷新');
  hint(choose, '选择专用文件夹。HexLoom 会记住目录，其他插件也能读取其中的文件。');
  hint(refresh, '重新读取当前文件夹。添加或删除壁纸后，无需重启客户端。');
  const note = element('small');
  async function reload(source) {
    if (choose.hasAttribute('disabled')) return;
    choose.setAttribute('disabled', 'true');
    refresh.setAttribute('disabled', 'true');
    note.textContent = '';
    try { await library.refresh(source()); }
    catch { note.textContent = '读取失败，请检查目录后重试'; }
    finally {
      choose.removeAttribute('disabled');
      refresh.removeAttribute('disabled');
    }
  }
  choose.onclick = () => reload(files.choose);
  refresh.onclick = () => reload(files.list);
  actions.append(choose, refresh);
  panel.append(element('h3', '外观'), element('span', '壁纸'), menu, actions, note, element('h3', '房间'));
  const tips = {
    frame: '显示房间里玩家的头像框。右上角个人头像和等级圈保持不变。',
    banner: '显示房间内玩家头像背后的旗帜。隐藏时仍能看到队友和准备状态。',
    progress: '显示房间右下角的活动进度。收起后仍可邀请玩家。',
    chat: '恢复聊天区的原生渐变背景。关闭后仍可查看消息和输入文字。',
  };
  for (const [name, title] of Object.entries(options)) {
    const box = element('lol-uikit-flat-checkbox');
    const input = element('input');
    input.type = 'checkbox';
    input.slot = 'input';
    input.ariaLabel = title;
    input.onchange = () => toggle(name);
    inputs.set(name, input);
    const label = element('label', title);
    label.slot = 'label';
    box.append(input, label);
    hint(box, tips[name]);
    panel.append(box);
  }
  apply();
  function close() {
    panel.remove();
    button.setAttribute('aria-expanded', 'false');
    document.removeEventListener('pointerdown', outside, true);
  }
  function outside(e) {
    if (!panel.contains(e.target) && !button.contains(e.target)) close();
  }
  button.onclick = e => {
    e.stopPropagation();
    if (panel.isConnected || document.querySelector(blocked)) return close();
    document.querySelector('.rcp-fe-viewport-sidebar')?.append(panel);
    if (library.index >= 0) menu.select(String(library.index));
    button.setAttribute('aria-expanded', 'true');
    document.addEventListener('pointerdown', outside, true);
  };
  // A client update can recreate the roster. Only inspect newly added subtrees.
  const host = '.lol-social-lower-pane-container';
  function watchSidebar(sidebar) {
    sidebar.querySelector(host)?.append(button);
    new MutationObserver(records => {
      if (sidebar.contains(button)) return;
      if (panel.isConnected) close();
      for (const { addedNodes } of records) for (const node of addedNodes) {
        if (node.nodeType !== 1) continue;
        const target = node.matches(host) ? node : node.querySelector(host);
        if (target && sidebar.contains(target)) return target.append(button);
      }
    }).observe(sidebar, { childList: true, subtree: true });
  }
  const sidebar = document.querySelector('.rcp-fe-viewport-sidebar');
  if (sidebar) watchSidebar(sidebar);
  else {
    const wait = new MutationObserver(() => {
      const target = document.querySelector('.rcp-fe-viewport-sidebar');
      if (target) { wait.disconnect(); watchSidebar(target); }
    });
    wait.observe(document.body, { childList: true, subtree: true });
  }
  window.addEventListener('keydown', e => {
    if (e.key === 'Escape' && panel.isConnected) return close();
    if (!e.altKey || e.ctrlKey || e.metaKey || e.repeat ||
        e.target.closest?.('input:not(:disabled),textarea:not(:disabled),[contenteditable=true]') ||
        document.querySelector(blocked)) return;
    if (e.code === 'KeyW') library.step(e.shiftKey ? -1 : 1);
    else if (!e.shiftKey && /^Digit[1-4]$/.test(e.code)) toggle(Object.keys(options)[Number(e.code.at(-1)) - 1]);
    else return;
    e.preventDefault();
  });

  // CSS variables pass through the client's shadow hosts, also after remounts.
  lcu?.shadowCss.set(id, `
    :host(lol-regalia-parties-v2-element) .regalia-parties-v2-banner-backdrop {
      visibility: var(--hl-wallpaper-banner, visible);
    }
    :host(lol-regalia-crest-v2-element) :is(.lol-regalia-themed-level-ring, .regalia-crystal-element-container) {
      visibility: var(--hl-wallpaper-frame, visible);
    }
    :host(lol-parties-game-info-panel) .parties-game-invites-hide { overflow: hidden; }
    :host(lol-parties-status-card) .parties-status-card.open {
      background-color: var(--hl-wallpaper-open, rgb(20,60,20));
    }
    :host(lol-parties-status-card) .parties-status-card-bg-container {
      opacity: var(--hl-wallpaper-card, 1);
    }
  `);
}
