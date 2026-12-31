// The panel only submits source aliases and the digest it displayed.
async function request(command) {
  const r = await fetch('https://plugins/__hexloom/actions/registry/' + command, { method: 'POST' });
  if (!r.ok) throw Error('busy');
  const data = await r.json();
  if (data.error) throw Error(data.error);
  return data;
}

export async function automatic(updated) {
  const phase = await fetch('/lol-gameflow/v1/gameflow-phase', { cache: 'no-store' });
  if (!phase.ok || !['None', 'Lobby'].includes(await phase.json())) return;
  const { reload, failed } = await request('auto');
  updated(reload);
  if (failed.length) console.warn('[HexLoom] Updates skipped', failed);
}

export async function browse({ element, tr, hint, title, showRows, note, current, updated }) {
  const labels = {
    install: tr('安装', 'Install'), update: tr('更新', 'Update'),
    local: tr('本地已有', 'Local'), modified: tr('已修改', 'Modified'), installed: tr('已安装', 'Installed')
  };
  const errors = {
    network: tr('连接失败，请检查来源和代理设置。', 'Check the source and proxy settings.'),
    config: tr('请检查 hexloom.conf 中的订阅设置。', 'Check your sources in hexloom.conf.'),
    changed: tr('文件或版本已变化，请重新打开列表。', 'Files changed. Reopen the list.'),
    busy: tr('正在处理其他请求，请稍后重试。', 'Busy. Try again shortly.'),
    disk: tr('写入失败，请检查目录权限。', 'Check folder permissions.'),
    restore: tr('恢复失败，旧文件保存在 ..hl-stage 目录。', 'Recovery needed. Check ..hl-stage.')
  };
  function fail(error) {
    note.textContent = errors[error.message] || tr('校验失败，已停止安装。', 'Verification failed. Installation stopped.');
  }
  const display = name => name === 'official' ? tr('官方示例', 'Official examples') : name;
  let selected;
  let busy = false;
  const dropdown = element('lol-uikit-framed-dropdown');
  dropdown.setAttribute('direction', 'upward');
  dropdown.setAttribute('aria-label', tr('插件来源', 'Plugin source'));
  function row(plugin) {
    const { id, name, author, description, state, version, sha256, current: installed } = plugin;
    const node = element('button');
    node.dataset.package = id;
    const action = element('small', labels[state]);
    const available = state === 'install' || state === 'update';
    node.setAttribute('aria-disabled', String(!available));
    node.append(element('span', name || id), action);
    const versions = state === 'update' ? installed + ' → ' + version : installed || version;
    hint(node, [id, versions, author, description].filter(Boolean).join(' · '));
    node.onclick = async () => {
      if (busy || !available || !current() || !node.isConnected) return;
      busy = true;
      dropdown.setAttribute('disabled', '');
      action.textContent = tr('下载中…', 'Saving…');
      note.textContent = '';
      try {
        const result = await request('install/' + selected + '/' + id + '/' + sha256);
        updated(result.reload ? [id] : []);
        if (!current()) return;
        node.onclick = null;
        node.setAttribute('aria-disabled', 'true');
        action.textContent = labels.installed;
        note.textContent = state === 'install'
          ? tr('已安装，返回插件管理勾选启用。', 'Installed. Go back to enable it.')
          : tr('已更新，保留原启用状态。', 'Updated. Enable state preserved.');
      } catch (error) {
        action.textContent = labels[state];
        if (current()) fail(error);
      } finally {
        busy = false;
        dropdown.removeAttribute('disabled');
      }
    };
    return node;
  }
  async function load(name) {
    if (busy || !current() || selected === name) return;
    selected = name;
    busy = true;
    dropdown.setAttribute('disabled', '');
    note.textContent = '';
    showRows([], tr('读取中…', 'Loading…'));
    try {
      const { plugins, signed } = await request('catalog/' + name);
      if (!current()) return;
      showRows(plugins.map(row), tr('暂无插件', 'No plugins'));
      if (!signed) note.textContent = tr('此来源未固定公钥，仅安装信任的插件。', 'No pinned key. Only install trusted plugins.');
    } catch (error) {
      if (!current()) return;
      showRows([]);
      fail(error);
    } finally {
      busy = false;
      dropdown.removeAttribute('disabled');
    }
  }
  try {
    const { sources } = await request('sources');
    if (!current()) return;
    if (!sources.length) return showRows([], tr('请先配置来源', 'Configure a source first.'));
    sources.sort((a, b) => Number(b === 'official') - Number(a === 'official'));
    if (sources.length > 1) {
      for (const name of sources) {
        const item = element('lol-uikit-dropdown-option', display(name));
        item.slot = 'lol-uikit-dropdown-option';
        item.setAttribute('value', name);
        item.toggleAttribute('selected', name === sources[0]);
        dropdown.append(item);
      }
      title.after(dropdown);
      dropdown.select(sources[0]);
      dropdown.addEventListener('selected', event => load(event.selected.getAttribute('value')));
    } else title.textContent = display(sources[0]);
    await load(sources[0]);
  } catch (error) {
    if (current()) { showRows([]); fail(error); }
  }
}
