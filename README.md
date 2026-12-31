<div align="center">
  <img src="assets/hexloom-icon.svg" width="76" height="76" alt="HexLoom" />
  <h1>HexLoom</h1>
  <p>免费开源、不到 1 MB 的英雄联盟客户端插件工具</p>
  <p>
    <strong>简体中文</strong> · <a href="README.en.md">English</a> · <a href="LICENSE">GPL-3.0</a>
  </p>
</div>

---

**HexLoom** 是一个用 **Rust** 编写的轻量级英雄联盟客户端定制工具——支持主题美化、本地动态壁纸和 JS 插件，并专门为 AI 编程助手打通了开箱即用的协作体验。

<p align="center">
  <img src="assets/screenshot.png" width="380" alt="HexLoom 界面预览" />
</p>

## 为什么用 HexLoom

- **不到 1 MB 单文件**：无需安装 Node.js、Electron 或 WebView2；不写注册表，不碰对局游戏文件，随时一键彻底卸载。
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
3. 想让 AI 帮你定制界面？保持 **允许 AI 连接客户端** 开启，点击 **复制 AI 提示词** 粘贴给你的 AI 工具，直接说出想法：
   - “把大厅改成干净的极简暗色主题，隐藏多余推广卡片”
   - “把 `D:\wallpapers\bg.mp4` 设为大厅动态壁纸，进游戏自动暂停”
   - “在大厅左下角加一个小标签，实时显示当前大厅/选人阶段”

### 临时禁用插件

在 `plugins/` 下给插件名加一个点，例如把 `quiet-start/` 改成 `.quiet-start/`，整个插件就会被跳过。单文件插件同样适用，例如 `theme.css` 改成 `.theme.css`。去掉点即可恢复。原有的 `_` 前缀仍然有效。

- **纯 CSS 插件**在大厅可见且未进入对局时，改名或保存后约 1 秒自动生效。
- **含 JS 的插件**在停用、恢复或修改 JS 后，按 `Ctrl + Shift + R` 刷新大厅即可，无需重启客户端。仅改名不会停止已运行的脚本。

### 每个插件一个目录

把项目放到 `plugins/你的插件名/`，无需清单或优先级设置。CSS 尽早加载。`preload.js` 可选，用于提前注册 RCP 钩子，此时 DOM 可能还不存在。`index.js` 等待 DOM 就绪和本目录的预加载成功。不同目录独立启动，预加载失败或超时只跳过本目录的后续入口。根目录的单文件插件仍可用。

两个 JS 入口的默认导出共享 `{ id, lcu, hook }`。用目录名 `id` 区分 DOM 标记和 Shadow CSS。优先用 `lcu.rcp` 和事件订阅。需要拦截同一个方法时，用 `hook(target, method, handler)` 串接，按插件 ID 排序，返回值可单独解除该钩子。调用 `next(...args)` 交给下一个处理器，省略它会截断调用。见 [插件指南](skills/hexloom/SKILL.md)。

插件共用页面和权限。直接修改全局属性、宽泛的 CSS 选择器或多个插件同时接管同一界面仍可能冲突。早加载不保证早于首帧或特定客户端模块。安全模式会跳过所有用户插件。

## 示例插件（Recipes）

直接把 [`recipes/`](recipes/) 里的示例放进插件目录（默认 `%LOCALAPPDATA%\HexLoom\plugins\`）即可生效：

- [quiet-start](recipes/quiet-start/preload.js) 延迟加载活动主页，空闲时在加载期间提前准备模式选择，已有房间时保留房间。CEF 缓存路径修复由默认开启的 `optimized_client` 提供，无需安装示例。
- [quick-load](recipes/quick-load/)（实验性）在房间成员和控件或模式卡片已就绪时直接显示原生页面。提前读取选人和精彩集锦的本地翻译。保留原生加载锁、排队和错误提示。复制整个目录即可试用，改名为 `.quick-load` 后刷新即可关闭。可与 `quiet-start` 分开使用。
- [`recipes/minimal-theme/theme.css`](recipes/minimal-theme/theme.css)：极简大厅 CSS 主题示例
- [`recipes/live-wallpaper/index.js`](recipes/live-wallpaper/index.js)：本地视频/图片动态壁纸（进游戏自动暂停）
- [`recipes/phase-indicator/index.js`](recipes/phase-indicator/index.js)：纯界面只读的大厅阶段小徽章

## 快捷键

| 操作 | 效果 |
|---|---|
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
hotkeys = true           # F12 / Ctrl+Shift+I / Ctrl+Shift+R
auto_devtools = false    # 启动客户端时自动打开 F12
optimized_client = true  # 减少后台降频，化简 CEF 本地缓存绝对路径中的 ..，避免存储初始化重试
super_potato = false     # 关闭界面动画
silent_mode = false      # 禁止客户端在后台强行置顶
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
