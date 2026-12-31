# 插件订阅与发布

HexLoom 把「从哪里找插件」和「通过什么网络下载」分开。官方插件仍在主仓库的 `recipes/`，社区作者可以独立发布。客户端读取静态目录，无需登录、服务端或集中收录。

## 使用

在客户端的 HexLoom 面板打开「插件管理 → 获取插件」，选来源和插件。新安装的插件默认关闭，回到本地列表勾选后加载。已有手动安装、同名插件和自行编辑过的副本会保留。更新保留启用状态。CSS 热更新，正在运行的 JS 下次刷新客户端生效。

默认只有官方源。编辑数据目录的 `hexloom.conf`，只添加需要的行。保存后重新进入「获取插件」。

```ini
# 一个名字对应一个静态目录，二选一或同时保留
source.demo = github:Cloud370/HexLoom-Plugin-Template
source.team = https://plugins.example.org/team/
# 只影响 GitHub 的 HTTPS 地址，填自己的转发前缀
github_proxy = https://proxy.example.org/
# 使用本机 HTTP 代理时填写，作用于所有订阅
proxy = http://127.0.0.1:7890
# 按来源选择自动更新，默认关闭
auto_update_plugins = official,team
```

将 `source.official =` 留空可关闭官方源。官方索引使用内置公钥验证。其他来源默认信任所填 HTTPS 站点，添加前请确认作者。可用 `key.team = <64 位十六进制 Ed25519 公钥>` 固定发布者。没有固定公钥的源直接读取索引，加速前缀仅用于已知摘要的包。安装和更新都校验 SHA-256。签名只能确认来源，插件与本地脚本拥有相同权限。

## 发布

使用 [模板仓库](https://github.com/Cloud370/HexLoom-Plugin-Template) 新建自己的公开仓库，在 `plugins/` 放单个 JS、MJS、CSS 或完整插件目录。入口开头用注释写名称、描述、版本和作者。仅发布时要求三段版本号，本地插件照常随放随用。

```js
// @name 示例
// @description 显示一个快捷操作。
// @version 1.0.0
// @author Example
```

推到 `main` 后工作流在独立的 `registry` 分支发布 `index.json`、`packages/<id>/<version>.zip` 和可选的 `signatures/<索引 SHA-256>.sig`。包中只有一个同名根文件或目录。ID 取文件名（含扩展名）或目录名，用英文字母或数字开头，可含点、下划线和短横线。修改包内文件须递增版本号。删除插件会从新索引移除它，已发布版本保留。

订阅地址为 `github:用户名/仓库名`。也可以把整个分支原样同步到自己的 HTTPS 静态目录，订阅该目录地址。官方示例和模板共用同一份发布脚本。
