<h1 align="center"><img src="assets/hexloom-icon.svg" width="34" alt="" /> HexLoom</h1>

<p align="center">
  免费开源的英雄联盟客户端定制工具，支持动态壁纸、CSS 主题和 JavaScript 插件。<br>
  <a href="https://github.com/Cloud370/HexLoom/releases/latest"><strong>下载 Windows 版</strong></a> · <a href="#快速开始">快速开始</a> · <a href="#示例插件recipes">示例插件</a> · <a href="README.en.md">English</a>
</p>

<img src="assets/hero.png" width="100%" alt="HexLoom 启动器与使用动态壁纸的英雄联盟大厅" />

<details>
<summary><strong>查看界面细节</strong> · 快捷面板、外观、自动接受和启动器</summary>

#### 客户端快捷面板

点击好友栏底部的 HexLoom 图标，首排就能打开插件目录或重启 UX。下方的「自动接受」和「外观」由示例插件提供。

<p align="center">
  <img src="assets/quick-panel.png" alt="快捷面板的常用操作、自动接受开关和外观入口" />
</p>

#### [外观菜单](recipes/wallpaper/README.md)

在快捷面板中点「外观」，选择本地壁纸文件夹，按需显示头像框、旗帜、聊天和邀请面板。

<p align="center">
  <img src="assets/appearance.png" alt="外观菜单中的壁纸选择、房间开关和旗帜说明" />
</p>

#### [自动接受](recipes/auto-accept/README.md)

「寻找对局」上方的开关会记住上次选择。找到对局后有 4 秒可以手动拒绝，或点「本次手动」跳过一次。

<p align="center">
  <img src="assets/auto-accept.png" alt="寻找对局上方的自动接受开关和悬停说明" />
</p>

#### HexLoom 启动器

复制 AI 提示词、打开插件目录、重启 UX，三个常用操作都在同一排。

<p align="center">
  <img src="assets/screenshot.png" alt="HexLoom 启动器的三个常用操作和四个选项" />
</p>

</details>

## 为什么用 HexLoom

- **单文件启动器**：无需安装 Node.js、Electron 或 WebView2；不写注册表，不碰对局游戏文件，随时一键彻底卸载。
- **一句话让 AI 帮你改客户端**：一键复制提示词给 Codex / DSH / OpenCode，AI 可直接查看运行中的大厅界面与接口，帮你写主题、设动态壁纸或做小功能。
- **写插件就像写普通网页**：纯 CSS 改完秒级热生效，JS 支持标准 ES Module；内置共享 LCU 事件总线与本地视频动态壁纸（进游戏自动暂停，不影响帧率）。
- **国服 WeGame / 外服全支持**：自动识别客户端目录，自带 F12 调试窗口、安全模式（按住 `Shift` 启动）和一键重启客户端界面（不掉登录）。
- **公开可验证构建**：所有 Release 均由 GitHub Actions 从源码自动编译，附带 `SHA256SUMS.txt` 与构建溯源验证（`gh attestation verify hexloom.exe --owner Cloud370`）。

## 快速开始

### 方式一：复制给 AI 自动安装

直接复制下面这段发给 Codex / DSH / OpenCode 等 AI 工具：

```text
帮我从 https://github.com/Cloud370/HexLoom/releases 下载并安装 HexLoom（顺手校验下 SHA256SUMS.txt），运行 `hexloom.exe install` 部署到英雄联盟客户端。
```

### 方式二：手动安装（30 秒搞定）

1. 从 [Releases](https://github.com/Cloud370/HexLoom/releases) 下载 **`hexloom.exe`** 并双击打开。
2. 点击 **安装到英雄联盟**，然后启动（或重启一次）英雄联盟客户端。
3. 点击 **复制 AI 提示词**，粘贴到 AI 工具，在末尾补充需求。提示词只写一次 HexLoom 根目录，外部插件目录保留完整路径。需要实时调试时，开启 **允许 AI 连接客户端**。
   - “把大厅改成干净的极简暗色主题，隐藏多余推广卡片”
   - “把 `D:\wallpapers\bg.mp4` 设为大厅动态壁纸，进游戏自动暂停”
   - “在大厅左下角加一个小标签，实时显示当前大厅/选人阶段”

首次成功加载后，HexLoom 会在空闲大厅或房间显示一次带 Logo 的欢迎通知。匹配、选人和对局中会推迟显示。记录由同一客户端安装下的账号共享，刷新、重启或升级不会重复弹出。安全模式下不显示。

HexLoom 优先识别正在运行的大厅。客户端未运行时，优先选择游戏本体和客户端齐全的目录，再依次参考上次选择、腾讯或 Riot 的安装记录和常用路径。多份安装无法区分时，点击「选择文件夹」指定游戏根目录、`Game` 或 `LeagueClient`，也可以启动大厅后切回 HexLoom。手动选定的目录在本次使用期间优先。

「常用」保留复制 AI 提示词、打开插件目录和重启 UX。点击这一栏右侧的「打开数据目录」，可以找到 `skills/hexloom/`、`hexloom.conf` 和 `hexloom.log`。

点击好友栏底部版本号旁的 HexLoom 图标打开快捷面板。首排是「插件目录」和「重启 UX」，第二排是「数据目录」和「复制 AI 提示词」。重启会让客户端窗口短暂消失，面板只在空闲或房间阶段执行重启。插件操作、开关和面板入口都在下方，只有插件列表会滚动。取消勾选「显示入口」可隐藏图标。按 `Alt + H` 或右键点击版本号重新打开，关闭 `hotkeys` 后仍可使用右键。

**升级后如何核对版本？** 替换运行库并重启 UX 后，按 `Alt + H` 查看快捷面板顶部的版本号。升级会保留手动安装的插件。v2.0.x 的壁纸插件仍会在好友栏底部单独显示「外观」按钮。

**v2.1.0 进入选人时卡死怎么办？** 请[升级到 v2.1.1](https://github.com/Cloud370/HexLoom/releases/tag/v2.1.1) 或更高版本并重启 UX。此修复无需更新插件。暂时无法升级时，可在排队前打开快捷面板，取消勾选「显示入口」。

### 导入与管理插件

单个脚本直接放在 `plugins/hello.js` 就能加载，按 `Ctrl + Shift + R` 刷新即可。无需目录、文件头或配置清单。拖入单个 JS 也会保留单文件形式。

把 JS、MJS、CSS、插件文件夹或 ZIP 拖到 **HexLoom 启动器窗口**。核对预览里的插件名后确认导入。新插件默认关闭，重名项会标出并跳过。仅启用可信来源的插件。

在客户端打开 **HexLoom → 插件管理**，勾选要加载的插件，点「完成」返回。这里也能管理没有快捷操作的插件。比如「自动接受」的日常开关只控制是否接收对局，管理页的开关控制整个插件。纯 CSS 自动更新，改动多个 JS 插件后只需点一次「刷新客户端」。

每批最多 2,048 项、解压后合计 128 MiB，目录深度最多 24 层。ZIP 支持存储和 Deflate，拒绝加密条目、链接和越界路径。大视频建议通过「外观」选择外部目录。

打包单个项目时可直接压缩项目目录，或把入口文件放在 ZIP 根目录（使用压缩包文件名作为项目名）。打包多个项目时，每个项目放一个子目录，也可同时放独立脚本和样式。可选的[文件头注释](skills/hexloom/SKILL.md#plugin-management)用于显示名称、版本和说明。

### 从仓库获取插件

从 v2.1.0 起，在 **插件管理 → 获取插件** 里按需安装官方示例，返回后勾选启用。已有本地插件会保留。默认不联网检查更新。

用[模板仓库](https://github.com/Cloud370/HexLoom-Plugin-Template) 发布自己的插件，或通过「配置来源」订阅他人维护的仓库。GitHub 加速前缀、HTTP 代理、静态镜像和按来源自动更新见[订阅与发布指南](docs/registry.md)。

### 临时禁用插件

在 `plugins/` 下给插件名加一个点，例如把 `quick-start/` 改成 `.quick-start/`，整个插件就会被跳过。单文件插件同样适用，例如 `theme.css` 改成 `.theme.css`。去掉点即可恢复。原有的 `_` 前缀仍然有效。

- **纯 CSS 插件**在大厅可见且未进入对局时，改名或保存后约 1 秒自动生效。
- **含 JS 的插件**在停用、恢复或修改 JS 后，按 `Ctrl + Shift + R` 刷新大厅即可，无需重启客户端。仅改名不会停止已运行的脚本。

### 每个插件一个目录

把项目放到 `plugins/你的插件名/`，无需清单或优先级设置。CSS 尽早加载。`preload.js` 可选，用于提前注册 RCP 钩子，此时 DOM 可能还不存在。`index.js` 等待 DOM 就绪和本目录的预加载成功。不同目录独立启动，预加载失败或超时只跳过本目录的后续入口。根目录的单文件插件仍可用。

两个 JS 入口的默认导出共享 `{ id, lcu, hook, files, storage, menu }`。用目录名 `id` 区分 DOM 标记和 Shadow CSS。优先用 `lcu.rcp` 和事件订阅。需要拦截同一个方法时，用 `hook(target, method, handler)` 串接，按插件 ID 排序，返回值可单独解除该钩子。调用 `next(...args)` 交给下一个处理器，省略它会截断调用。见 [插件指南](skills/hexloom/SKILL.md)。

插件共用页面和权限。直接修改全局属性、宽泛的 CSS 选择器或多个插件同时接管同一界面仍可能冲突。早加载不保证早于首帧或特定客户端模块。安全模式会跳过所有用户插件。

### 插件可以使用什么

| 需要的能力 | 用法 |
|---|---|
| 样式与资源 | 目录中的 `theme.css`、`style.css` 或 `index.css` 自动加载。随插件分发的静态资源用 `new URL('./bg.jpg', import.meta.url).href`。 |
| URL 模块 | 用原生 `import` 引入 HTTPS 依赖，或用一行本地入口[加载远程插件](#通过-url-加载插件)。 |
| 原生界面 | 直接创建客户端提供的自定义元素。下拉框、按钮、勾选框与悬停说明见[原生组件用法](recipes/wallpaper/README.md#原生组件用法)。 |
| 生命周期与事件 | `lcu.rcp` 监听模块初始化，`lcu.onGameflowPhase` 和 `lcu.onEvent` 订阅状态变化。卸载时调用订阅返回的函数。 |
| 组件内部样式与背景 | `lcu.shadowCss.set/remove` 管理 Shadow DOM 样式，`lcu.wallpaper.set/clear` 使用共享背景层。 |
| 快捷面板 | 每个插件任选一种入口。`menu.action(名称, 操作)`、`menu.toggle(名称, 当前值, 处理函数)` 或 `menu.panel(名称, 打开函数)`。见[菜单示例](skills/hexloom/SKILL.md#optional-menu-entry)。 |
| 插件设置 | `await storage.get('enabled', false)` 读取开关，`await storage.set('enabled', true)` 保存。按插件 ID 区分，重启 UX 后仍保留。同一客户端安装下的账号共享设置。 |
| 用户文件 | `await files.list()` 返回按文件名排序的 `{ name, url }` 数组。用户点击按钮时调用 `await files.choose()`，选定后返回新列表，取消返回 `null`。 |

两个入口共用一份设置，首次读写时才访问客户端安装设置。键为非空字符串，值为小型 JSON 数据。只有键不存在时才返回默认值，读写失败会拒绝 Promise。改名后使用新的插件 ID。已有插件需主动迁移旧键，参见[自动接受示例](recipes/auto-accept/index.js)。请勿保存敏感信息。

默认读取 `plugins/<目录名>/files/` 的第一层普通文件。文件类型由插件筛选，文本用 `fetch(url)` 读取，音视频支持 Range 分段请求。不会递归读取子目录或跟随文件符号链接，忽略以 `.` 或 `_` 开头的名字。按需读取，无后台扫描。目录读取失败时应保留当前内容。

Windows 选择器记住每个插件最近选择的本地固定磁盘目录。配置保存在 `%LOCALAPPDATA%\HexLoom\hexloom.conf` 的 `files_dir.<目录名>`。删除该行并重启 UX 可恢复默认目录。接口只读，不会改动用户文件。插件共享同一客户端环境，**请选择专用目录，避免包含隐私资料**。

### 通过 URL 加载插件

把以下一行放在 `plugins/demo/index.js` 中，将示意地址替换为可信的版本化模块地址，再按 `Ctrl + Shift + R`。

```js
export { default } from 'https://cdn.example.org/demo/v1/index.js';
```

远程模块默认导出的函数会收到本地 `demo` 的插件上下文，设置和文件目录仍按 `demo` 区分。模块里的相对导入以它自己的 URL 为基准。需要自动加载的 CSS 仍放在本地目录。

只用外部依赖时，可在自己的入口里写 `import { format } from 'https://cdn.example.org/demo/v1/format.js'`，或在用到时 `await import(url)`。整个依赖链都要提供浏览器可用的 ES 模块、正确的 JavaScript MIME 类型和允许跨域读取的响应头。远程代码与本地插件权限相同。建议固定版本，启动必需的依赖随插件分发，避免等待网络。

## 示例插件（Recipes）

示例可独立使用。要在快捷面板里使用自动接受和壁纸，请先安装支持 `storage` 和 `menu` 的 HexLoom 并重启 UX。将所需目录原样复制到 `%LOCALAPPDATA%\HexLoom\plugins\`，按 `Ctrl + Shift + R` 加载。

- [快速启动（实验性）](recipes/quick-start/README.md) 用 `preload.js` 提前准备首屏。空闲时直达模式选择，有房间就回房间，点击主页才加载活动。
- [自动接受](recipes/auto-accept/README.md) 用 `index.js` 在房间里添加原生复选框。首次默认关闭，之后记住上次选择。勾选后找到对局会等待 4 秒，期间仍可手动拒绝。
- [透明动态壁纸](recipes/wallpaper/README.md) 在加载时显示本地图片或视频，让顶栏和好友栏透出背景。放入文件后刷新即可。

## 快捷键

| 操作 | 效果 |
|---|---|
| `Alt + H` | 打开或收起 HexLoom 面板 |
| `F12` / `Ctrl + Shift + I` | 打开独立 DevTools 调试窗口 |
| `Ctrl + Shift + R` | 刷新大厅页面 |
| 启动客户端时按住 `Shift` | **安全模式**（跳过所有插件） |

<details>
<summary><strong>命令行、配置文件与二次开发 / 源码构建</strong></summary>

### 命令行（可选）

```powershell
hexloom.exe status [--json]  # 查看客户端状态与 CDP 连接（支持 JSON 输出）
hexloom.exe install [dir]    # 安装运行库并同步 AI Skill
hexloom.exe uninstall [dir]  # 干净卸载（保留插件与配置）
hexloom.exe restart-ux [dir] # 仅重启客户端界面 UX（保留登录态）
hexloom.exe open-plugins     # 打开插件目录
hexloom.exe copy-prompt      # 复制 AI 提示词到剪贴板
hexloom.exe export-skill     # 导出/更新内置 AI Skill 与脚本
hexloom.exe licenses         # 查看第三方开源许可证声明
```

### 配置文件（`%LOCALAPPDATA%\HexLoom\hexloom.conf`）

```ini
cdp_port = 9222          # 本地调试端口，设为 0 关闭
hotkeys = true           # F12 / Ctrl+Shift+I / Ctrl+Shift+R / Alt+H
auto_devtools = false    # 启动客户端时自动打开 F12
optimized_client = true  # 减少后台降频，化简 CEF 本地缓存绝对路径中的 ..，避免存储初始化重试
super_potato = false     # 关闭界面动画
backdrop = none          # Windows 11 窗口材质：none / mica / acrylic / tabbed
# plugins_dir = C:\path\to\plugins
```

### 基于 HexLoom 二次开发

- **CLI + JSON**：任意语言均可直接调用 `hexloom.exe status --json` / `install` / `uninstall` / `restart-ux`。
- **纯 Rust 宿主库（`crates/hexloom-host`）**：直接通过 Git 依赖引入，即可复用客户端发现、安装卸载、配置管理、CDP 探测与重启 UX，不依赖 `libclang` 或 CEF 头文件。

### 本地源码编译

```powershell
# Windows 原生 MSVC（需 Rust、LLVM libclang、Windows SDK 与 third_party/cef 下的 CEF 5359 头文件）
cargo build --locked --release --target x86_64-pc-windows-msvc -p hexloom-entry-version
Copy-Item target\x86_64-pc-windows-msvc\release\version.dll dist\version.dll -Force
cargo build --locked --release --target x86_64-pc-windows-msvc -p hexloom-app
```

```bash
# Linux / WSL2 交叉编译（缺少 CEF 头文件时会自动拉取固定版本）
./scripts/build.sh
```

</details>

## 免责声明与开源协议

- **非官方项目**：HexLoom 为独立开源社区项目，与 Riot Games、腾讯及其关联公司无任何隶属或背书关系。
- **仅作用于大厅界面**：仅运行于客户端 CEF UI 层，不修改对局游戏文件，不碰反作弊组件。使用第三方界面工具请自行评估风险；不需要调试或 AI 协作时，建议关闭本地连接开关（`127.0.0.1:9222`）。
- **GPL-3.0 协议**：本项目依据 [GNU GPL v3.0](LICENSE)（`GPL-3.0-only`）开源。个人私下修改可自由使用；任何对外二次分发或包含 HexLoom 的衍生软件均须以相同 GPL-3.0 协议完整开源。第三方组件声明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
