// Only the recipe decides which files to use.
export default async function ({ id, lcu, files }) {
  if (!lcu?.wallpaper || !files) return;
  const key = 'hexloom.' + id + '.file';
  const library = {
    entries: [], index: -1, play, refresh,
    step(n) {
      const count = library.entries.length;
      if (count > 1) play((library.index + n + count) % count, n);
    },
  };
  async function refresh(source = files.list()) {
    const entries = await source;
    if (entries === null) return;
    library.entries = entries.filter(f => /\.(mp4|webm|png|jpe?g|webp)$/i.test(f.name));
    const last = localStorage.getItem(key);
    library.index = library.entries.length ? Math.max(0, library.entries.findIndex(f => f.name === last)) : -1;
    library.rebuild?.();
    if (library.index === -1) return lcu.wallpaper.clear();
    play(library.index);
  }
  function play(index, step = 1, remaining = library.entries.length) {
    const { name, url } = library.entries[index];
    library.index = index;
    lcu.wallpaper.set({ url, pauseInGame: true });
    const media = document.getElementById('hexloom-wallpaper');
    if (!media) return;
    media.addEventListener(media.localName === 'video' ? 'playing' : 'load', () => {
      if (!media.isConnected) return;
      media.dataset.hl = id;
      library.changed?.(index);
      localStorage.setItem(key, name);
    }, { once: true });
    media.addEventListener('error', () => {
      if (!media.isConnected) return;
      if (remaining <= 1) {
        library.index = -1;
        lcu.wallpaper.clear();
        library.changed?.(-1);
      } else play((index + step + library.entries.length) % library.entries.length, step, remaining - 1);
    }, { once: true });
  }
  const loaded = files.list().catch(() => []);
  // The client can rebuild the initial body. Mount once on the stable document,
  // before the loading screen, so a switch always replaces the visible player.
  if (document.readyState === 'loading') await new Promise(resolve =>
    document.addEventListener('DOMContentLoaded', resolve, { once: true }));
  await refresh(loaded);
  const panel = await import('./panel.js');
  panel.default(id, lcu, library, files);
}
