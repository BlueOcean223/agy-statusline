# 更新日志 (Changelog)

本项目所有重要变更均记录于此。版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)；每次推送 `v*` 标签发版时，GitHub Actions 会自动提取本文件中对应版本的变更内容作为 GitHub Release 说明。

## [Unreleased]

## [v0.5.13] - 2026-12-30

### 新增 (Added)
- **中文界面跟着 Antigravity 的界面语言走（参考 `agy-zh-pack` v2.0.40–v2.0.41）**：Antigravity 2.43 起分批开放官方中文，界面语言写在 `<html lang>` 上，在 Antigravity「设置 → 外观 → 语言」里换。翻译器升到 v17，主窗口按它分三种情况，换语言时当场切换、不用刷新：英文界面照旧整套翻译；官方中文界面只补官方没翻、还是英文的文字（斜杠命令和技能的说明、模型说明、侧边栏的时间等），官方特意保留英文的 Skill、Hook、Fork、Issues、Pull requests 不翻；别的语言什么都不翻。Swarm 面板官方没翻，一直整套翻译。临时切回英文（`Ctrl+Option+E` / `Ctrl+Alt+E`）只在英文界面里有用，官方中文界面里按键留给应用；临时英文时换成别的界面语言，会自动结束临时英文。`Settings` 里「中文界面」「补充官方译文」「临时切回英文」三项的说明按当前界面语言显示。
- **翻译插件市场（`Settings → 翻译插件市场`，默认打开；参考 `agy-zh-pack` v2.0.39）**：插件市场里 168 个插件的说明、示例提示词和技能说明显示中文，约 2,000 条，品牌名和插件自己的 README 保持英文。译文是上游单独的 `i18n/zh-CN.market.json`，不在安装包里：「中文界面」「在线同步词典与价格表」和这个开关都打开时才下载（约 0.4 MB），存在 `plugin_data/agy-statusline/remote/`，之后随词典每 6 小时更新；打开开关后马上下载，不用等下一次同步。译文没下载成不影响词典、规则和价格表的同步。译文排在我们的词典后面、官方中文包前面，只用于主窗口。翻译器升到 v18：整段长度上限从 1000 字放宽到 1500 字（插件的技能说明最长 1138 字），插件页左上角的路径也翻，别的页面里的项目名和文件名照旧不翻。

### 改进 (Improved)
- **输入框 `/` 和 `@` 菜单的说明翻全（参考 `agy-zh-pack` v2.0.41）**：搜索时应用会把说明截断、把匹配的字母单独高亮，一句话拆成几段，原先查不到译文，个别字母还会被单独翻掉。现在拼起来（截断的按后半句）找回整句，译文盖在原文上显示，不改应用的文字节点；菜单里的命令名和文件名不翻。
- **同步 Antigravity 2.43 中文词条（参考 `agy-zh-pack` 99d2cc8、8a5f8e9）**：内置词典补上 32 条（首次使用引导、遥测说明、节日额度重置、9 条内置技能的说明等），`i18n/zh-CN.json` 共 4,223 条；`i18n/zh-CN.rules.json` 补上 `now` 和 `See N more` 两条规则，共 169 条。在线同步本来就会取到这些，这次补齐的是离线时使用的内置副本。
- **读取官方中文包时等页面加载**：主窗口刚加载、还读不到前端版本号时最多等 5 秒；一直读不到时重新读取，不再把缓存当成最新的。

### 修复 (Fixed)
- **AI Credits 和储备重置的设置位置跟着 2.43 改**：Antigravity 2.43.0 把套餐、点数和额度从模型设置页挪到了单独的用量页，`Overview` 的两处提示改为「设置 → 用量」，并注明 2.42 及更早版本在模型设置页。

## [v0.5.12] - 2026-12-23

### 改进 (Improved)
- **同步 Antigravity 2.43.0 官方 `web/preload.js`**：跟进宿主 `sidecar_sdk` 更新，支持同源样式表加载失败自动重试（500 / 1500 / 3000ms，避免切换视图缓存 iframe 时样式丢失）、在可编辑控件内本地保留 `Cmd/Ctrl(+Shift)+Enter`，以及 `window.sidecar.ui` 新增的 `removeArtifactComment`、`openExternal`、`openHostRoute` 与 `connectPlugin`。

### 修复 (Fixed)
- **修复不带代号“4”的 Gemini 模型在状态栏误报接口不一致黄字（参考 `agy-zh-pack` v2.0.37）**：Antigravity 界面名去掉代号“4”（如 `Gemini Neon (XHigh)`、`Gemini Helium (XHigh)`）后，接口仍返回带代号的模型名（如 `gemini-4-neon`、`gemini-4-helium`），导致 `web/bar.js` 的 `modelMismatch` 将其误判为不一致并标黄显示。现在界面名中 `gemini` 后不带数字时，比对前先去掉接口名开头的代号数字；带版本号的模型名（如 `Gemini 3.8 Flash`）照原样比对，真实的换模或灰测仍会标出。

## [v0.5.11] - 2026-12-21

### 新增 (Added)
- **用 Antigravity 自带的官方中文包补译（`Settings → 补充官方译文`，默认打开；参考 `agy-zh-pack` v2.0.38）**：Antigravity 2.42.0 起，主窗口同源的 `/i18n/en.json` 和 `/i18n/zh-CN.json` 是官方文字包（Google 的服务器开关还没打开，所以界面仍是英文）。打开「中文界面」后，sidecar 连上主窗口时从本机的 Antigravity 读取这两个文件，按前端版本（`main.js?v=`）缓存在 `plugin_data/agy-statusline/official-i18n.json`，Antigravity 升级后自动重新读取；读不到（2.42.0 以前的版本）10 分钟后再试。新增 `src/official_i18n.rs`，移植上游 `lib/official-i18n.mjs` 的配对规则：普通文字进词典，`$占位符$`、`{参数}`、ICU 复数和选择转成带命名分组的正则，每条带一个索引词；同一句英文官方有两种译法的、带 Artifact / Turbo / Coordinator / Swarm 的、当年删掉的歧义词和图标名、只有一个单词又没有数字和标点的太泛句式都不用；官方的“您”统一成“你”。用合成文字包和上游的实现逐条对比过，结果一致。合并顺序和上游一样：我们的词典和规则（内置或在线）优先，官方的排在最后；只用于主窗口，Swarm 面板不带。翻译器升到 v16：官方规则按文字里出现的单词找，只用于 400 字以内的文字；用到官方规则的文字在智能体写的内容里（运行状态行、任务标题、子代理步骤等）不翻，精确词条照翻。官方译文只在本机使用，不上传、不随插件分发。关掉开关或关掉中文界面后立即恢复只用我们的词典。

### 改进 (Improved)
- **同步 Antigravity 2.42.0 中文词条（参考 `agy-zh-pack` 4a8679e）**：内置词典补上 41 条新文字（侧边栏 Recents、新建和筛选工作区、工作区信任、Gemini Helium 介绍卡片与模型菜单说明、新建 / 远程智能体、额度用完和服务器繁忙提示等；上游另外 3 条本仓库已有），并按上游改正误译：嵌入卡片上的 `Open Source Code` 是“打开源代码”，不是“开源代码”。`i18n/zh-CN.json` 共 4,191 条。在线同步本来就会取到这些词条，这次补齐的是离线时使用的内置副本。

- **内置 Gemini Helium 单价（参考 `agy-zh-pack` v2.0.37）**：新增 `helium` 规则，按 AI Studio 价格页的标准档 1.50 / 0.075 / 7.50 美元每百万 token（与 Hydrogen 同价）计算，配置名 `gemini-helium-xhigh`、接口名 `gemini-4-helium`、子代理用的 `gemini-helium-tiered-xhigh`（价格页没有，按标准价估）都认。原先离线时落到通用 `gemini` 规则，输出按 10 美元算，偏高；在线价格表的 `gemini-helium` 照样覆盖内置价。已有的 `config.toml` 会在启动时自动补上这条规则。

### 修复 (Fixed)
- **额度分组认得不带“4”的 Gemini 模型名**：2026-12-20 起 Antigravity 的界面名去掉了代号“4”（`Gemini Neon (XHigh)`，原来是 `Gemini 4 Neon (XHigh)`），`src/quota.rs` 的 `group_of` 按模型名在额度分组的说明里找时对不上，退回到第一个 Gemini 分组；Gemini 分成几组时会显示错组的额度。现在比较前去掉 “Gemini” 后面的代号 “4”（“Gemini 3.8 Flash” 这类带版本号的名字不动），新旧两种名字、新旧两种分组说明都能对上；状态栏 `web/bar.js` 没有对话数据时按所选模型找分组，也用同一规则。

## [v0.5.10] - 2026-12-18

### 改进 (Improved)
- **套餐变更后立即刷新额度**：每 5 分钟检查账号时，若发现同一账号升级或降级，当次就重新拉取额度，不必等到下一次额度轮询。积分余额变化不会额外触发刷新，也不会拆分账号的用量历史。
- **同步 Antigravity 2.41.1 中文词条（参考 `agy-zh-pack` v2.0.36）**：内置词典补上 Swarm 面板的 `Stuck: no recent progress`（卡住了：最近没有进展），并新增升级卡片 `Upgrade to Antigravity <版本号>` 的正则规则；`i18n/zh-CN.json` 共 4,150 条、`i18n/zh-CN.rules.json` 共 167 条。在线同步本来就会取到上游这两条，这次补齐的是离线时使用的内置副本。

### 修复 (Fixed)
- **修复鼠标移过输入框上方时状态栏上下跳动**：状态栏不再为 Antigravity 原生雪花动画的关闭按钮留白，仍会为原生额度提示条让出空间。
- **不再将缺失的额度比例显示为已用 0% 或剩余 100%**：状态栏和概览只展示有有效比例的额度窗口，真实的 0% 和 100% 仍正常显示。

## [v0.5.9] - 2026-12-15

### 新增 (Added)
- **自动更新插件（`Settings → 更新与在线数据 → 自动更新插件`，默认关闭；参考 `agy-zh-pack` v2.0.35）**：打开后，新版本发布满 1 天才自动安装，期间若发版有问题可先撤回；安装走与「更新」按钮相同的流程（核对 `SHA256SUMS`、先备份再替换、Antigravity 自动重启 sidecar）。需要同时打开「自动检查插件更新」；版本信息超过 12 小时未刷新时先重新检查，同一版本安装失败后至少隔 6 小时再试（记录在 `plugin_data/agy-statusline/auto-update.json`），开发目录（`.git` 检出）不自动更新。自动安装完成后，等没有对话在运行（连续 30 秒）再重启插件进程，避免状态栏在回答中途闪一下，最多等 2 小时；手动点「更新」仍立即重启。重启后在一个前台窗口的底部提示一次「agy-statusline 已自动更新到 vX」，后台窗口不提示；`Settings` 的更新说明标注「已自动更新」；只在版本信息够新、到时间真的会装时才显示安装时间，不会出现已经过去的时间。未移植上游 v2.0.34 的逐个文件进度。
- **额度数字可切换已用或剩余（`Settings → 输入框状态栏 → 额度数字`；参考 `agy-zh-pack` v2.0.33 / issue #12）**：选「剩余」后，状态栏与 `Overview` 的进度条和百分比改为剩下的比例，悬停提示写「剩余 X%（已用 Y%）」，每周额度的节奏箭头随之反向（用得比匀速快时剩余以 `↓` 表示，颜色不变）；颜色仍按已用比例变黄、变红。默认「已用」，与原先一致。
- **额度来源可固定为 Gemini（`Settings → 输入框状态栏 → 额度来源`；参考 `agy-zh-pack` v2.0.33 / PR #10）**：默认「跟随模型」，显示当前对话所用模型那一组的额度；选「Gemini」后始终显示 Gemini 额度：和上游一样取所有 `bucketId` 以 `gemini-` 开头的额度窗口，不论在哪一组，Gemini 分成几组时都会显示全；没有 `bucketId` 时取名字是 Gemini 的组（名字里带 Claude、GPT、3p、third 的组不算，状态栏和后端用同一套规则）。当前模型是 Claude 或 GPT 时，状态栏第一个额度前标上「Gemini」，`Overview` 额度卡片另起一行显示当前模型那一组的额度；没有 Gemini 额度数据时仍跟随模型。

## [v0.5.8] - 2026-12-13

### 改进与修复 (Fixed & Improved)
- **适配 Antigravity 2.40.0（参考 `agy-zh-pack` v2.0.29–v2.0.32）**：
  - **只注入 Antigravity 主窗口，跳过内置浏览器页面**：2.40.0 的主窗口地址由 `https://127.0.0.1:<端口>/` 改为 `http://127.0.0.1:<端口>/`。原先 CDP 会注入调试端口上的所有页面（包括内置浏览器里打开的本地开发页面和任意网站）；现在 `src/cdp.rs` 只认本机后台的窗口：端口须属于 language_server（`ANTIGRAVITY_LS_ADDRESS`，或 `daemon/hub_*.json` 的文件名、`httpPort`、`httpsPort`），2.39 及以前的 `https` 主窗口和 2.40.0 的 `http` 主窗口都按端口核对。端口对不上的 `https://127.0.0.1` 页面（SSH 远程窗口，或内置浏览器里的本地 HTTPS 开发页面）先只读检查 `window.sshRemote.kind === 'ssh'`，是 SSH 远程窗口才注入，否则 60 秒内不再检查；比上游更严（上游对 https 一律放行）。没有发现文件、拿不到 HTTPS 端口时（2.35 以前的 language_server），https 页面照旧放行。调试端口通了 1 分钟仍认不出主窗口时，`Settings` 的 CDP 状态改为「no Antigravity main window recognized」，并在日志里记一次现有页面（本机页面只记源地址，其他网站只记协议）。
  - **额度改为按需读取**：`RetrieveUserQuotaSummary` 不再一律每 3 分钟读一次，改为用过模型（hook、对话步数变化或 `agy CLI` 新调用）后每 5 分钟、所有窗口都在后台时每 15 分钟；没在用时每小时一次、在后台不读；到了某个额度的重置时间补读一次（读到的仍是已过期的周期时 2 分钟后再读，最多 3 次）；两次读取至少间隔 1 分钟，失败后 20 秒重试（最多 3 次）；系统时钟回拨时从当前时间重新计时。检测到换了账号（`GetUserStatus`，每 5 分钟）时立即丢弃手里上一个账号的额度读数并重新读取，避免把它记到新账号名下。一天不用约 24 次、后台不用 0 次（原先约 480 次）。窗口是否在后台由状态栏每秒的轮询一并上报；没开调试端口时按前台处理。状态栏额度悬停提示与 `Overview` 额度卡片显示读数时间。
  - **换账号后按当前账号推算 cap**（移植上游 `lib/accounts.mjs`，新增 `src/accounts.rs`）：同一周期里用过别的账号时，周额度 cap 只用本账号在用时段的花费 ÷ 这些时段里增加的已用比例；时段按各账号的额度采样划分，`agy CLI` 登录其他账号期间（读 `antigravity-cli/log/cli-*.log` 的 `applyAuthResult` 登录记录，邮箱只在内存里算哈希）的 CLI 调用不计。本账号新增满 5% 才推 cap（不足 10% 标「很粗」），之前显示「cap：等待中（换过账号）」；历史周期同样按时段计算并以 `⇄` 标记，只显示本账号的花费；采样（保留 8 天）已过期、但每日记录里见过别的账号的那段时间不算给任何账号。CLI 日志只读完整的行，避免读到写了一半的邮箱。没换过账号的算法不变。
  - **同步 2.40.0 中文词条**：合并上游新增的 24 条词条与 7 条正则规则（推迟对话、引导式模型选择、按量付费、Chrome 标签页控制、`Out of quota · resets in …`、`36% left` 等），`i18n/zh-CN.json` 共 4,149 条、`i18n/zh-CN.rules.json` 共 166 条；本地已有的译文保持不变。
- **避免 Antigravity 自带的额度条盖住状态栏**：输入框里有元素以绝对定位浮出输入框上沿（如额度 / 剩余比例提示条）时，状态栏在下方让出相应空间（最多 48px，每秒检查一次）；只计绝对 / 固定定位且可见的元素，菜单、弹窗、高于 40px 的元素以及输入框内滚出视野的文字行都不计，打开模型菜单或输入长文本不会让状态栏跳动。
- **`hooks.json` 格式检查**：新增单元测试校验 `hooks.json` 的结构（单个带 `enabled` 的 hook 组、只含 sidecar 处理的 4 个生命周期事件且一个不缺、每项为 `type: command` 并调用 `"bin/agy-statusline" hook`、`timeout` 为 1–30 秒），CI 中随 `cargo test` 在三平台运行。

## [v0.5.7] - 2026-12-12

### 改进与修复 (Fixed & Improved)
- **修复用量表格表头吸顶后上方漏出滚动内容（#11）**：`.u-table-wrap` 与 `.sub-tbl-wrap` 去掉顶部内边距，使 `position: sticky` 的表头贴住滚动容器顶端；表头底部改由表头自身画一条分隔线（首行不再画上边框，避免未滚动时出现双线），被半遮住的行不再看起来像与表头重叠。
- **修复「圆环」额度进度条外侧出现方框（#12）**：额度圆环的 class 由 `meter ring` 改为 `meter donut`，不再命中 Antigravity 页面中 Tailwind 的 `.ring` 工具类（1px `box-shadow` 描边）。
- **修复 `running` 在行宽不足时被截断而不换行（#14）**：第一行末尾的状态改为始终显示：运行中为 `running`，空闲时为灰色的 `idle`，两者宽度相同（均按 `running` 的宽度排版）；该槽位带 `live` 类并以 `min-width: max-content` 参与折行，放不下时整体换到下一行，开始或结束生成都不会改变行数。子代理行末尾的状态（运行计时会随时间变长）仍保持原有的裁切行为。
- **缩短切换会话时状态栏从简略样式到完整样式的延迟（#13）**：状态栏通过 `MutationObserver` 在约 100ms 内发现会话切换（原先最长 1 秒），并经新增的 CDP binding `__agyBarPanes` 立即通知 sidecar 刷新，不再等待每秒一次的窗格轮询；同时在页面内缓存最近 32 个会话的完整视图，切回尚未出现在推送数据中的会话时立即显示该快照；快照不显示运行状态与子代理计时，额度取当前数据，sidecar 推送到达后即以推送为准（推送中该会话没有调用时也会清掉对应快照）。

## [v0.5.6] - 2026-12-11

### 新增 (Added)
- **可自定义季节与节日输入框氛围主题（`Theme → 季节与节日氛围`，默认关闭）**：新增独立按需注入的轻量 Canvas 动效引擎（`web/season.js`），提供 **季节向（6 套）**（春·落樱、春·细雨、夏·萤火、秋·枫叶、冬·初雪、冬夜·极光）与 **节日向（6 套）**（春节·瑞彩、端午·青粽、中秋·桂月、万圣节·幽夜、圣诞·暖冬、元旦·烟火）共 12 套明暗双版主题，并支持 **自动随历**（内置 2025–2040 春节/端午/中秋精确农历表及元旦/万圣节/圣诞公历窗）；对齐 Antigravity 原生冰封细节，新增严格裁切在输入框圆角内的**空态边角精绘层**（冰花霜蕨、樱枝、雨珠、竹影、秋枝、星座、红梅回纹、金桂、双角蛛网小蜘蛛、松枝冬青等），未输入内容时缓缓浮现、打字瞬间顺滑融化淡出；右侧 `Theme` 页提供带「空态 / 输入态」对比按钮的实时预览舞台、季节/节日分类切换以及 6 项细粒度控制（`Antigravity 原生动画` 自动隐藏/始终隐藏/保留、`氛围强度`、`飘落粒子动效`、`顶边光带与摆件`、`空态边角装饰`、`窗口失焦时暂停动画`），独立于状态栏开关生效且关闭时零脚本注入。
- **一行命令安装与卸载脚本（`install.sh` / `install.ps1`）**：支持 macOS（`curl | bash`）与 Windows（PowerShell `irm | iex`，纯 ASCII 兼容 PowerShell 5.1+）自动解析最新 GitHub Release、校验 `SHA256SUMS`、安全安装与卸载（拒绝覆盖 `.git` 开发目录与符号链接，macOS 自动读取系统代理并移除隔离属性，Windows 支持热替换运行中二进制并默认保留 `plugin_data`）。
- **macOS 可选调试启动器（`Antigravity (Statusline).app`，参考 `agy-zh-pack` PR #9 / `5d8b996`）**：支持在 `Settings → 语言与调试启动` 与 `install.sh` 中一键创建或移除位于 `~/Applications` 的纯 shell 轻量启动器（复制原版图标、`LSUIElement=true`，不改 `Antigravity.app` 本体与签名），拖到程序坞即可冷启动直接携带 `--remote-debugging-port=0`；移除或卸载前自动调用 `lsregister -u` 从 LaunchServices 注销，并支持在面板内一键「显示」定位至访达。

## [v0.5.5] - 2026-12-09

### 新增 (Added)
- **右侧面板与状态栏悬停提示中英文切换（`panel_lang`）**：在 `Settings → 语言与调试启动` 新增「面板与状态栏提示语言」选项（`中文` / `English` / `跟随汉化`，默认保持 `中文`），即时切换整个右侧面板 5 个标签页及状态栏悬停提示语言并持久化至 `config.toml`。
- **AI Credits 余额展示**：直接解析 `GetUserStatus` 返回的 `userTier.availableCredits`（零额外 RPC），有余额数据时在 `Overview` 额度卡片与 `Usage` 顶部账号栏展示可用点数及起用阈值状态。
- **右侧辅助栏工具栏快捷入口与设置开关（`toolbar_shortcut`）**：在 `sidecars/statusline/sidecar.json` 中启用 `show_in_toolbar: true`，支持在 Antigravity 2.38+ 右上角标题栏一键开关 Statusline 侧边面板；并在 `Settings → 输入框状态栏` 提供「标题栏右上角快捷图标」即时显隐开关（持久化至 `config.toml`、默认开启，关闭时通过本地调试端口在全部窗口实时隐藏，不修改插件清单文件）。

### 改进与修复 (Fixed & Improved)
- **适配 Antigravity 2.39.0：同步 `preload.js`、引导式模型选择防误报、储备重置展示与中文词典升级**：
  - **同步 2.39.0 官方 `web/preload.js`**：跟进宿主快捷键同步（`host-keybindings-change` 自动拦截匹配的宿主快捷键，避免侧边面板 iframe 与主窗口重复触发快捷键），以及新增的 `window.sidecar.ui.closeConversation()`、`addArtifactComment` 的 `id`/`fallbackConversationId`、`replaceArtifactComment()` 与 `onArtifactCommentRemoved()`。
  - **兼容引导式模型选择（Guided Model Selection）与 `XHigh`/`Extra` 推理强度**：`modelMismatch` 放行 Gemini 与 Claude 的标准思考强度后缀（`low`/`medium`/`high`/`xhigh`/`max`/`minimal`/`thinking` 及 `(Extra)` ↔ `-xhigh`），避免开启 2.39.0「引导式模型选择」隐藏界面思考等级后出现误报黄字，同时继续捕获真实的灰测或静默模型替换（如 `gemini-3.8-flash-n`）。
  - **适配 `RetrieveUserQuotaSummary` 禁用桶与储备重置（`bankedResets`）**：跳过 `disabled: true` 额度桶，防止已禁用配额被误计入或展示为 `0%`；解析 `bankedResets` 并在有可用储备重置时，于右侧面板 `Overview` 额度卡与状态栏额度悬停提示中展示剩余次数、最近到期时间与可用状态。
  - **在线同步合并内置正则规则与 2.39.0 中文词典升级**：修复开启在线同步时远程 `zh-CN.rules.json` 覆盖本地新增正则规则的问题（改为与内置规则合并，远程优先、保留本地独有规则）；内置 `i18n/zh-CN.json` 合并上游 `agy-zh-pack`（`3ca00c8`）并增补 Antigravity 2.39.0 新文案至 4,125 条，`i18n/zh-CN.rules.json` 增至 159 条（覆盖对话延后处理 Snooze、收件箱“处理中”分区/自动解决/自动置顶、已有会话路由匹配、引导式模型选择、套餐与组织按量/预付额度、储备重置弹窗、智能体表情动画、语音听写语言、消息引用与分支对话、插件面板错误提示及 Swarm 新文案）；`i18n/translator.js` 升级至 v15，新增 `banked-resets-count` 语境覆盖。
- **修复瞬态额度抖动误计「提前重置」与假周期（参考 `agy-zh-pack` `d465d39` / issue #7）**：后端短暂返回 0% 兜底周期随即恢复原周期时，自动撤销跨日/同日的假提前重置标记、假完结周期、零消耗过渡分段及异常采样点，避免周额度预测与每日明细出现误报的 `↺` 重置图标。
- **SSH 远程窗口 CDP 隔离（适配 Antigravity 2.38+ 远程会话）**：通过官方 `window.sshRemote?.kind === 'ssh'` 识别远程 SSH 窗口，跳过本地输入框状态栏注入并阻止将远程 `cascadeId` 上报给本地 sidecar，同时保留该窗口的中文界面翻译功能。
- **细化翻译器用户自定义内容排除名单（`USER_NAMED`）**：将 SSH 机器名（`conversation-hover-card-machine-name`）、凭据卡片主机名（`chat-credential-card-hosts`）与自定义智能体名称（`agent-selector-label` / `agent-selector-option`）纳入跳过列表，防止误译用户命名；同时在 `agent-selector-*` 内通过精准语境白名单保留内置固定文案（`Main Agent` / `Getting scripts...` / `New Agent Script`）的中文翻译。

## [v0.5.4] - 2026-12-04

### 改进与修复 (Fixed & Improved)
- **适配 Antigravity 2.38.0：上下文构成拆分、动态标签标题、隐私联动、同步 `preload.js` 与中文翻译升级**：
  - **上下文窗口构成拆分（`tokenBreakdown`）**：直接解析最新一次 `GetCascadeTrajectoryGeneratorMetadata`（以及只读 SQLite `gen_metadata`）自带的 `contextWindowMetadata.tokenBreakdown`，零额外 RPC 获取系统提示词、内置工具、MCP 工具、规则、技能、子代理、插件、工作流与对话历史的分项 Token 及 Top 子明细；在右侧面板 `Overview` 新增「上下文构成」彩色分布卡片（点击各类别可展开查看具体工具/提示区块明细），并在输入框状态栏上下文圆环的悬停提示中同步展示指令与工具、各分项、对话历史与可用空间。
  - **动态右侧标签标题（`setTabTitle`）**：同步 2.38.0 官方 `web/preload.js`（含 `__ANTIGRAVITY_SIDECAR_CONFIG__` / `__ANTIGRAVITY_SIDECAR_SEARCH__`、远程宿主延迟解析 `projectId`、`addArtifactComment` 的 `sidecarViewLink` 与 `window.sidecar.ui.setTabTitle()`），默认在右侧辅助面板标签页实时展示当前上下文占比与对话花费（如 `37% · $1.73`，运行中附带 `●`），可在 `Settings` 关闭并即时恢复默认 `Statusline`。
  - **联动「隐藏姓名和邮箱」隐私模式**：自动读取 Antigravity `app_storage.json` 中的 `hideAccountInfo` 开关（无需开启调试端口）；开启后 `/api/panel` 与 `/api/usage` 停止返回打码邮箱，右侧面板 `Usage` 页顶部自动切换为「隐私模式 · 套餐档次」，关闭后实时恢复。
  - **升级中文词典、正则规则与翻译器 v14**：`i18n/translator.js` 合入上游 `agy-zh-pack` v13 已离页节点跳过修复并新增按容器语境覆盖机制（修正 2.38.0 上下文窗口弹窗 `context-usage-panel` 中 `Free` 被误译为「免费」的问题，改为「可用」，并将 `75K of 512K tokens` 译为 `75K / 512K tokens`）；内置 `i18n/zh-CN.json` 更新至 3,745 条、`i18n/zh-CN.rules.json` 更新至 145 条，合并上游新增词条并补充 2.38.0 节日雪景、上下文窗口弹窗、账号隐私、自动化续写同对话、按站点管理 Cookie 与 Live Voice 通话评分等文案。
- **修复在线价格表新增模型被内置通配规则遮蔽**：`effective_model_rules()` 现在会为在线 `prices.json` 中尚未内置的模型同时生成模型 ID 与显示名称匹配规则，并按模式长度降序插入到更短的家族兜底规则（如 `gemini`、`flash`、`opus`、`sonnet`）之前，避免新发布或仅在线更新的模型（如 `claude-opus-4-5` 或未来新模型）被内置兜底规则截胡；用户显式配置的同名自定义规则仍优先保留。
- **补充 Antigravity 2.37.0 新增界面中文词条**：内置 `i18n/zh-CN.json` 增补 15 条 2.37.0 新文案（共 3,674 条），覆盖模型选择器套餐升级引导、View Usage 面板剩余百分比（`% left`）、插件缺少授权链接提示以及组织策略禁用插件/市场提示。

## [v0.5.3] - 2026-11-30

### 改进与修复 (Fixed & Improved)
- **对齐 Antigravity 2.36.0 浮动输入框、`/btw` 侧边提问与模型选择器**：
  - 最大化侧边栏中展开的浮动输入框（`aux-pane-floating-composer`）不再被注入无背景的状态栏，也不再干扰主窗格的输入框计数与会话归属识别。
  - `/btw` 侧边提问标签页（`side-question-tab-conversation`）现在可正确绑定自身的 `cascadeId` 展示独立状态栏；尚未发出首条消息的空白 `/btw` 或加载中的子代理标签页不会跨标签页误借用其他窗格的对话 ID。
  - 首页回退条优先读取模型选择器的 `data-model-label` 属性（无该属性时排除 `.google-symbols` 图标节点），避免低额度或高成本上下文时把 `warning` / `speed` / `speed_2` 图标字面量拼入模型名；首页额度组匹配支持 `Orchestrator <模型>` 命名（如 `Orchestrator Claude Opus 5.5` 正确匹配第三方额度组）。
- **同步 Antigravity 2.36.0 内置中文词典、正则规则与 `preload.js`**：内置 `i18n/zh-CN.json` 同步至 3,659 条、`i18n/zh-CN.rules.json` 同步至 133 条（来自 `agy-zh-pack` v2.0.23 / `d97b9d1`，覆盖 2.36.0 浮动输入框状态、设置搜索、git worktree 分叉、动态页、插件凭据与组织余额提示等新文案）；`web/preload.js` 同步官方 `sidecar_sdk` 新增的 `window.sidecar.auth.requestCredentialRefresh()`。
- **针对无限历史对话优化周期性目录扫描与锁内拷贝开销（适配 Antigravity 2.35+ / CLI 1.5.15+ 移除 500 条本地清理上限）**：
  - 引入带 2 秒防竞态缓冲（racy-mtime guard）的目录 `mtime` 检测（`DirStamp`）与单趟合并 `-wal` 元数据的对话库目录扫描（`scan_conv_dir`），避免对冷历史库发出无效的 `.db-wal` `stat()`。
  - `brain/`（30 秒）、`annotations/`（10 秒）、`agy CLI` 后台扫描（30 秒）与桌面端 `conversations/` 列表查询（`/api/usage` 及调价日每 5 秒刷新）在目录 `mtime` 未变且已稳定时跳过 `read_dir`，仅对热集合（近期活跃、已加载、含 `-wal`、新建待落盘或上次读取失败的对话）做增量 `stat()`，并保留 5–10 分钟及跨日全量对账兜底；`annotations/` 与 `brain/` 改为写时复制（`Arc`）索引传入锁外扫描并按增量回写，消除引擎持锁期间每 10 秒全量克隆标题表的开销；`agy CLI` 无变更周期直接复用缓存的日聚合结果。
- **修复 `/btw` 旁支与 Fork 分叉对话重复计费（参考 `agy-zh-pack` v2.0.13）**：
  - 实时引擎、今日花费汇总与持久化账本（`usage-history.json`）现在按步骤时间戳、`responseId` 与 `executionId` 识别 `/btw`（`SIDE_QUESTION`）及 Fork 从原对话继承的前缀调用；单对话累计仅统计分支自身新增调用，今日合计与每日记录跨对话去重（并允许已确认的副本会话修正早先偏高的今日计数），同时缺失 transcript 时间戳的继承步骤会自动从 `<id>.db` 的 `steps` 表回退定日；`SIDE_QUESTION` 也不再被误归为子代理。
- **修复状态栏模型名误报黄字与窄窗格 `running` 折行（参考 `agy-zh-pack` v2.0.21）**：
  - `modelMismatch` 改为仅比对 Gemini / Claude，统一 `.` 与 `-`，放行 Claude 推理强度后缀（如 `Claude Opus 5.5` ↔ `claude-opus-5-5-high`），不再对 `Orchestrator` / `GPT-OSS` 误标黄；仍能捕获真实的灰测或模型替换（如 `gemini-3.8-flash-n`）。
  - `running` 与子代理行末尾状态改由零基准宽度的 `.fill` 槽位包裹，窄窗格行尾空间不足时平滑裁切，不再在 `plain` / `pill` / `powerline` 外形下折出一行空白占位；悬停提示（`.TIP`）改用 `white-space: pre-wrap` 以保留连续空格与缩进对齐。
- **侧边面板空闲轮询降频与断连自动恢复提示（参考 `agy-zh-pack` v2.0.23 / `38438f0`）**：
  - 对话空闲且鼠标离开面板超过 60 秒时，`/api/panel` 轮询自动从 1.5 秒降频至 12 秒并暂停后台热力图刷新；页面隐藏时停止定时器；鼠标移入、点击、按键或重新聚焦时立即刷新。
  - `/api/panel` 或 `/api/live-status` 暂时连不上 sidecar（如重启或回环抖动返回 502）时显示重连提示横幅，连接恢复后即使返回内容未变也立即自动清除。

## [v0.5.2] - 2026-11-27

### 改进与修复 (Fixed & Improved)
- **macOS 与 Windows 重启询问弹窗升级为双端统一 Rust 自绘 Material 3 对话框**：替换旧版 macOS `osascript` 与 Windows `TaskDialogIndirect` 系统弹窗，零外部 GUI 框架——共享同一套 Google Material 3 布局、明暗色板与交互状态机，底层分别由 macOS 原生 Cocoa/CoreGraphics（sRGB + Retina）与 Windows 原生 `WS_EX_LAYERED` + GDI+ `32bppPARGB`（28px 抗锯齿圆角 + Per-Monitor DPI v2，保留 `MessageBoxW` 回退）绘制；精简文案并新增左下「不再询问」复选框（勾选后自动将 `relaunch_mode` 设为 `never`），支持拖拽与 `Enter`/`Esc`/`Space` 快捷键；弹窗出现后 0.7 秒内以及按住不放的 `Enter`/`Space` 会被忽略，避免在 Antigravity 里打字时误触重启或误勾「不再询问」，Windows 上用 Alt+F4 关闭等同「稍后」并保留复选框状态。对话框在独立的 `relaunch-prompt` 子进程中运行，AppKit/CoreGraphics 与 GDI+ 只在该进程里加载，常驻 sidecar 与每次 hook 调用都不加载。Windows 对话框按光标所在显示器的 DPI 确定尺寸，有任务栏与 Alt+Tab 入口（拿不到前台时闪烁任务栏按钮），绘制失败时改用 `MessageBoxW`；读屏软件可读到对话框的文字与按键说明。
- **重启询问弹窗未能给出回答时不再算作「用户拒绝」**：对话框进程启动失败、崩溃或被结束时，`relaunch.log` 记为提示失败，本次会话仍算未询问，5 分钟后重新弹出（每个会话最多 3 次）；`relaunch-state.json` 无法读写时，同一会话也不会在点「稍后」后反复弹出。
- **非调试模式启动时重启询问弹窗更快出现**：调试端口不可达的判定等待从 20 秒缩短为 3 秒，监视线程在 sidecar 启动后的前 60 秒内每 1 秒检查一次（此前固定 5 秒），弹窗由约 20–25 秒提前到约 3–4 秒；是否弹窗仍以 Antigravity 主进程命令行缺少 `--remote-debugging-port` 为准，不会因此误触发重启。
- **修复 CLI 调试命令（`status` / `live`）在 Antigravity 2.35+ 上找不到 `language_server`**：新版 `language_server`（`--standalone --subclient_type hub`）改从 stdin 读取令牌，命令行不再带 `--csrf_token`，导致不经 sidecar 环境变量的发现逻辑总是失败。现在依次尝试：旧版 `--csrf_token` 参数；新版写入的 `~/.gemini/antigravity/daemon/hub_<port>.json` 发现文件（仅当其中 pid 为正在运行的 `language_server` 时采用）；最后读取正在运行的 agy-statusline sidecar 进程环境中的 `ANTIGRAVITY_LS_ADDRESS` / `ANTIGRAVITY_CSRF_TOKEN`。只连接回环地址，探测仅调用 `GetAllCascadeTrajectories`，不会让 `language_server` 加载新对话；sidecar 内的连接方式不变。
- **按响应 ID 识别同一次调用，修复单日明细中实时调用与对话库副本重复计入**：`language_server` 返回的调用记录里没有 `requestId`，此前读取它的去重键始终为空，实时调用只能靠「对话 + 秒 + 输入/输出 token」匹配库中副本，尚未写入 transcript 的调用时间不准时会被算两次。现在实时记录取 `usage.responseId`、对话库取 usage 字段 11（本机 131/131 次调用核对一致），两者相同即为同一次调用；都带响应 ID 且不同时不再按秒级键误合并。桌面端、`agy CLI` 与实时路径共用同一套去重规则和同一个对话库解码器。
- **修复调价当天同一次调用被计两次，各处金额统一按同一套计价规则**：每日聚合此前只按模型 raw 名称分键并匹配规则，而单次调用按「raw + display」匹配，两者落到不同规则时（例如 display 为 `Gemini 4 Hydrogen (Orchestrator)`），调价当天的余量扣减对不上，同一次调用会算两次。现在每日聚合的键改存为 `raw|display`（见 ADR 0001），状态栏、侧边面板、用量页、每周额度周期与缓存未命中分析都通过同一个计价模块匹配规则和计价；调价当天统一按「仍在磁盘上的调用按各自时间计价，其余按当天中午计价」处理，此前每周额度周期在调价当天整日按中午计价。不含 `|` 的旧键视为 display 为空，计价与旧版一致，不做迁移；升级当天同一模型可能暂时分成新旧两行，总量不变——调价当天的余量按每个聚合键扣减（先扣同键的调用，旧键再扣同一 raw 名称的调用），旧键与新键匹配到不同规则时也只计一次，每个键的余量按自己的规则计价。截止时间正好落在某天结束（次日 0 点）时，那一天不再按调价日处理。
- **修复 Windows 开机后不久启动 sidecar 时崩溃**：Windows 上 `Instant` 从开机时刻起计且不能早于开机，此前主循环与 CDP 轮询用 `Instant::now() - 60s` / `- POLL_EVERY` 表示「立即到期」，开机后一分钟内启动 sidecar（例如登录后自动启动）会直接 panic。现在改为 `Option<Instant>`，`None` 表示尚未执行、首轮立即执行，行为不变。
- **修复午夜进入夏令时的时区把全部历史对话算作「今天」**：在 00:00 进入夏令时的地区（如 `America/Santiago`、`America/Asuncion`、`Asia/Beirut`、`Africa/Cairo`），切换当天本地 00:00 不存在，此前「今天起点」退回为 0，所有历史对话都会被当作今天加载并计入今日花费；按日期求当天起点的 `day_start_ms` 在这一天返回空值，部分每日统计会跳过或改用兜底值。现在两者统一取当天第一个存在的本地时刻（例如 01:00）；整天被跳过的日期（如萨摩亚 2011-12-30）取下一天的起点。
- **侧边面板打开未加载的对话时不再卡住状态栏**：此前面板请求在持有引擎锁期间同步读取对话本身、整棵子代理树和 transcript 里提到的历史子代理（language_server RPC 或对话数据库），子代理较多时状态栏刷新会一起等待。现在面板请求与引擎循环共用同一套「规划 → 锁外读取 → 合并」流程，只读取还没加载的对话，每次请求最多读 4 轮、每轮最多读 24 个数据库，其余由引擎循环补齐；面板加载不会淘汰对话，读取失败也不再显示在状态栏的错误里。
- **引擎持锁期间不再读取任何文件，也不再查找 language_server**：未连接时查找 `language_server`（启动 `ps`/`lsof`、探测端口）改为在锁外进行，此前找不到时每轮都在锁内查找、面板请求一直等待；对话 transcript（用于给调用标注时间和标签）的增量读取并入对话读取计划，与 language_server / 数据库读取一起在锁外进行，合并时若已有另一次读取先合并则丢弃、下一轮重读；历史子代理线索只依据每 30 秒一次的 `brain/` 目录扫描判断是否存在，不在锁内逐个检查目录；侧边面板标题只使用每 10 秒刷新一次的 annotation 缓存，新建对话的标题最多晚 10 秒出现；调价当天状态栏「今日」所需的对话库与 `agy CLI` 调用改为在锁外每 5 秒读取一次，状态栏与面板只用读好的副本。面板读取对话库期间若 language_server 刚好加载了该对话，同一请求内会改从 language_server 重读，不再显示一次空数据。
- **对话库中一行无法解析时不再丢掉整个对话的用量**：此前一行异常就会让整个对话库读取失败，首次补算历史时该对话的历史会永久缺失；现在该行按无用量记录处理，读取中途出错时保留已读的行。同一响应 ID 先被无 ID 副本匹配后，后续副本不会再被重复计入；实时调用与对话库副本合并时采用对话库记录的时间，尚未写入 transcript 的调用不会被算到错误的日期或价格档。

## [v0.5.1] - 2026-11-26

### 改进与修复 (Fixed & Improved)
- **子代理改为调用 Antigravity 原生侧边栏标签页打开**：移除原先点击「打开」时调用 `toggleConversation` 切换主窗口到旧版全屏子代理路由的行为（该行为会劫持当前主对话并迁移 sidecar 标签页，在切回侧边栏会话时还易误触宿主的隐形归档按钮）；现在对当前窗格已加载的直属子代理改用 `toggleAuxPane({ tabType: 'subagentView', ... })` 在右侧辅助栏打开原生子代理标签页，对跨会话预览、嵌套或历史仅落盘子代理则降级为面板内「详情」查看（附「← 返回主对话」按钮），并修复切换会话/子代理时顶部下拉框「当前窗格」标题错位问题。
- **Windows 重启询问弹窗升级为原生 `TaskDialogIndirect`**：替换原先通过 `powershell.exe` 调起的 `WScript.Shell.Popup`（无高分屏 DPI 感知且为旧版经典控件样式）；在 MSVC 构建中嵌入 ComCtl32 v6 与 Per-Monitor DPI v2 应用清单（附运行时 SxS 激活上下文与 `MessageBoxW` 回退），按钮改为与 macOS 一致的「立即重启 / 稍后」，并支持系统深色标题栏与主标题/正文/脚注层级。

## [v0.5.0] - 2026-11-26

### 新增 (Added)
- **侧边栏面板原生柔面 UI 重构**：全面重设计右侧辅助面板（`AUX_PANE`）的 5 个标签页，采用基于宿主 CSS 变量的无边框柔面色阶体系（自动适配 Antigravity 明暗主题）；顶部状态栏预览支持一键折叠/展开（切入外观页时自动展开），导航升级为胶囊式标签栏。
- **概览页独立速度卡片与额度预计消耗**：上下文窗口与 Prompt 缓存改用双圆环主卡；费用区新增 Token 构成占比色条；将「速度与延迟」拆分为独立卡片并加入 TPS 渐变趋势折线图；Antigravity 额度卡片内嵌每周额度预计消耗/耗尽时间与容量估算（`cap ≈`）。
- **用量页新增独立日历热力图**：重构用量页层级——顶部聚焦今日 KPI 与今日缓存未命中提示；「花费趋势与每日明细」自带 `7天 / 30天 / 全部` 切换，优化多模型堆叠柱状图比例与辅助参考线；新增独立的**「活跃度热力图」**卡片（展示近 20 周至最长 400 天全量历史，支持按花费 / Token / 调用切换、悬浮查看当日各模型明细、点击直接下钻单日调用，并统计活跃天数、连续天数与单日峰值）。
- **设置页与外观页交互升级**：设置页顶部整合「调试连接状态 + 版本更新」柔面横幅与可展开诊断卡；原生复选框升级为平滑开关，12 项状态栏分段改为带勾选图标的胶囊标签云，补充说明收入可点击的 `?` 抽屉；外观页改为双列柔面配色卡与胶囊分段控制器。

### 改进与修复 (Fixed & Improved)
- **修复 `language_server` 内存持续增长**：此前 sidecar 会向 `language_server` 查询它尚未加载的对话（当天所有对话与子代理、历史子代理补全、面板切换的对话），每次查询都会让其把整段对话载入内存且直到 Antigravity 重启才释放，大量子代理时可涨至数 GB。现在只对 `language_server` 已加载的对话调用接口，其余对话改为只读读取 `conversations/<id>.db`（含用量、上下文、压缩点、子代理归属与工作区），统计结果不变。
- **Agent Team / 大量子代理场景性能优化**：
  - Hook 不再每次都触发全量刷新：轨迹列表 Hook 后最快 1.5 秒刷新一次，额度在 Stop 后最快 30 秒刷新一次，引擎循环最快 250ms 一轮。
  - 移除 `PostToolUse` Hook，避免每次工具调用都同步拉起一次进程。
  - 只实时轮询状态栏能显示的子代理（每个根对话 4 个），步骤列表从末尾附近开始拉取。
  - 仅用于今日花费统计的屏幕外对话最多每 5 秒刷新一次；每轮最多读取 24 个对话库；没有对话库的对话失败后退避 60 秒。
- **长时间运行不再内存增长**：
  - 屏幕外、非今日且 10 分钟未用的对话、子代理步骤、Hook 与 git 缓存会被回收。
  - transcript 补同步只在对话变化后 10 分钟内进行。
  - CLI 调用缓存按 32 天裁剪。
  - 额度采样对所有账号统一按 8 天裁剪。
  - CDP 会话每 60 秒释放 V8 保留的 console 对象，且不再解析 console / 异常事件。
- **面板与用量页加速**：
  - 引擎锁只在规划与合并时持有，语言服务器请求、SQLite、目录扫描与 git 均在锁外执行，面板请求不再被慢调用卡住。
  - 用量页按对话库签名进程级缓存调用记录（同机重复请求由约 41ms 降至约 1ms）。
  - 面板会话标题每 10 秒在锁外刷新一次；「调用」页只下发最近 300 条（附总数）。
  - 面板轮询改为串行，页面隐藏时暂停。
  - 用量历史与采样文件在释放锁后写盘。
- **其他稳定性改进**：CDP WebSocket 握手增加超时；状态栏列对齐改为批量读写以避免反复强制布局；单日明细刷新定时器不再泄漏；今日花费按对话缓存，价格匹配不再逐条分配内存。
- **macOS 调试模式重启修复与加固**：修复 PID 回绕后 `target_app()` 误将 `Antigravity Helper (Renderer).app` 识别为主应用导致重启无响应的问题（过滤嵌套 Helper 子包及 `--type=` / `--import=` 进程并校验主程序路径）；重启脚本改用 `ps` + `awk` 字面匹配 PID 与参数化 `osascript`，并支持 `osascript quit` → `SIGTERM` → `SIGKILL` 逐级退出。
- **进程校验状态同步**：CDP 调试端口连接后同步更新 `relaunch-state.json` 中的 `last_flag`，发起重启时清空旧状态，且已连接时不再显示过期的 `进程校验: noflag`。
- **重启弹窗确认与超时恢复**：将 Settings 页手动重启按钮由内联二次点击改为主题自适应的模态确认弹窗（存在运行中对话时标红提示），并增加 20 秒退出超时自动恢复机制，避免异常时按钮卡死。

## [v0.4.0] - 2026-11-25

### 新增 (Added)
- **400 天用量看板与 `agy CLI` 合并**：历史保留期扩展至 400 天，新增「全部」视图（超过 62 天自动按周合并）；只读扫描 `~/.gemini/antigravity-cli/conversations/*.db`（配合 `conversation_summaries.db` 与 `cli-index.json`），将桌面端与 `agy CLI` 用量合并统计，状态栏花费悬停可查看今日 CLI 占比。
- **6 类缓存未命中归因分析与高价提醒**：自动识别上下文压缩、空闲超时、切换模型等 6 类缓存未命中并量化浪费费用；新增可配置单次高价提醒阈值（`costly_call_usd`，默认 `$0.50`），触发时状态栏显示高亮 `⚡` 徽章并在悬停提示展示归因详情。
- **上下文压缩摘要查看器**：Overview 与 Turns 页支持点击压缩节点按需查看完整压缩摘要（读取本机 `transcript_full.jsonl`，受面板令牌鉴权保护且不落盘复制）。
- **单日明细与筛选增强**：单日下钻支持「按次调用 / 按对话」双视图切换，新增来源（桌面 / CLI）、模型标签、仅看缓存未命中筛选与加载更多分页。
- **每周额度周期状态机**：支持同日多周期分段净变化累计、提早重置检测与 `↺` 标记、按周期起点精算容量（`cap ≈`）、过往周期容量记录以及历史采样回放。
- **中文界面 v12 与 Swarm 同步翻译**：同步 `agy-zh-pack` v2.0.12（3,469 条词典、111 条正则规则）与翻译器 v12；支持 Swarm 面板 iframe 同步翻译，新增全局临时切回英文快捷键（macOS `Ctrl+Option+E` / Windows `Ctrl+Alt+E`，跨窗口与 Swarm 同步，不改配置）。
- **侧边栏卡死自恢复**：CDP 监听自动检测并重载卡死在 `"plugin unavailable"` 的侧边栏面板。

### 改进与修复 (Fixed & Improved)
- **鉴权与数据安全**：`GET /api/checkpoint` 强制校验 `X-Sidecar-Token` 面板令牌（前端改经 `window.sidecar.fetch` 请求）；移除原子写入失败时的截断降级路径，损坏的配置文件或历史 JSON 自动备份为 `*.bad-YYYYMMDDHHMM.*` 而不静默覆盖。
- **并发与用量准确性**：用量页改为短锁快照 + 锁外读取与单请求 `DayCallCache`，避免阻塞状态栏实时刷新；单个损坏的 CLI 会话库不再阻断其余正常库更新；调价日明细不完整时保留持久化日汇总总量；跨午夜首次调用引入前一日对话基准避免漏算缓存未命中；周额度 `capExact` 仅在所有非空边界日均有明细时标记为精算。
- **界面与翻译细节**：压缩摘要面板增加请求序号防乱序覆写；周视图平均线改按图中活跃周实际花费计算；保存其他设置时不再重置临时英文状态；关闭中文前先执行 `restoreAll()` 彻底还原 Swarm 规则译文；修复子代理结束补拉重试时机并将 CDP `/json/list` 超时提升至 4 秒。

## [v0.3.0] - 2026-11-23

### 新增 (Added)
- **每日用量看板与历史补算**：右侧面板新增 `Usage` 标签页（今日 4 格 KPI、7/30 天按模型堆叠柱状图、每日汇总表与单日逐次调用下钻）；首次运行后台只读打开 `conversations/*.db` 补算历史天数；按账号隔离追踪每周额度净变化、容量估算（`cap ≈`）与重置预估（`est`）。
- **分层主题画廊与外观定制**：新增 `Theme` 标签页，提供 8 套明暗双版配色（Cometix / Catppuccin / Tokyo Night / Rosé Pine / Gruvbox / Nord / Dracula / Mono）实时预览卡片，以及外形（`plain`/`pill`/`powerline`）、额度进度条（`thin`/`cells`/`ring`/`none`）、信息密度与 4 种内联图标样式。
- **更新中心与在线数据同步**：`Settings` 新增更新中心，支持 GitHub Releases `SHA256SUMS` 校验一键自更新（含备份回滚与 `.git` 开发目录保护），以及按 commit SHA 同步 `agy-zh-pack` 词典、规则与官方价格表；自动适配环境变量与 macOS/Windows 系统代理。
- **价格体系与子代理步骤时间线**：支持 Claude 5 分钟缓存写入计费、按生效时间分时调价（含 Gemini 4 Carbon/Argon 与 3.8 Flash 调价日）及在线价格覆盖；子代理树形行按需增量拉取步骤，展示审批等待（`WAITING`）、实时耗时与最近 5 步时间线悬停提示。
- **跨平台调试模式重启守卫**：支持 macOS 与 Windows 一键以 `--remote-debugging-port=0` 重启 Antigravity，提供 `不处理 / 弹框询问 / 自动重开` 策略并在触发前核验主进程命令行防误重启。
- **中文界面翻译器 v10**：同步 `agy-zh-pack` 2.34.0 词典与翻译器 v10，关闭中文时即时还原英文无需刷新窗口。

### 改进与修复 (Fixed & Improved)
- 修复历史调用按实际时间戳归属日期、历史子代理补算及跨天对话花费显示不准确的问题。
- 优化状态栏自绘悬停提示（不被重绘打断）与空闲占位防跳行布局。
- 修复 Linux 目标上的 Clippy 警告；重写中英文 README、补充状态栏预览图并将开发文档迁移至 `docs/`。

## [v0.2.0] - 2026-11-20

### 新增 (Added)
- **原生 Rust Sidecar 与输入框状态栏**：直接读取本机 `language_server` 只读接口并配合本地 Hooks 即时唤醒，经 CDP 向主窗口输入框上方注入两行状态栏（模型、Git 仓库状态、上下文占比与压缩徽章、Prompt 缓存命中率、折算花费、TTFT、输出速度、5h/7d 额度与子代理行）。
- **右侧辅助面板（`AUX_PANE`）**：提供顶部实时状态栏预览、Overview、Turns 与自动保存的 Settings（含 12 项分段独立开关）。
- **可选中文界面与调试重启**：集成 `agy-zh-pack` 中文词典，支持从面板触发带调试端口重启。
- **跨平台启动与 CI/CD**：移除 sidecar 与 hook 启动对 POSIX shell 的依赖以兼容 Windows；接入 GitHub Actions 自动化检查以及 macOS Universal / Windows x64 发版打包。

### 改进与修复 (Fixed & Improved)
- 统一由实时引擎驱动右侧辅助面板，移除旧版 transcript 桥接代码。
- 修复 Antigravity 重启后查找未加载对话、按模型列表匹配首页额度组、跟随系统明暗主题、`language_server` 断开后自动退出以及面板轮询同步等问题。

[Unreleased]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.13...HEAD
[v0.5.13]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.12...v0.5.13
[v0.5.12]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.11...v0.5.12
[v0.5.11]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.10...v0.5.11
[v0.5.10]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.9...v0.5.10
[v0.5.9]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.8...v0.5.9
[v0.5.8]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.7...v0.5.8
[v0.5.7]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.6...v0.5.7
[v0.5.6]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.5...v0.5.6
[v0.5.5]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.4...v0.5.5
[v0.5.4]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.3...v0.5.4
[v0.5.3]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.2...v0.5.3
[v0.5.2]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.1...v0.5.2
[v0.5.1]: https://github.com/BlueOcean223/agy-statusline/compare/v0.5.0...v0.5.1
[v0.5.0]: https://github.com/BlueOcean223/agy-statusline/compare/v0.4.0...v0.5.0
[v0.4.0]: https://github.com/BlueOcean223/agy-statusline/compare/v0.3.0...v0.4.0
[v0.3.0]: https://github.com/BlueOcean223/agy-statusline/compare/v0.2.0...v0.3.0
[v0.2.0]: https://github.com/BlueOcean223/agy-statusline/releases/tag/v0.2.0
