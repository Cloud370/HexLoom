# League Client (LCU) UI & API Architecture Map

Empirical map verified against live League Client (CEF 108 / Chromium 5359, including CN WeGame client).

## 1. The 5 Viewport Layers (`#rcp-fe-viewport-root`)

| Layer Selector | Typical Rect (1280×720) | Role |
| :--- | :--- | :--- |
| `.rcp-fe-viewport-main` | `1, 0, 1055, 719` | Active page container; switches child `.screen-root` via `display: block / none` |
| `.rcp-fe-viewport-persistent` | `1, 0, 1055, 718` | Persistent top navigation bar, PLAY button, persistent overlays |
| `.rcp-fe-viewport-sidebar` | `1056, 0, 223, 719` | Right-hand social / friends panel (`.social-plugin-home`) |
| `.rcp-fe-viewport-full-screen` | `1, 0, 1278, 719` | Fullscreen transitions, champion select, post-game |
| `.rcp-fe-viewport-overlay` | `1, 0, 1278, 719` | Modals, ready-check popup, settings dialog |

## 2. Stable Screen & Navigation Anchors

Prefer official `data-screen-name` attributes and top-level semantic classes over volatile Ember IDs:

- **Screen routing**: `.screen-root[data-screen-name="..."]`
  - `rcp-fe-lol-parties` (Play / Lobby / Queue selection)
  - `rcp-fe-lol-activity-center` (Home / Activity hub)
  - `rcp-fe-lol-champ-select` (Champion Select)
  - `rcp-fe-lol-collections` (Collection)
  - `rcp-fe-lol-loot` (Loot)
  - `rcp-fe-lol-store` (Store)
  - `rcp-fe-lol-postgame` (End of game)
- **Top navigation items**: `lol-uikit-navigation-item.main-navigation-menu-item`
  - Examples: `.menu_item_navbar_league`, `.menu_item_navbar_collection`, `.menu_item_navbar_loot`, `.menu_item_navbar_store`
- **Social sidebar**: `.rcp-fe-viewport-sidebar`, `.social-plugin-home`

## 3. CSS Variables & Shadow DOM

- LCU does **not** expose global color variables. `:root` only defines `--font-display`, `--font-body`, and minor layout vars.
- Key native UI widgets live inside **Shadow DOM** hosts (normal global CSS will not style inside them):
  - `lol-uikit-navigation-bar` / `lol-uikit-navigation-item`
  - `lol-uikit-scrollable`
  - `lol-uikit-video` / `lol-uikit-video-state-machine`
- Use `shadowCss.set(id, css)` from `https://plugins/__hexloom/lcu.js` to inject Constructable Stylesheets cleanly into both existing and future Shadow Roots.

## 4. CN (Tencent / WeGame) Client Differences

- The CN client renders activity home, store helpers, and promo backgrounds inside cross-origin `<iframe>` elements hosted on `https://lol.qq.com/` (e.g. `client/v3/index.html`, `client/client_lcu_bg.html`, `act/mall/loadData.html`).
- Parent-document CSS cannot style inside cross-origin iframes. For CN themes and live wallpapers, adjust container opacity/visibility on the parent wrapper or offer a user toggle.

## 5. Live LCU API Self-Introspection

HexLoom intentionally does **not** ship a version-locked LCU API wrapper. Any plugin running inside LCU already has **same-origin access** to the local backend:

1. **Direct REST calls**: call `fetch('/lol-...')` directly with zero extra auth headers.
2. **Real-time WAMP Events**: subscribe via `onEvent('/lol-...', cb)` or `onGameflowPhase(cb)` from `https://plugins/__hexloom/lcu.js`.
3. **Built-in Live API Schema (`POST /help?format=Console`)**:
   - Note: `/swagger/v2/swagger.json` and `/swagger/v3/openapi.json` return **404** on CN and many recent builds.
   - `POST /help?format=Console` and `POST /help?target=<Name>&format=Console` are natively built into every League Client backend and expose the live, patch-exact API specification directly from the running client: **1,400+ REST routes (`http_method` + `url` + parameter types + nested request/response struct fields & enums) and 700+ WebSocket events**.
   - Query live endpoints and schemas anytime with `scripts/dump_lcu_help.py`:
     ```bash
     # Search by keyword or URL prefix
     python3 scripts/dump_lcu_help.py --search champ-select
     python3 scripts/dump_lcu_help.py --search ready-check

     # Inspect full request/response schema for any endpoint, URL, event, or type
     python3 scripts/dump_lcu_help.py --describe /lol-champ-select/v1/session
     python3 scripts/dump_lcu_help.py --describe PatchLolChampSelectV1SessionActionsById
     python3 scripts/dump_lcu_help.py --describe TeamBuilderDirect-ChampSelectSession

     # Export full live route index (.md) or raw JSON spec (.json)
     python scripts/dump_lcu_help.py ./lcu-api.md
     ```

### High-Frequency Starting Endpoints
- `GET /lol-summoner/v1/current-summoner` — current summoner profile
- `GET /lol-gameflow/v1/gameflow-phase` — current phase (`None`, `Lobby`, `Matchmaking`, `ReadyCheck`, `ChampSelect`, `InProgress`, `EndOfGame`)
- `POST /lol-matchmaking/v1/ready-check/accept` — accept match ready check
- `GET /lol-champ-select/v1/session` — live champion select session
- `GET /lol-lobby/v2/lobby` — current party/lobby info
- `GET /lol-perks/v1/pages` — rune pages
- `GET /lol-chat/v1/friends` — friends list
- `POST /riotclient/kill-and-restart-ux` — restart frontend UX without losing login
