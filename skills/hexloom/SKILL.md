---
name: hexloom
description: Develop, theme, and debug League of Legends Client (LCU) customizations with HexLoom. Use when creating or modifying LCU CSS themes, live wallpapers, JavaScript utility plugins, inspecting live client DOM/Shadow DOM over CDP, or querying live LCU REST API specs and WAMP events.
---

# HexLoom Agent Skill

Use this skill when creating or modifying League Client (LCU) themes, live wallpapers, or JavaScript utility plugins on top of **HexLoom**.

## 1. Core Principles

- **Standard Web First**: Write plain CSS and standard ES Modules. No bundler or proprietary SDK is required.
- **Inspect Live Client First**: Prefer querying the running client directly before guessing DOM selectors, routes, or JSON shapes. Use `scripts/cdp.py` for live DOM/Shadow DOM inspection and `scripts/dump_lcu_help.py` to pull the patch-exact API spec directly from the client's built-in `POST /help?format=Console` endpoint.
- **Zero-Conflict Discipline**:
  - Prefix every injected DOM element and style selector with a unique `data-hl="<plugin-name>"` attribute.
  - Never overwrite `document.dispatchEvent`, `Element.prototype.attachShadow`, or open duplicate WAMP WebSockets directly—always import the shared bus from `https://plugins/__hexloom/lcu.js`.
  - Never modify game binary files (`Game\`) or touch anti-cheat processes. Stay strictly inside the CEF UI layer (`plugins/`).

## 2. Plugin Directory & Hot-Reload Layout

Default plugins root: `%LOCALAPPDATA%\HexLoom\plugins` (configurable in `%LOCALAPPDATA%\HexLoom\hexloom.conf`).

```text
plugins/
├── my-theme/
│   ├── theme.css       # Auto-loaded & hot-reloaded (~1s polling while lobby is visible)
│   └── bg.mp4          # Served with HTTP Range (206) streaming at https://plugins/my-theme/bg.mp4
├── auto-accept/
│   ├── preload.js      # Optional early ESM for RCP hooks, no DOM assumptions
│   └── index.js        # Auto-loaded ES Module; optional `export default ({ lcu }) => ...`
└── .quick-start/       # Temporarily disabled project
```

- **Temporary disable** — Add a leading dot to a project directory or single file directly under `plugins/` (e.g. `quick-start/` → `.quick-start/` or `theme.css` → `.theme.css`). Remove the dot to restore it. The `_` prefix also works. Leave files inside a project in place.
- **CSS files** (`*.css` at root or `theme.css` / `style.css` / `index.css` in a subfolder) hot-reload automatically in place (~1s polling while the lobby is visible and not in-game).
- **Early loading** is automatic for CSS and opt-in for JS via `preload.js` in a subfolder. Register RCP hooks synchronously and check the return value of `preInit`. The DOM may not exist yet. Early modules start independently and can race client initialization, other plugins and first paint. Keep early CSS small and scope it with `:root:has(link[data-hl="my-theme/theme.css"])`. Regular JS entries wait for DOM readiness. Both phases have identical permissions.
- **JS files** (`*.js` / `*.mjs` at root or `preload.js` / `index.js` in a subfolder) run as ES Modules once on page load. After adding, editing, disabling, or re-enabling JS, **reload the page** (`Ctrl+Shift+R` or `python scripts/cdp.py reload`). Renaming alone leaves running scripts active.
- **Safe Mode**: Holding `Shift` while League Client UX starts skips all user plugins while keeping F12 and CDP online.

### One project per directory

A directory needs no manifest. Use relative ESM imports for helper modules and `new URL('./asset.png', import.meta.url)` for local assets. Both entry points receive the same frozen context. Its `id` is the directory name (or the full filename for a legacy root file). Separate projects start independently. `index.js` waits for DOM readiness and its own `preload.js` to finish. If preload fails or exceeds 10 seconds, that project's index is skipped. A timeout cannot stop already running JS. Avoid synchronous heavy work, since the renderer is shared.

Prefer `lcu.rcp.preInit/postInit` for lifecycle notifications and the shared bus for events. If a client method must be intercepted, use the context's `hook` instead of overwriting it. For example, to log the next Home invocation once:

```js
export default function ({ id, lcu, hook }) {
  lcu.rcp.postInit('rcp-fe-lol-navigation', nav => {
    const remove = hook(nav, 'showHome', (next, ...args) => {
      remove();
      console.info(id, 'Home requested');
      return next(...args);
    });
  });
}
```

Each target method has one wrapper. Registered handlers run in ascending ID order, then registration order within a project. `next(...args)` preserves the receiver and forwards once. Omitting it intentionally stops the chain. Remove only your own handler. Use `id` for `data-hl` values and Shadow CSS keys. The shared document is not a sandbox. Avoid direct method replacement and overlapping selectors. A single wallpaper or startup destination needs one owner.

## 3. Shared Conflict-Free Bus (`https://plugins/__hexloom/lcu.js`)

```js
import { rcp, onEvent, onGameflowPhase, shadowCss, wallpaper } from 'https://plugins/__hexloom/lcu.js';
```

- `onGameflowPhase(cb)`: Immediately emits current phase (`None`, `Lobby`, `Matchmaking`, `ReadyCheck`, `ChampSelect`, `InProgress`, `EndOfGame`, ...) and streams changes over the shared WAMP socket.
- `onEvent(uriOrTopic, cb)`: Subscribe to any LCU JSON API event (e.g. `'/lol-champ-select/v1/session'`). Returns an unsubscribe function.
- `rcp.preInit(name, cb)` / `rcp.postInit(name, cb)` / `rcp.whenReady(name)`: Hook built-in LCU frontend modules cleanly without polling.
- `shadowCss.set(id, cssText)` / `shadowCss.remove(id)`: Inject Constructable Stylesheets into existing and future Shadow Roots (navigation bar, scrollbars, video widgets).
- `wallpaper.set({ url, opacity, blur, dimInChampSelect, pauseInGame })` / `wallpaper.clear()`: Mount a persistent bottom-layer image/video wallpaper that automatically pauses during `InProgress` for zero in-game FPS impact.

### HTTPS modules

Use native browser ESM. Keep a local entry in `plugins/` for discovery. A one-line `plugins/example/index.js` can forward the default export of a hosted plugin:

```js
export { default } from 'https://cdn.example.org/demo/v1/index.js';
```

Replace the example URL with a trusted, versioned module. Its default function receives the local project's context and ID. Relative imports inside that module resolve against its own URL. Only JavaScript modules are imported. Keep auto-loaded CSS in the local plugin folder.

For a dependency, use `import { format } from 'https://cdn.example.org/demo/v1/format.js'` or `await import(url)` on demand. Use browser-ready ESM with a JavaScript MIME type and CORS permission for the client origin throughout the import graph. Bare package names require bundling or an ESM CDN. Remote code runs with the same access as local plugins. Bundle critical dependencies locally and avoid network waits before early RCP hooks.

### Plugin management

The launcher accepts dropped JS, MJS, CSS, project folders and ZIP bundles. Preview and confirm before importing. New plugins are disabled until enabled in the client under **Manage plugins**. Management uses the existing filename prefix, works even without a menu registration, and requires one page reload after JS changes. A feature toggle registered with `menu.toggle` is independent of this switch.

A bare `plugins/hello.js` is a complete plugin. Its top-level code runs once as an ES module on reload, even without exports. Export a default initializer only if you need the context. Importing this file stages `.hello.js`, which becomes `hello.js` when enabled.

Use optional leading comments in the entry file. Omit any field. The ID always comes from the filename or directory. Use one `/* @name ... */` comment per field in CSS.

```js
// @name Quick start
// @description Open the mode picker when idle.
// @version 1.0.0
```

**Publishing**. Local overrides and standalone files need no metadata. For a [subscribable repository](https://github.com/Cloud370/HexLoom-Plugin-Template), include `@version X.Y.Z` on the first recognized entry and bump it for any package change. Put an optional `@author` in the same header. Use **Manage plugins → Get plugins** for signed official recipes or configured sources. Never replace a user's local plugin to resolve a name conflict. Subscription settings live in `hexloom.conf`, separately from plugin storage. See the [registry guide](https://github.com/Cloud370/HexLoom/blob/main/docs/registry.md).

### Optional menu entry

For scrolling lists, use the Settings component `lol-uikit-scrollable` with `overflow-masks="enabled"`, auto height and a maximum height. Call `updateScrollableAttributes?.()` after replacing rows to refresh the native edge fades.

The panel keeps the plugins folder and Restart UX in the first row. Only the plugin list scrolls. Register one entry per project from either entry point. The following standalone file illustrates `menu.action`. CSS already reloads automatically, so this example only lives here.

```js
export default function ({ menu }) {
  menu.action('Reload CSS', () => window.HexLoom.reloadCss());
}
```

Each registration returns an unregister function. A later registration for the same project replaces the previous one. Calling an old unregister function leaves the new entry intact.

For a switch or a custom panel, choose one of these alternatives inside your initializer.

```js
// An independent switch. Return the save promise so a rejection restores the switch.
const enabled = await storage.get('enabled', false);
menu.toggle('Enabled', enabled, value => storage.set('enabled', value));

// Open another panel. Return a close function to dismiss it when HexLoom reopens.
menu.panel('Appearance', () => {
  sidebar.append(panel);
  return () => panel.remove();
});
```

Pass a synchronous getter instead of a boolean when another control can change the same setting, e.g. `menu.toggle('Auto accept', () => enabled, setEnabled)`. The panel reads it on open. Keep persistent state in the plugin. The original `menu(label, open)` is an alias for `menu.panel`. Users can reopen the hidden panel with Alt + H or by right-clicking the client version.

### Plugin settings

Both entry points receive the same `storage` in their context. Use it for small JSON preferences that should survive UX restarts. Keep temporary selections and timers in memory.

```js
export default async function ({ storage }) {
  const input = document.querySelector('#my-plugin-enabled');
  if (!input) return;
  input.checked = await storage.get('enabled', false);
  input.onchange = () => storage.set('enabled', input.checked).catch(console.warn);
}
```

Keys are nonempty strings. A missing key returns the fallback (default `undefined`). Stored `false`, `0`, `null` and empty strings are preserved. Pass JSON values and call `set` to save changes. Operations run in call order within one project. Read and write failures reject the promise. Handle failures before enabling automatic actions.

The loader reads the client's installation settings on first use and caches them for this page. The project ID (folder name or root filename including extension) scopes the keys. Renaming changes the ID. Accounts on the same installation share settings. Plugins share a page, so keep secrets out of storage. Existing plugins must opt in and migrate their own legacy keys. Update the HexLoom runtime and restart UX before using recipes that require `storage`.

### Optional local files

The initializer can use `{ files }` without a manifest. `await files.list()` returns a sorted array of `{ name, url }` for files directly inside the project's `files/` folder. Read with `fetch(url)` or assign the URL to a media element. Filter types in the plugin. No recursion, writing or arbitrary system paths. Dot and underscore prefixes are skipped. Only call `await files.choose()` on user action. It shows a Windows folder chooser and returns the new list, or null on cancellation. If access fails, keep the current content. The selected directory persists in `hexloom.conf` under `files_dir.<project-id>`. Choose a dedicated folder. Other plugins share the same page and can read these files. Do not use it for secrets.

## 4. Live LCU API Spec & CDP Workflow

Ensure HexLoom is installed and League Client is open (`cdp_port = 9222` in `hexloom.conf`). Scripts require Python 3.10+ (zero external packages) and live in `scripts/` inside your installed Skill folder (`%LOCALAPPDATA%\HexLoom\skills\hexloom\scripts\`, or `skills/hexloom/scripts/` in the source repo).

### Discover & Inspect Live LCU API Specs Directly

You can pull exact routes and schemas straight from the running client before writing `fetch('/lol-...')` or `onEvent(...)` calls:

```bash
# 1. Search REST routes (METHOD /url), WebSocket events, and types by keyword
python3 scripts/dump_lcu_help.py --search champ-select
python3 scripts/dump_lcu_help.py --search /lol-lobby/

# 2. Print the full request/response schema (HTTP method, URL, parameters, nested structs & enums)
#    Accepts a function name, a REST URL path starting with `/`, an event, or a type name
python3 scripts/dump_lcu_help.py --describe /lol-champ-select/v1/session
python3 scripts/dump_lcu_help.py --describe PatchLolChampSelectV1SessionActionsById
python3 scripts/dump_lcu_help.py --describe TeamBuilderDirect-ChampSelectSwapContract

# 3. Optional: export the entire live route index (.md) or raw full spec (.json)
python scripts/dump_lcu_help.py ./lcu-api.md
python scripts/dump_lcu_help.py ./lcu-api.json
```

### Fast Debugging & Iteration Ladder

Prefer the lightest reload step that fits your edit so DevTools and client state stay intact:

1. **CSS edits (instant, zero reload)**: Wait ~1s for automatic hot-reload, or force an immediate pull with `python scripts/cdp.py eval "await window.HexLoom.reloadCss()"`.
2. **JS edits & live prototyping (sub-second, keeps DevTools open)**: Test snippets directly with `cdp.py eval`; after saving JS changes to `plugins/`, run **`python scripts/cdp.py reload`** (in-page `Page.reload` with `ignoreCache: true`) instead of restarting UX.
3. **Full UX restart** — Use `python scripts/cdp.py restart-ux` for runtime config or DLL changes, renderer recovery, or measuring a full UX startup.

For startup comparisons, keep DevTools and the initial lobby state the same across runs. Time from the restart request until the user can select a mode when idle, or until teammates and ready states are visible in an existing lobby and the controls respond. Record these scenarios separately. DOM creation, loading screen dismissal, and CPU usage alone cannot establish that the client is usable.

```bash
# 1. Inspect viewport, layers, active screens, and loaded HexLoom manifest
python scripts/cdp.py inspect-dom

# 2. Evaluate any JS or test an LCU REST endpoint inside the client (top-level await supported)
python scripts/cdp.py eval "await fetch('/lol-gameflow/v1/gameflow-phase').then(r => r.json())"

# 3. Hard-reload the page in place after editing JS plugins (fast; keeps DevTools open)
python scripts/cdp.py reload

# 4. Capture screenshot for visual verification
python scripts/cdp.py screenshot ./lcu.png

# 5. Restart the frontend UX while preserving login
python scripts/cdp.py restart-ux
```

See [references/LCU_MAP.md](references/LCU_MAP.md) for the client's 5-layer viewport anatomy, Shadow DOM hosts, CN Tencent iframe notes, and common starting endpoints.
