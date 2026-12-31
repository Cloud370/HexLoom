# 透明动态壁纸

1. 把整个 `wallpaper` 目录复制到 HexLoom 的 `plugins` 目录。
2. 在 [files](files/) 里放入 MP4、WebM、JPG、PNG 或 WebP 文件，或者在下一步通过「外观 → 选择文件夹」指定外部目录。视频推荐 H.264、1080p。
3. 首次安装后按 `Ctrl + Shift + R` 刷新大厅。以后增删文件只需点「外观 → 刷新」。临时停用可把目录改成 `.wallpaper` 后刷新大厅。

优先播放上次成功使用的文件。找不到时从文件名排序的第一项开始，播放失败会依次尝试下一项。加 `01-` 可以排到前面，加 `.` 或 `_` 可跳过。只读取这一层目录。空目录或全部无法播放时，保留客户端原有背景。

## 切换与开关

点击好友列表底部的「外观」，直接选择背景，或切换四项设置。右上角个人头像和等级圈始终保留。按 Esc 或点击外部收起。选择保存在本机，Alt + W 切换下一张，Alt + Shift + W 切换上一张。

| 快捷键 | 默认效果 | 切换后 |
|---|---|---|
| Alt + W / Alt + Shift + W | 下一张 / 上一张 | 按文件名循环 |
| Alt + 1 | 房间中只显示头像 | 恢复房间头像框 |
| Alt + 2 | 隐藏房间旗帜 | 恢复旗帜 |
| Alt + 3 | 收起活动进度，保留邀请入口 | 恢复进度 |
| Alt + 4 | 聊天框去掉方形渐变，保留输入和消息 | 恢复原样 |

[preload.js](preload.js) 负责媒体加载和切换，[panel.js](panel.js) 负责开关和原生组件内部样式，[theme.css](theme.css) 负责透明度、文字对比度和布局。

## 使用外部目录

在「外观」中点「选择文件夹」，通过 Windows 选择本地目录。取消会保留当前选择。选定后会刷新文件列表，并将路径保存到现有配置中，重启后继续使用。点「刷新」可以重新读取目录。

也可以在 `%LOCALAPPDATA%\HexLoom\hexloom.conf` 里加一行，再重启 UX。指定后只从这个目录读取，无需复制或改脚本。删除配置并重启即可恢复默认目录。

```ini
files_dir.wallpaper = "D:\Wallpapers"
```

仅指定专门存放公开壁纸的本地目录。启用后，客户端中的插件可通过 HexLoom 读取其中第一层的文件，壁纸示例只使用图片与视频。插件不写入此目录。

## 显示范围

加载动画和房间共用同一张壁纸。顶栏、好友栏使用透明底色，文字和控件保持清晰。生涯页为英雄原画保留独立底色。进入游戏时暂停视频。此示例不含素材，需要支持文件目录的 HexLoom 版本。

## 原生组件用法

这个示例只依赖 HexLoom 注入的上下文和客户端已有的组件。另一个插件可以直接用同样的写法，不必安装本示例，也不要从别人的目录导入脚本。

下例可以放在另一个插件的 `index.js` 中。把 `host` 换成自己的面板容器。调用 `mount(host)` 后会获得和「设置 → 综合 → 窗口尺寸」相同的原生下拉框。

```js
export default function ({ id, files }) {
  async function mount(host) {
    const menu = document.createElement('lol-uikit-framed-dropdown');
    menu.dataset.hl = id;
    const entries = await files.list();
    for (const { name, url } of entries) {
      const item = document.createElement('lol-uikit-dropdown-option');
      item.slot = 'lol-uikit-dropdown-option';
      item.textContent = name;
      item.setAttribute('value', url);
      menu.append(item);
    }
    menu.addEventListener('selected', event => {
      const url = event.selected.getAttribute('value');
      console.info(id, url);
    });
    host.append(menu);
  }
  const host = document.querySelector('[data-hl="my-panel"]');
  if (host) return mount(host);
}
```

- **下拉列表**使用 `selected` 事件。用 `menu.select(value)` 同步选中项时，先检查是否已选中，避免重复加载。示例使用原生窗口尺寸框的 234 × 32 布局。
- **按钮**使用 `lol-uikit-flat-button-secondary`。禁用时加 `disabled`，恢复时移除属性。让组件自己处理悬停、按下与文字渐变，父容器不要设置全局字影。
- **复选框**使用 `lol-uikit-flat-checkbox`，将原生 `input[type=checkbox]` 和 `label` 分别放到 `input` 和 `label` 插槽，用输入框的 `change` 事件读状态。
- **悬停说明**在目标元素中添加 `<lc-tooltip type="system" direction="left"><lc-tooltip-content>说明文字</lc-tooltip-content></lc-tooltip>`。客户端决定显示时机与箭头位置。底部控件可以用 `top`，参见[自动接受](../auto-accept/index.js)。

文件名用 `textContent` 填充。播放器只接收筛选后的文件 URL。当前目录由框架保存，壁纸名和四个开关由本示例保存到客户端的 `localStorage`。重新登录或切换客户端环境时，本地存储可能不同。客户端组件的名称和内部结构可能随版本变化，发布前请在运行中的客户端核对。
