<h1 align="center"><img src="assets/hexloom-icon.svg" width="34" alt="" /> HexLoom</h1>

<p align="center">
  An open-source League of Legends client tool for live wallpapers, CSS themes and JavaScript plugins.<br>
  <a href="https://github.com/Cloud370/HexLoom/releases/latest"><strong>Download for Windows</strong></a> · <a href="#quick-start">Quick start</a> · <a href="#starter-recipes">Examples</a> · <a href="README.md">简体中文</a>
</p>

<img src="assets/hero.png" width="100%" alt="HexLoom launcher over a League of Legends lobby with a live wallpaper" />

<details>
<summary><strong>View screenshots</strong> · Appearance, Auto accept and the launcher</summary>

#### [Appearance](recipes/wallpaper/README.md)

Choose a local wallpaper folder and show or hide lobby decorations, chat and invites.

<p align="center">
  <img src="assets/appearance.png" alt="Appearance settings with the lobby banner tooltip" />
</p>

#### [Auto accept](recipes/auto-accept/README.md)

The checkbox above **Find Match** remembers your choice. You have four seconds to decline or skip automatic acceptance for one match.

<p align="center">
  <img src="assets/auto-accept.png" alt="Auto accept checkbox and tooltip above Find Match" />
</p>

#### HexLoom launcher

Copy the AI prompt, open the plugins folder or restart the UX from one row of shortcuts.

<p align="center">
  <img src="assets/screenshot.png" alt="HexLoom launcher with three shortcuts and four options" />
</p>

</details>

## Why HexLoom

- **Single `< 1 MB` executable**: No Node.js, Electron, or WebView2 required. Zero registry changes, never touches in-game binaries, and uninstalls cleanly in one click.
- **Customize with AI in one click**: Copy the prompt into Codex, DSH, OpenCode, or any coding agent—it can inspect your live lobby and build themes, wallpapers, or tweaks for you directly.
- **Plain web standards**: Drop in ordinary CSS (live hot-reload) or ES Module JS files. Includes a shared LCU event bus and local video wallpapers that automatically pause in-game.
- **Works on Riot Client & CN WeGame**: Auto-detects both clients, includes F12 DevTools, Safe Mode (`Shift`), and one-click UX restart without losing your login.
- **Verifiable open-source releases**: Every release is built from source by GitHub Actions with `SHA256SUMS.txt` and build provenance (`gh attestation verify hexloom.exe --owner Cloud370`).

## Quick Start

### Option A: Let AI Install It for You

Copy and paste into Codex, DSH, OpenCode, or any coding agent:

```text
Install HexLoom from https://github.com/Cloud370/HexLoom/releases (verify SHA256SUMS.txt) and run `hexloom.exe install` to set it up for my League of Legends client.
```

### Option B: Manual Install (30 seconds)

1. Download **`hexloom.exe`** from [Releases](https://github.com/Cloud370/HexLoom/releases) and open it.
2. Click **Install to Client**, then launch (or restart) League of Legends.
3. Want AI to customize your client? Make sure **Allow AI to connect to the client** is on, click **Copy AI Prompt**, paste it into your AI tool, and describe what you want:
   - *"Give the lobby a clean dark minimal theme and hide promotional banners."*
   - *"Set `D:\wallpapers\bg.mp4` as my lobby wallpaper and pause it while in-game."*
   - *"Add a small corner badge showing my current lobby / champ-select phase."*

HexLoom prefers the running lobby. When the client is closed, it favors installations with both the game and client present, then checks your saved choice, Tencent or Riot installation records, and common paths in that order. If several installations tie, select the game root, `Game`, or `LeagueClient` folder, or launch the lobby and switch back to HexLoom. A manual choice takes precedence for the current session.

Use **Shortcuts** to copy the AI prompt, open the plugins folder, or restart the UX. Choose **Open data folder** on the right to find `skills/hexloom/`, `hexloom.conf`, and `hexloom.log`.

### Temporarily disable a plugin

Add a leading dot to the plugin name directly under `plugins/`. Rename `quick-start/` to `.quick-start/` to skip the entire project, or `theme.css` to `.theme.css` for a single-file plugin. Remove the dot to enable it again. The `_` prefix still works.

- **CSS-only plugins** update about a second after you rename or save them while the lobby is visible and you're out of game.
- **Plugins with JS** need a lobby reload after disabling, enabling, or editing JS. Press `Ctrl + Shift + R` without restarting the client. Renaming alone leaves running scripts active.

### One directory per plugin

Put a project in `plugins/your-plugin/`. No manifest or priority settings are required. CSS loads early. Optional `preload.js` can register RCP hooks before the DOM exists. The project's `index.js` waits for both DOM readiness and its own preload to succeed. Projects start independently. Failed or timed-out preloads skip only their own next entry. Single-file plugins at the root still work.

Both default exports receive the same `{ id, lcu, hook, files }`. Scope DOM markers and Shadow CSS with the directory name `id`. Prefer `lcu.rcp` and event subscriptions. For method interception use `hook(target, method, handler)`. Handlers run in plugin ID order and can be removed independently. Call `next(...args)` to continue the chain. Omitting it short-circuits the call. See the [plugin guide](skills/hexloom/SKILL.md).

Plugins share a page and permissions. Global writes, broad CSS rules and competing changes to the same UI can still conflict. Early loading is best effort relative to first paint and client modules. Safe Mode skips all user plugins.

### Plugin capabilities

| Capability | Usage |
|---|---|
| Styles and assets | Use `theme.css`, `style.css` or `index.css` and resolve bundled resources with `new URL('./bg.jpg', import.meta.url).href`. |
| Native UI | Create the client's own custom elements. See the [component examples](recipes/wallpaper/README.md#原生组件用法) for dropdowns, buttons, checkboxes and tooltips. |
| Lifecycle and events | Use `lcu.rcp` for module initialization. `lcu.onGameflowPhase` and `lcu.onEvent` return unsubscribe functions. |
| Shadow styles and wallpaper | Use `lcu.shadowCss.set/remove` for component styles and `lcu.wallpaper.set/clear` for the shared background. |
| User files | `await files.list()` returns a sorted array of `{ name, url }`. Call `await files.choose()` from a button click for a new list or `null` on cancellation. |

Directory plugins can read regular files directly inside `plugins/<id>/files/` on demand. Subdirectories, file symlinks, names starting with a dot or underscore, and writes are excluded. Use `fetch(url)` for data or a media element for streaming with Range requests. Plugins filter extensions. Keep current content if reading fails.

Picking a folder on a local fixed drive saves `files_dir.<id>` in `%LOCALAPPDATA%\HexLoom\hexloom.conf`. Remove that line and restart UX to reset. Plugins share the client environment, so choose a dedicated directory without private files.

## Starter Recipes

Each example works independently. Copy the folder into `%LOCALAPPDATA%\HexLoom\plugins\`, keep its name and press `Ctrl + Shift + R` to load it.

- [Quick start (experimental)](recipes/quick-start/README.md) uses `preload.js` to prepare the mode picker or restore your lobby. Promotions load when you open Home.
- [Auto accept](recipes/auto-accept/README.md) uses `index.js` to add a native lobby checkbox. It starts unchecked and remembers your last choice locally. Once enabled, you have four seconds to decline before it accepts a match.
- [Transparent wallpaper](recipes/wallpaper/README.md) shows a local video or image during loading and keeps the navigation and friends list translucent. Drop a file into `files/` and reload.

## Shortcuts

| Shortcut | Action |
|---|---|
| `F12` / `Ctrl + Shift + I` | Open standalone DevTools window |
| `Ctrl + Shift + R` | Reload lobby UI |
| Hold `Shift` on launch | **Safe Mode** (skip all plugins) |

<details>
<summary><strong>CLI, Configuration & Building on HexLoom (Rust / Source)</strong></summary>

### CLI

```powershell
hexloom.exe status [--json]  # Detected clients, install state, and CDP status
hexloom.exe install [dir]    # Install runtime and sync AI Skill
hexloom.exe uninstall [dir]  # Remove runtime cleanly (keeps plugins & config)
hexloom.exe restart-ux [dir] # Restart only client frontend UX (keeps login)
hexloom.exe open-plugins     # Open plugins folder
hexloom.exe copy-prompt      # Copy AI prompt to clipboard
hexloom.exe export-skill     # Sync bundled AI Skill & helper scripts
hexloom.exe licenses         # Print third-party license notices
```

### Configuration (`%LOCALAPPDATA%\HexLoom\hexloom.conf`)

```ini
cdp_port = 9222          # Local DevTools port (0 to disable)
hotkeys = true           # F12 / Ctrl+Shift+I / Ctrl+Shift+R
auto_devtools = false    # Open F12 automatically on launch
optimized_client = true  # Reduce throttling and resolve .. in absolute local CEF cache paths to avoid storage retries
super_potato = false     # Turn off UI animations
backdrop = none          # Windows 11 backdrop: none / mica / acrylic / tabbed
# plugins_dir = C:\path\to\plugins
```

### Integrating from Rust or Other Tools

- **CLI + JSON**: Call `hexloom.exe status --json` / `install` / `uninstall` / `restart-ux` from any language.
- **Rust library (`crates/hexloom-host`)**: Add as a Git dependency to reuse client discovery, install/uninstall, config, CDP checks, and UX restart with zero `libclang` or CEF header requirements.

### Building from Source

```powershell
# Windows MSVC (Rust + LLVM libclang + Windows SDK + CEF 5359 headers in third_party/cef)
cargo build --locked --release --target x86_64-pc-windows-msvc -p hexloom-entry-version
Copy-Item target\x86_64-pc-windows-msvc\release\version.dll dist\version.dll -Force
cargo build --locked --release --target x86_64-pc-windows-msvc -p hexloom-app
```

```bash
# Linux / WSL2 cross-compile (auto-fetches pinned CEF 5359 headers if missing)
./scripts/build.sh
```

</details>

## Disclaimer & License

- **Independent project**: HexLoom is not affiliated with, endorsed by, or sponsored by Riot Games or Tencent.
- **UI-layer only**: Runs strictly inside the League Client CEF UI—never modifies game match executables or anti-cheat components. Use third-party UI tools at your own discretion, and turn off the local AI connection (`127.0.0.1:9222`) when not actively using it.
- **GPL-3.0**: Licensed under [GNU GPL v3.0](LICENSE) (`GPL-3.0-only`). Private modifications are free to use; any redistributed derivative work incorporating HexLoom must also remain open source under GPL-3.0. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for third-party attributions.
