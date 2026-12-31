// Recipe: Live Video/Image Wallpaper (auto-pauses in-game for 0 FPS impact!)
// Copy this folder + your own `bg.mp4` (or `bg.webm` / `bg.jpg` — update `url` below to match) into:
//   %LOCALAPPDATA%\HexLoom\plugins\live-wallpaper\

import { wallpaper } from 'https://plugins/__hexloom/lcu.js';

export default function () {
  wallpaper.set({
    url: new URL('./bg.mp4', import.meta.url).href,
    opacity: 0.92,
    blur: 0,
    dimInChampSelect: 0.3,
    pauseInGame: true,
  });
}
