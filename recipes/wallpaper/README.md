# 透明动态壁纸

1. 把整个 `wallpaper` 目录复制到 HexLoom 的 `plugins` 目录。也可拖入启动器，在客户端「插件管理」勾选「动态壁纸」并刷新。
2. 在 [files](files/) 里放入 MP4、WebM、JPG、PNG 或 WebP 文件，或者在下一步通过「外观 → 选择文件夹」指定外部目录。视频推荐 H.264、1080p。
3. 首次安装后按 `Ctrl + Shift + R` 刷新大厅。以后增删文件只需点「外观 → 刷新」。临时停用可把目录改成 `.wallpaper` 后刷新大厅。

优先播放上次成功使用的文件。找不到时从文件名排序的第一项开始，播放失败会依次尝试下一项。加 `01-` 可以排到前面，加 `.` 或 `_` 可跳过。只读取这一层目录。空目录或全部无法播放时，保留客户端原有背景。

## 切换与开关

点击好友列表底部的 HexLoom 图标，选择「外观」即可切换壁纸和房间装饰。隐藏图标后可按 `Alt + H` 或右键点击版本号。勾选即可显示对应内容。鼠标悬停在面板内的选项上可查看说明。按 Esc 或点击外部收起，选择自动保存在本机。

| 房间选项 | 默认效果 |
|---|---|
| 房间头像框 | 隐藏所有成员的头像框 |
| 房间旗帜 | 隐藏所有成员头像后的旗帜 |
| 空位加号 | 隐藏邀请好友的加号，保留队伍站位 |
| 房间聊天 | 隐藏左下角的聊天记录和输入框 |
| 邀请与活动 | 隐藏右下角的邀请玩家和活动进度面板 |

快捷键示例只保留 `Alt + W` 切换下一张壁纸。输入文字或打开对话框时不响应。

好友栏的小队卡片使用透明背景。收起「游戏邀请」时，面板会裁剪超出高度的标题，避免和小队名称重叠。

[preload.js](preload.js) 负责媒体加载和切换，[panel.js](panel.js) 负责开关和原生组件内部样式，[theme.css](theme.css) 负责透明度、文字对比度和布局。

## 使用外部目录

在「外观」中点「选择文件夹」，通过 Windows 选择本地目录。取消会保留当前选择。选定后会刷新文件列表，并将路径保存到现有配置中，重启后继续使用。点「刷新」可以重新读取目录。

也可以在 `%LOCALAPPDATA%\HexLoom\hexloom.conf` 里加一行，再重启 UX。指定后只从这个目录读取，无需复制或改脚本。删除配置并重启即可恢复默认目录。

```ini
files_dir.wallpaper = "D:\Wallpapers"
```

仅指定专门存放公开壁纸的本地目录。启用后，客户端中的插件可通过 HexLoom 读取其中第一层的文件，壁纸示例只使用图片与视频。插件不写入此目录。

## 注册面板入口

[panel.js](panel.js) 使用 `menu.panel('外观', openPanel)`。点击时 HexLoom 先收起快捷面板，插件再打开原生外观控件。打开函数返回 `close`，重新打开快捷面板时可直接收起外观面板。

## 记住外观

`files.choose()` 负责记住目录。`storage` 在同一客户端安装下跨账号保存两项偏好，重启 UX 后继续使用。

- `file` 保存壁纸文件名。手动切换后，图片加载或视频开始播放时才更新。启动或刷新时按名称恢复，临时回退到其他文件不会覆盖原选择。
- `native` 保存要显示的原生元素名称数组。取消所有勾选时保存空数组。

首次读取时，如果没有对应设置，[preload.js](preload.js) 会从旧版 `localStorage` 导入仍可用的记录。[panel.js](panel.js) 的开关直接调用 `storage.set('native', [...native])`。其他插件可以使用相同的键名。

## 显示范围

加载动画和房间共用同一张壁纸。顶栏、好友栏使用透明底色，文字和控件保持清晰。生涯页为英雄原画保留独立底色。进入游戏时暂停视频。此示例不含素材，请先安装支持 `files`、`storage` 和 `menu` 的 HexLoom 并重启 UX。

## 原生组件用法

这个示例只依赖 HexLoom 注入的上下文和客户端已有的组件。另一个插件可以直接用同样的写法，不必安装本示例，也不要从别人的目录导入脚本。

下例可以放在另一个插件的 `index.js` 中。把 `host` 换成自己的面板容器。调用 `mount(host)` 后会获得和「设置 → 综合 → 窗口尺寸」相同的原生下拉框。

```js
export default function ({ id, files }) {
  async function mount(host) {
    const dropdown = document.createElement('lol-uikit-framed-dropdown');
    dropdown.dataset.hl = id;
    const entries = await files.list();
    for (const { name, url } of entries) {
      const item = document.createElement('lol-uikit-dropdown-option');
      item.slot = 'lol-uikit-dropdown-option';
      item.textContent = name;
      item.setAttribute('value', url);
      dropdown.append(item);
    }
    dropdown.addEventListener('selected', event => {
      const url = event.selected.getAttribute('value');
      console.info(id, url);
    });
    host.append(dropdown);
  }
  const host = document.querySelector('[data-hl="my-panel"]');
  if (host) return mount(host);
}
```

- **滚动列表**和客户端设置页一样，用 `lol-uikit-scrollable` 包裹各行，设置 `overflow-masks="enabled"`。内容变化后调用 `updateScrollableAttributes?.()` 更新边缘渐隐。用 `height: auto` 和 `max-height` 限制高度，滚动条、悬停和按下颜色由客户端提供。
- **下拉列表**使用 `selected` 事件。用 `dropdown.select(value)` 同步选中项时，先检查是否已选中，避免重复加载。示例使用原生窗口尺寸框的 234 × 32 布局。
- **按钮**使用 `lol-uikit-flat-button-secondary`。禁用时加 `disabled`，恢复时移除属性。让组件自己处理悬停、按下与文字渐变，父容器不要设置全局字影。
- **复选框**使用 `lol-uikit-flat-checkbox`，将原生 `input[type=checkbox]` 和 `label` 分别放到 `input` 和 `label` 插槽，用输入框的 `change` 事件读状态。
- **悬停说明**在目标元素中添加 `<lc-tooltip type="system" direction="left"><lc-tooltip-content>说明文字</lc-tooltip-content></lc-tooltip>`。客户端决定显示时机与箭头位置。底部控件可以用 `top`，参见[自动接受](../auto-accept/index.js)。

文件名用 `textContent` 填充。播放器只接收筛选后的文件 URL。客户端组件的名称和内部结构可能随版本变化，发布前请在运行中的客户端核对。
