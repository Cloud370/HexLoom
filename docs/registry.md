# 插件订阅与发布

HexLoom 把「从哪里找插件」和「通过什么网络下载」分开。主仓库的 `recipes/` 只发布快速启动、自动接受和动态壁纸。单文件快捷操作保留在[开发指南](../skills/hexloom/SKILL.md#optional-menu-entry)里。社区作者可以独立发布。客户端读取静态目录，无需登录、服务端或集中收录。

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

## 版本与更新

- 目录插件依次查找 `preload.js`、`index.js`、`theme.css`、`style.css`、`index.css`，取第一个入口前 4 KiB 的开头注释。CSS 每行用一个 `/* @version 1.0.0 */` 形式的注释。版本号每段 1–9 位，不加前导零。
- 每个源最多 512 个插件，索引上限 1 MiB。每个包最多 2,048 个文件，路径最多 24 层，压缩包和解压后内容各不超过 128 MiB。托管平台可能另有限制。包内含项目文档，建议视频等大文件放在外部目录。
- 手动更新时打开对应来源，点击标有「更新」的行。鼠标悬停可查看版本和说明。已安装插件的来源、版本与目录内容摘要记录在数据目录的 `subscriptions/`，按插件目录区分。手动移除来源不会卸载已安装的插件。
- `auto_update_plugins` 填以逗号分隔的来源名，大小写不影响匹配。首次开启后重启 UX。面板初始化 30 秒后若处于空闲大厅或房间，后台检查所选来源，每个源成功检查后 24 小时内跳过。仅更新已从该来源安装的插件，不降级、不新装、不自动重载 JS。
- 目录中新增、删除或修改文件（含 `files/`）会标记为「已修改」。要恢复订阅，先移走并保留自己的副本，再从列表安装。替换前会对移入暂存目录的原文件再核对一次。若发现并发编辑，停止更新并恢复原目录。下载、校验或写入失败会保留原文件。若系统同时阻止恢复，旧副本保留在插件目录下的 `..hl-stage-*/incoming/..previous`。

## 可选签名

在仓库外的私有目录运行以下命令，用自己的仓库名替换 `OWNER/REPO`。将密钥离线保管，只把公钥发给订阅者。

```sh
openssl genpkey -algorithm Ed25519 -out registry.pem
gh secret set HEXLOOM_REGISTRY_KEY -R OWNER/REPO < registry.pem
openssl pkey -in registry.pem -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n'
```

重新运行 **Publish plugins**，然后在订阅端设置 `key.demo = 公钥`。签名覆盖原始索引字节。同步镜像时保留包、签名和索引原文，最后替换索引。源名和公钥共同标识签名来源，切换同一公钥的镜像不会中断更新。未固定公钥时，来源绑定到源名和原始地址。

只配置网络代理时无需改动任何来源。HTTPS 加速前缀会拼接完整的 GitHub Raw URL。若 GitHub 直连不可用，未签名的源可改用作者提供的 HTTPS 镜像、配置本机 HTTP 代理，或由作者提供签名并在客户端固定公钥。
