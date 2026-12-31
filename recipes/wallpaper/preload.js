// @name 动态壁纸
// @description 在「外观」中切换背景和房间装饰。
// @version 1.0.0
// @author Cloud370
// Only the recipe decides which files to use.
export default async function (context) {
  const { id, lcu, files, storage } = context;
  if (!lcu?.wallpaper || !files) return;
  if (!storage) throw Error('请更新 HexLoom 并重启 UX 以使用 storage');
  // Import each legacy value only if the installation has no saved choice.
  async function restore(key, parse) {
    try {
      const saved = await storage.get(key);
      if (saved !== undefined) return saved;
      const old = localStorage.getItem('hexloom.' + id + '.' + key);
      if (old === null) return;
      const value = parse(old);
      storage.set(key, value).catch(console.warn);
      return value;
    } catch (error) { console.warn('[HexLoom] 无法读取壁纸设置', error); }
  }
  const library = {
    entries: [], index: -1, play, refresh,
    next() {
      const count = library.entries.length;
      if (count > 1) play((library.index + 1) % count);
    },
  };
  async function refresh(source = files.list()) {
    const entries = await source;
    if (entries === null) return;
    library.entries = entries.filter(f => /\.(mp4|webm|png|jpe?g|webp)$/i.test(f.name));
    library.index = library.entries.length ? Math.max(0, library.entries.findIndex(f => f.name === last)) : -1;
    library.rebuild?.();
    if (library.index === -1) return lcu.wallpaper.clear();
    // A temporary fallback during startup or refresh must not replace the user's choice.
    play(library.index, false);
  }
  function play(index, remember = true, remaining = library.entries.length) {
    const { name, url } = library.entries[index];
    library.index = index;
    lcu.wallpaper.set({ url, pauseInGame: true });
    const media = document.getElementById('hexloom-wallpaper');
    if (!media) return;
    media.addEventListener(media.localName === 'video' ? 'playing' : 'load', () => {
      if (!media.isConnected) return;
      media.dataset.hl = id;
      library.changed?.(index);
      if (remember && last !== name) {
        last = name;
        storage.set('file', name).catch(console.warn);
      }
    }, { once: true });
    media.addEventListener('error', () => {
      if (!media.isConnected) return;
      if (remaining <= 1) {
        library.index = -1;
        lcu.wallpaper.clear();
        library.changed?.(-1);
      } else play((index + 1) % library.entries.length, remember, remaining - 1);
    }, { once: true });
  }
  const loaded = files.list().catch(() => []);
  let last = await restore('file', name => name);
  const native = restore('native', value => value.split(' ').filter(Boolean));
  // The client can rebuild the initial body. Mount once on the stable document,
  // before the loading screen, so a switch always replaces the visible player.
  if (document.readyState === 'loading') await new Promise(resolve =>
    document.addEventListener('DOMContentLoaded', resolve, { once: true }));
  await refresh(loaded);
  const panel = await import('./panel.js');
  panel.default(context, library, await native);
}
