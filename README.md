# WorkTodo

WorkTodo 是面向 macOS 和 Windows 的本地项目与待办应用，无需账号。项目、待办、配置和附件保存在所选工作目录，SQLite 仅作为可重建的本机查询缓存。

当前版本：**0.0.10**。完整更新内容见 [CHANGELOG.md](CHANGELOG.md)。

## 主要功能

- **项目**：新建、编辑、归档、快捷访问、彩色标签与链接管理；项目卡片采用瀑布流布局，排序模式支持直接拖拽和实时预览。
- **文件夹创建项目**：点击项目新增按钮左侧的文件夹图标，搜索并选择已有文件夹创建项目，普通目录不会自动变成项目。
- **待办管理**：统一普通新建与快捷添加表单，支持项目归属、描述、计划日期、优先级、状态、截止时间、提醒及附件；按优先级排序，提供卡片瀑布流与概览列表。
- **笔记**：支持标题、正文、项目关联、搜索、编辑与删除；可从独立入口或项目详情管理，删除项目时保留笔记并解除关联。
- **回收站**：按项目与删除时间筛选，支持批量恢复、批量彻底删除和清空，危险操作确认范围并反馈失败项目。
- **概览**：查看全部未完成待办、今日待办、项目进度与待办分布，以及今天前后三天共七天的趋势。
- **本地文件与链接**：导入附件、搜索和筛选文件、预览图片、打开或定位文件、管理网站链接并拖拽排序。
- **桌面提醒与托盘**：系统通知、提醒、后台常驻，托盘提供添加或查看待办与项目、显示或隐藏窗口、设置和退出。
- **快捷采集**：通过快捷键或自定义鼠标、键盘按键长按采集文字与图片，支持草稿保存。
- **个性化**：支持浅色、深色与跟随系统；主题色默认 `#1677ff`，提供预设色、自定义 HEX、实时预览和恢复默认，强调背景与文字自动适配明暗模式。

默认快捷键可在设置中修改、停用或恢复默认，绑定冲突时会提示：

| 操作           | macOS                 | Windows        |
| -------------- | --------------------- | -------------- |
| 快捷添加待办   | Control + Command + D | Ctrl + Alt + D |
| 快捷添加笔记   | Control + Command + X | Ctrl + Alt + X |
| 显示或隐藏窗口 | Control + Command + E | Ctrl + Alt + E |

显示或隐藏窗口快捷键会在主窗口处于前台时隐藏窗口；使用其他窗口，或主窗口已最小化、隐藏时，会呼出并聚焦主窗口。

应用内按 `Ctrl + F`（macOS 也支持 `Command + F`）呼出全局搜索，按 `Control + Command + X`（macOS）或 `Ctrl + Alt + X`（Windows）快捷添加笔记。项目详情中创建的笔记默认关联当前项目；笔记编辑器支持 `Ctrl / Command + Enter` 保存。笔记随工作目录的 `config.json` 一起保存。

## 界面开发规范

- 所有新增、添加、创建、导入和删除操作，必须在数据成功保存后调用 `useAppMessage().success`，显示对应对象的成功提示，例如“待办已添加”“笔记已添加”。失败或取消时不显示成功提示；批量操作按实际成功数量汇总反馈，避免重复提示。
- 删除按钮、删除图标与菜单中的删除项统一使用危险红色；菜单复用 `menuItemProps`，确认按钮使用 `type="error"`。
- 新增图标按钮保留准确的 `aria-label`，默认不添加说明文字的 Tooltip、Popover 或 IconHint。“更多”按钮仅在点击时显示操作菜单。
- 焦点提示按输入方式显示：鼠标打开菜单或弹窗后按 Esc 关闭，恢复焦点但不额外显示外框；Tab、方向键等键盘导航保留焦点提示。不要通过 `blur()` 或全局取消焦点来隐藏外框，输入框的编辑状态应继续清晰显示。

## 存储与删除

首次使用时选择存储目录。应用直接打开所选目录的数据，普通文件夹只初始化缺少的必要内容，不移动原有文件；遇到不兼容的同名配置文件时会提示具体位置并保留原件。

```text
工作目录/
├── config.json
├── todo.json
├── Files/
├── 项目名称/
│   ├── config.json
│   ├── todo.json
│   ├── Files/
│   └── .assets/link-icons/
├── _回收站/
└── .workspace/drafts/
```

“更换存储目录”只切换当前管理的位置，不复制或迁移原目录的数据。不同目录分别保留自己的项目、待办、偏好和草稿；原目录不可访问时仍可选择其他目录。合法的外部配置修改会刷新到界面；损坏的配置会保留原件并阻止覆盖写入。

新建项目时，可以选择工作目录下尚未绑定的普通文件夹，项目名称自动回填；已有内容会整理到该项目的 `Files/` 下。已绑定的项目目录不会重复出现在选择列表中。

工作目录或项目目录在原父目录内改名后，应用按工作区、项目的唯一 ID 自动重新关联；移动整个工作目录后，可使用“重新绑定工作目录”选择原目录的新位置。重新绑定只更新位置，不复制数据。存在多个相同 ID 的副本时不会自动选择。

项目文件页按磁盘现状扫描，打开页面、切回应用或点击“刷新”都会更新。文件在项目的 `Files/` 范围内改名或移动后会更新路径，并按文件身份保留附件关联；旧版数据可在内容唯一匹配时重新关联。移出该范围或实际删除的文件会从列表及附件关联中移除。文件页只展示当前目录的直属文件夹和文件，使用相同的列表行并默认文件夹在前；点击文件夹进入其内容，通过路径导航返回上级，搜索与筛选只作用于当前层级。文件夹操作菜单仅提供在系统文件管理器中定位；支持在当前目录新建文件夹和导入文件。

删除项目默认只删除记录并保留文件夹，即使文件夹已经移动或删除，也可清理项目记录。只有主动勾选“是否删除文件夹下的数据与文件”时才处理对应目录内容。待办和笔记删除后进入回收站，可按类型、项目和删除时间筛选，并支持批量恢复、彻底删除与清空。恢复笔记保留原内容和项目关联；原项目已删除时恢复为无所属项目。彻底删除笔记会移除笔记记录；彻底删除待办会清理待办记录、提醒和附件关联，保留实际附件文件。

设置中的“未归档内容”通过“处理”统一查看待办、笔记、文件和失联目录。待办和笔记编辑内容会暂存到本机，关闭编辑不会将其当作保存成功；可逐项恢复添加或继续编辑，更新原记录前会再次核对当前内容。快捷采集文字和附件作为一项处理，纯文字可保存为笔记。文件可选择目标项目及项目内目录，并支持新建目标文件夹；同名文件保留两份。文件添加前保留完整暂存副本，中断后可继续处理，正常添加或取消后清理临时副本。

恢复成功后原件保留在本机归档中；“放弃恢复”会永久清除该项本机暂存记录和附件，不保留“已放弃”列表或撤销副本。旧版已放弃的暂存副本会自动清理，项目原始文件及其他恢复项共用的附件保留。恢复记录使用工作目录内的处理凭据避免中断后重复添加。目录失联按原身份重新绑定；项目目录在工作目录之外时，需要明确选择复制后重新绑定，原目录保留。常规处理不再提供恢复稿导出或一键全部转成待办；目录损坏时仍可导出诊断副本。

## 开发与校验

技术栈：Tauri 2、Vue 3、TypeScript、Rust、SQLite、Pinia、Naive UI 和 MingCute。

需要 Node.js 22、pnpm 9.15、Rust stable。macOS 需要 Xcode Command Line Tools；Windows 需要 MSVC Build Tools、Windows SDK 与 WebView2。

```bash
pnpm install --frozen-lockfile
pnpm desktop:dev
```

macOS 的桌面开发命令通过 Cargo runner 生成并运行 `target/<构建配置>/worktodo-dev/WorkTodo.app`，让系统文件选择框读取与正式应用一致的中文语言配置。每次启动会先在临时目录完整组装应用，完成本机签名并通过校验后再替换旧应用，避免热重载覆盖可执行文件导致签名失效。修改原生语言配置后，需要退出并重新运行 `pnpm desktop:dev`。开发应用沿用原有应用标识和本机数据位置。

仅预览界面时运行 `pnpm dev`，浏览器使用本地预览数据，不会读写真实工作目录。

| 命令                         | 用途                               |
| ---------------------------- | ---------------------------------- |
| `pnpm check`                 | 类型检查、版本核对与前端构建       |
| `pnpm format:check`          | 源码格式检查                       |
| `pnpm rust:fmt -- --check`   | Rust 格式检查                      |
| `pnpm rust:lint`             | Rust 静态检查                      |
| `pnpm rust:check`            | 原生服务编译检查                   |
| `pnpm icons:generate`        | 生成应用图标、应用内标识与托盘图标 |
| `pnpm build:mac`             | 构建当前架构的 macOS APP 和 DMG    |
| `pnpm build:windows`         | 构建 Windows NSIS 安装器           |
| `pnpm version:prepare 0.0.10` | 将未发布更新冻结为下一版本         |
| `pnpm changelog:generate`    | 从 changelog.json 生成更新日志     |
| `pnpm release:check`         | 运行发布前的格式、版本与编译检查   |

## 安装与发布

GitHub Release 仅提供以下四类附件，名称统一以 `WorkTodo` 开头：

- macOS Apple Silicon：`.dmg` 安装镜像与 `.app.zip` 应用压缩包。
- Windows x64：`-setup.exe` 安装器与 `.app.zip` 应用压缩包。

打开 DMG 后，将左侧 WorkTodo 应用拖至右侧“应用程序”文件夹，再从“应用程序”启动。Windows 压缩包解压后运行 `WorkTodo.exe`，需已安装 WebView2 Runtime。

双平台构建工作流从同一提交生成安装包，并核对版本、源码提交、应用签名状态与文件哈希。构建报告、哈希和日志仅用于内部校验，更新说明填写在 Release 正文中。“关于”页面也可离线查看当前版本的更新日志。

### 应用内版本检测与更新

更新来源固定为 `ListenHua/WorkTodo` 的 GitHub Releases，无需额外服务器、访问令牌或更新清单附件。应用启动后在后台检查公开正式版本，自动检查结果在本机缓存 24 小时；“设置 → 关于 → 检查更新”会重新请求 GitHub，绕过缓存。只接受三段数字版本，不提示相同版本、降级、草稿或预发布版本。自动检查失败不弹出消息，手动检查会显示原因。

应用内请求优先沿用 `https_proxy` / `HTTPS_PROXY`、`all_proxy` / `ALL_PROXY` 环境变量；没有显式环境代理时，读取 macOS 系统 HTTPS / SOCKS 代理或 Windows 当前用户的手动代理，并沿用代理排除列表。HTTPS 连接使用 HTTP CONNECT 代理，SOCKS 使用远端 DNS。临时超时、连接拒绝及部分 HTTP 服务错误最多重试两次，总检查 / 下载时间分别受 25 秒 / 10 分钟限制。认证错误、DNS、连接、超时、TLS 与磁盘错误提供对应提示。

仅在浏览器中启用代理、只有 PAC 自动代理或代理客户端没有启用系统代理时，应用可能无法使用相同线路。此时可启用代理客户端的系统代理 / TUN 模式，或使用更新窗口的“用浏览器下载”；浏览器只接收已验证的官方安装包链接，下载完成后手动安装，应用不会将其标记为已下载或已校验。检查版本本身失败时可使用“GitHub 发布页”。代理规则需覆盖 `api.github.com`、`github.com` 以及下载跳转的 `release-assets.githubusercontent.com`。

发现新版本后，在应用内查看 Release 正文、下载当前系统和架构对应的安装包、查看下载进度或取消下载。下载后按 GitHub Release 附件的 `digest` 验证 SHA-256 和文件大小，打开前再次校验。安装包缺失或缺少有效校验信息时，只提供前往发布页的入口。失败和取消会清理本次下载的临时文件。

- macOS 下载 `WorkTodo_<版本>_macos_<架构>.dmg`；打开镜像后，保存内容并退出 WorkTodo，再拖动新应用至“应用程序”替换旧版本。
- Windows 下载 `WorkTodo_<版本>_windows_<架构>-setup.exe`；保存内容后打开安装器，按提示退出 WorkTodo 并完成安装。压缩包用户也可在发布页手动下载和解压新版本。
- 安装需要用户确认和系统安装操作，不会自动退出应用或覆盖正在编辑的内容。
- 严格离线开启时禁止检查更新、下载和打开在线发布页，并取消当前更新请求；已校验的本地安装包仍可打开。
- Release 仍只发布现有四类安装包和应用压缩包，更新说明填写在 Release 正文中，不增加 JSON、签名或校验和附件。发布时保持安装包命名，并确认 GitHub API 中附件状态为 `uploaded`、`digest` 为 `sha256:…`。

执行 `pnpm test:updates` 可验证版本比较、平台及架构选择、不可信下载地址、附件校验、取消状态和自动检查缓存；这些检查已纳入双平台打包 CI 和 `pnpm release:check`。需要真实下载验证时，可运行 `pnpm tauri cargo test --manifest-path src-tauri/Cargo.toml --locked live_github_metadata_download_and_checksum --lib -- --ignored --nocapture`，该命令只下载并校验公开安装包，不会打开或安装应用。

macOS 原生图标使用黑底白色 Logo；应用内 Logo 随明暗主题切换并保持透明背景，托盘采用透明背景的实心白色标识。更改图标后需重新构建应用。

签名私钥与证书不纳入版本管理。正式签名材料由构建环境提供；未配置发行证书的构建会如实记录其签名状态。

macOS 免手动信任的发行包需要 **Developer ID Application 签名、Apple 公证和附加公证票据**。ad-hoc 临时签名用于内部开发，无法消除“隐私与安全性”中的手动允许步骤。应用标识 `com.projectmanage.desktop` 保持固定，后续版本持续使用同一开发者团队的发行身份。

本机先在钥匙串中安装包含私钥的 Developer ID Application 证书，再由终端或 CI 提供以下环境变量（不要把真实值写入仓库）：

| 变量 | 内容 |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | `Developer ID Application: 名称 (TEAMID)` |
| `APPLE_ID` | Apple 开发者账号邮箱 |
| `APPLE_PASSWORD` | 该账号生成的 App 专用密码 |
| `APPLE_TEAM_ID` | 开发者团队 ID |

也可使用 `APPLE_API_KEY`、`APPLE_API_ISSUER`、`APPLE_API_KEY_PATH` 提供 App Store Connect API 公证凭据，替代上述 Apple ID 三项；`.p8` 文件仅放在仓库外或已忽略的签名目录中。

配置后运行 `pnpm build:mac:signed`。Tauri 会在生成发行包前完成签名、公证及票据附加；打包脚本再验证完整签名、`stapler validate` 和 Gatekeeper，任一失败则停止导出。`--release-type stable` 同样强制这些检查，并要求源码已提交且工作区干净。缺少证书或公证凭据时不会降级为临时签名。

GitHub Actions 的 `Build desktop packages` 默认勾选 `sign_macos`，需要在仓库 Secrets 中设置表格内四项，以及 `APPLE_CERTIFICATE`（含私钥的 `.p12` 文件的 base64 内容）、`APPLE_CERTIFICATE_PASSWORD`（导出 `.p12` 时设置的密码）。证书由 Tauri 构建时导入，凭据仅传给 macOS 签名步骤。Windows 包仍按当前内部构建流程生成，两平台的报告继续使用 `internal` 发布类型，不将 Windows 包误标记为已签名。仅测试界面时可取消 `sign_macos`，显式生成临时签名包；这类包安装和更新仍可能需要手动信任。

参考官方文档：[Electron Code Signing](https://www.electronjs.org/docs/latest/tutorial/code-signing)、[Tauri macOS Code Signing](https://v2.tauri.app/distribute/sign/macos/)、[Apple 公证说明](https://developer.apple.com/documentation/security/notarizing_macos_software_before_distribution)。
