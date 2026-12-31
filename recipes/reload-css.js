// @name 刷新样式
// @description 立即检查本地 CSS 的更改。
// @version 1.0.0
// @author Cloud370
export default function ({ menu }) {
  menu.action('刷新样式', () => window.HexLoom.reloadCss());
}
