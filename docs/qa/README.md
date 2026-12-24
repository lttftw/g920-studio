# G920 Studio v0.6.1 — QA 记录（2026-12-24）

设备：XST G920PRO（PMW3395 + JM03），VID `25A7`。  
本页先记录 **v0.6.1 Windows 安装包（静态 CRT + 图标 + per-user 安装器）与标题短横线移除**、**v0.6.0 总览事实化 / 页头精简 / 移除只读模式**、**v0.5.0 硬朗紧凑化与设备预览修复**、**v0.4.0 界面美化（深/浅双色主题、配色、布局、文案）**、**v0.3.1 六实体键/K6 静音标注更正**、**v0.3.0 按键映射写入**、**v0.2.1 跑马单色修复**、**v0.2.0 主灯/休眠时间写入**、**v0.1.5 超时放宽 / 假断联修复**、**v0.1.4 完整快照自动刷新**、**v0.1.3 可调轮询间隔**、**v0.1.2 主灯语义修复** 与 **v0.1.1 插电双链路修复验证**；后面的 v0.1.0 测试是修复前的历史证据。

## v0.6.1 标题短横线移除（2026-12-24 12:03–12:10）

**用户反馈**：去掉每个标题上不明意义的短横线。

**改动**：删除 v0.5.0 加的 `rule(color)` 28×2 px 短强调线全部 **23 处**（页头大标题上方、总览/灯光/设备 hero 眉题上方、各页卡片标题上方）及 `widgets::rule` helper。标题只保留文字；保留 `hline` 浅色分隔线、卡片顶部 1px 细线、hero 2px 主题色顶边、告警/Toast 左侧色条与状态/DPI 色点（非标题装饰）。版本 v0.6.1；其它功能不变。

**验证**：`cargo test` → **88 passed，2 ignored**；`--bin` → **2 theme tests passed**；源码检索 `rule(` 无剩余；v0.6.1 截图 10 张在 `docs/screenshots/v061/`；OCR：overview 标题上移至 y≈79、无裁切，`buttons_light` 页脚 `v0.6.1`、无只读保护/解锁按钮，设备 hero 完整。**未写设备**；设备仍为 `0ee8f278…5da4e` 流光、active 3、sleep 30、原始 K1–K6；无 G920Studio 进程。UI 构建哈希见下方安装包节（最终静态 CRT + 图标版 GUI 为 `9f9225ce…c1e2`）。详细：[`rule_removal_v061.md`](../../../_analysis/ui_v061/rule_removal_v061.md)。

## v0.6.1 Windows 安装包（2026-12-24 14:10–14:35）

**用户确认**：不需要 CLI；MSVC 依赖静态编译或打包；MIT；图标可用 SVG/脚本画抽象鼠标。

**实现**：

- 图标：`assets/app-icon.svg`（深色圆角方底 + 青→紫→粉抽象鼠标、滚轮、灯条）→ `tools/make_icon.py`（Edge 无头渲染 + Pillow）→ 七尺寸 `assets/app.ico`；`build.rs` 用 `llvm-rc` 嵌入 ICON/GROUP_ICON + VERSIONINFO（0.6.1 / G920 Studio / XINSHUNTIAN / MIT），仅 GUI 链接。
- 静态 CRT：`RUSTFLAGS='-C target-feature=+crt-static' cargo build --release --bin g920-studio`；导入表无 `VCRUNTIME140.dll`、无 `api-ms-win-crt-*`，仅系统 DLL；无需 VC++ 运行库。
- 安装器：Inno Setup 6.7.3 + 官方简体中文语言（6.5.0+）；`installer/G920Studio.iss`，固定 AppId `{D9C4A7E2-3B61-4F8A-9E52-7A1C6D0B8F34}`，`PrivilegesRequired=lowest`，安装到 `%LOCALAPPDATA%\Programs\G920 Studio`，Win10/11 x64；`LicenseFile=LICENSE.txt`（MIT）；`SetupIconFile=app.ico`；开始菜单 3 快捷方式 + 可选桌面快捷方式 + 卸载项；`CloseApplications=yes`；卸载保留 `%LOCALAPPDATA%\G920Studio`。
- payload 仅 6 文件：`G920Studio.exe`、`LICENSE.txt`、`LICENSE-LUCIDE.txt`、`LICENSE-GPUI-APACHE.txt`、`THIRD-PARTY-NOTICES.txt`（`tools/make_notices.py` 生成，317 crates）、`README.txt`。**不含 xstctl、源码、历史测试数据、OemDrv/固件**。

**实装验证**：

1. 静默安装退出码 0；6 payload + `unins000.*`；无 `xstctl.exe`；开始菜单 `G920 Studio` 3 个 .lnk；HKCU 卸载项 DisplayVersion 0.6.1、InstallLocation/UninstallString 正确。
2. 已安装 GUI 以 DEMO/light 启动并截图 `installed_overview_light.png`；exe 哈希与静态构建一致。
3. 运行中再安装：Restart Manager 找到并关闭 G920 Studio，安装退出 0，无需重启。
4. 静默卸载退出 0：安装目录、开始菜单组、HKCU 卸载项全部删除；`%LOCALAPPDATA%\G920Studio` 卸载前后均为 70 文件 / 68 备份（保留）；无残留进程。

**交付哈希**：安装器 `77545d9ed5285c8f80d76df0e4b512c9684637d232121ebf7b5a596b613562f8`（5.88 MB）；静态 GUI `9f9225ce57e40e73e831a383efa7ebf9d7708a5bfc3984de348f835dbe78c1e2`（13.52 MB）；`xstctl.exe` 仍为仓库开发用 `3b0a8e01…dafc`，不随安装包分发。详细：[`installer_v061.md`](../../../_analysis/installer/installer_v061.md)。

## v0.6.0 总览事实化、页头精简、移除只读模式（2026-12-24 11:44–11:55）

**用户需求**：总览“3395”信息框内“为3395而生的现代上位机”删掉，用鼠标型号/厂商等信息替换，其他地方也不要这种风格句子；顶部 overview 行删掉，每页大标题下的小标题也删掉；已有写入确认环节，不需要只读模式。

**实现**：

- 总览 hero：眉题 `厂商 / XINSHUNTIAN / 新顺天`；标题 `XST G920PRO`；规格 `PMW3395 传感器 · JM03 控制器 · 2.4G / 有线双模`；动态标签 `{n} 档 DPI / {hz} Hz 回报率 / {s} s 休眠`；保留 `3395` 装饰大字；高度 148→166。灯光 hero 的“安静，但有自己的光。”→“主灯与 DPI 灯效”+ 事实说明；UI 宣传式短句审计无剩余命中；README 顶部 tagline 同步事实化。
- 页头：删除 `{PAGE} / XST G920PRO · 上次读取` 整行与每页副标题整行；移除 `Page::eyebrow()/subtitle()`；页头只剩短强调线、大标题、主题/刷新按钮。
- 移除只读模式：删除 `write_unlocked` 字段、`toggle_write()`、页头 `只读保护/写入已解锁` 按钮、底栏只读分支与 `解锁写入` 按钮；`can_edit()` 改为 `online && draft.is_some()`；灯光胶囊“可编辑·草稿/只读保护”→“草稿·未应用/设备离线”。保留“应用更改”确认 → 自动备份 → 基线校验 → 写入 → 逐字节回读；数据级只读（K6 静音媒体、未验证动作、K7 起槽位）不变。
- 版本 v0.6.0。

**验证**：`cargo test` → **88 passed，2 ignored**；`--bin` → **2 theme tests passed**；截图 10 张在 `docs/screenshots/v060/`，OCR 确认：overview 无 eyebrow/副标题/上次读取、hero 为厂商+型号+规格；全页无 `只读保护/解锁写入`；灯光无宣传语；设备 hero 仍完整；页脚 v0.6.0。**v0.6.0 未写设备**；无 G920Studio 进程。交付哈希：GUI `e77f7aba411d92b38506d2500848ae59db336631ebe5cc9c92627a8f05681a41`，CLI `d48943acc380be9bb7b655288af07caef6834891306e5647af3c78855c5bbcdd`。详细：[`cleanup_v060.md`](../../../_analysis/ui_v060/cleanup_v060.md)。

## v0.5.0 硬朗紧凑化 + 设备预览框修复（2026-12-24 11:15–11:30）

**用户需求**：去除圆角边框，改用较浅较短的分隔线，整体更硬朗紧凑；设备与备份页上半部分预览框上下显示不全。

**设备预览裁切根因 / 修复**：`device_hero` 位于滚动 flex 列但缺 `flex_none()`，自身又设 `overflow_hidden`，被压缩后上下内容被裁（v0.4.0 截图 OCR 只剩 `XST G920PRO` 和右侧胶囊）。v0.5.0 加 `flex_none()`、移除 `overflow_hidden`，图标 64→52、内边距 24×18；修复后 OCR 完整出现“设备在线 · 当前 profile 0”“XST G920PRO”“XINSHUNTIAN · PMW3395 · JM03 控制器”、接收器厂商与 VID/PID/电量行。

**样式**：

- 移除全部卡片/按钮/胶囊/tile/输入框的 `rounded_xl/lg/md`；`rounded_full` 只保留三处圆点（`dot`、总览当前 DPI 色点、灯光当前 DPI 色点）。胶囊改为左侧 2px 色条方标签；开关、进度条、预览、色板改直角。
- 新增 `LINE`（深 `#182330` / 浅 `#E7EDF4`）浅分隔线 token：`hline`、`card()` 顶部 1px 线、内嵌框线、未选中 tile 边框均使用；`card()` 去四边外框改为扁平底 + 顶线；警示/Toast 改左侧 3px 色条；新增 `rule(color)` 28×2 px 短强调线，插入页头、hero 与各卡片标题。
- 紧凑：内容 24/14/12、侧栏 236/12、页头 pb3、正文 gap3/pb3、卡片 p4（统计 p3）、hero 148/176、按钮 32/27/22、开关 34×18、导航 34；全 UI `border_1` 从 36 降至 13（仅交互控件）。

**验证**：`cargo test -p g920-studio` → **72 lib + 14 integration + 2 doc = 88 passed，2 ignored**；`--bin` → **2 theme tests passed**；10 张 v0.5.0 深/浅截图在 `docs/screenshots/v050/`，OCR 无右/下裁切且设备 hero 完整；页脚 `v0.5.0`。**v0.5.0 未写设备**。

**交付**：`G920Studio.exe` SHA-256 `a317d0351a243c37adf0a7beedaac4d949fb3f72cfcfad5a6ffabc126712e73a`；`xstctl.exe` SHA-256 `6705cf8b909b2be9821ab74d6b791cbe6ccd3b79315833ff7279a6453532e6c0`。用户 11:15 启动的 v0.4.0 窗口仍在运行，旧 exe 已改名 `G920Studio-v0.4.0.exe`，新的 v0.5.0 已放到 `G920Studio.exe`。详细：[`hard_edge_v050.md`](../../../_analysis/ui_v050/hard_edge_v050.md)。

## v0.4.0 界面美化（2026-12-24 10:13–11:15）

**用户需求**：深/浅双色主题；调整主题色搭配、增加色彩；去除多余提示文字；对齐各界面边距、统一样式。

**实现**：

- `theme.rs`：`ThemeMode` + 运行时 `AtomicU8`；`c()` 在浅色下通过 `light_hex()` 翻译全部深色 token/页面原色，`gradient()` 同步；新增 `PINK/ORANGE/SKY/TEAL` 与对应浅色；`on_accent()` 保证主按钮/开关对比度。新增内嵌 `sun.svg` / `moon.svg`。
- 页头主题按钮（浅色/深色）→ `toggle_theme()`：切换、toast、日志、保存 `settings.json` 的 `theme`；`load_theme()` 启动读取；`G920_THEME=light|dark` 开发/截图覆盖；`save_settings` 保留轮询间隔与主题。只改本机 UI 偏好，不写 EEPROM。
- 工作区强调色：总览青 / 性能紫 / 按键粉 / 灯光琥珀 / 设备绿；总览数据卡绿青紫橙；按键动作分组青紫橙；设备备份绿、轮询天蓝；性能选中态由青改紫、待应用粉色。
- 布局：内容 `px28 pt20 pb16`、侧栏 252/内边距 16、页头 `pb4`；所有页面正文 `mt2`、`gap4`、`pb4`；空态 `pt2`；主卡片 `p5`、紧凑统计卡 `p4`；按键原始表 6 槽等分铺满；hero 左右 28。
- 文案：删除性能/按键/灯光顶部重复只读横幅（保留底栏 + 页头锁）；删除按键整张长说明卡；缩短副标题、hero 介绍、卡说明、空态、协议/备份/poll 解释、action bar 与 toast；保留备份、回读、左键、K6 静音、校验异常等关键安全信息。

**验证**：

- `cargo test -p g920-studio` → **72 lib + 14 integration + 2 doc = 88 passed，0 failed，2 ignored**（核心无回归）。
- `cargo test -p g920-studio --bin g920-studio` → **2 passed**（`ui::theme::tests::light_palette_has_readable_contrast`、`theme_round_trips_through_mode_strings`）；日志 `cargo_test_v040_bin.log`。
- v0.4.0 最终构建截图 10 张：`docs/screenshots/v040/{overview,performance,buttons,lighting,device}_{dark,light}.png`（`G920_DEMO=1`，1938×1269）；全部页面 OCR 无右/下裁切；`buttons_light` 确认「实体按键 · K1–K6」、K6「静音（媒体键，只读）」、页头「深色」、页脚 `v0.4.0`。
- 主题持久化：隔离数据目录预置 `settings.json={"poll_interval_secs":20,"theme":"light"}`，不设 `G920_THEME` 启动 → 截图像素为浅色（侧栏 `#FFFFFF`、hero `#E3F5FB`），页头显示「深色」。`G920_THEME=light|dark` 两套均能渲染。
- 限制：主题按钮真实鼠标点击未自动化（与既有 GUI 点击限制相同）；已分别验证两种主题渲染与 settings 读取路径。

**交付**：`dist/G920Studio.exe` SHA-256 `dc02fd81930be2cc8529be6513020d293888ceebd6c28cb89b6d8f58f7947062`；`xstctl.exe` SHA-256 `5b93c572df22218b6368762d9f7374c0e3b1c23ec3b3d0af8c9a405baca19430`（v0.4.0）。

**设备**：v0.4.0 未写设备，仅 UI/本地设置变更；最后确认真实状态仍为 `0ee8f278…5da4e`、流光、active 3、sleep 30、K1–K6 原始、K6 静音媒体。详细记录：[`theme_ui_v040.md`](../../../_analysis/ui_v040/theme_ui_v040.md)。

## v0.3.1 实体按键数量与 K6 静音标注更正（2026-12-24 10:00–10:04）

**用户测试通过后补充**：K6 媒体键当前效果是**静音**；除此之外**不存在 K7 及以后的实体按键**，可以删掉。

**更正**：

- `WRITABLE_KEY_COUNT` 10 → **6**：只允许编辑 K1–K6（EEPROM 槽 0..5）；`key_edits.index >= 6` 在 `validate` 拒绝；左键保留规则、`changed_count`、GUI 循环都只算 6 个实体键。
- 按钮页只显示 **K1–K6（3+3 布局）**与 6 槽原始表（`0x60–0x77`）；K7 起的行、tile 说明全部删除；K7 以后/槽 11 的 EEPROM 残留记录只读保留、不展示、不写。
- K6 明确显示 **“静音（媒体键，只读）”**：`05 00 00 50` + 0x1A0 组合数据（consumer 0xE2 = Mute），不重写其记录/0x100 数据区；把 K6 改成直接动作仍只写 4 字节记录，旧静音组合数据保留但不再生效。
- 安全范围标签 `key_slots[0..6]`；合同测试只读范围 `0x78..0xA0`；文档同步。

**验证**：`cargo test -p g920-studio` → **72 lib + 14 integration + 2 doc = 88 passed，0 failed，2 ignored**（测试数量不变，边界改为 6）；v0.3.1 真实设备按钮页截图 OCR：标题“6 个实体按键（K1–K6）”、K6 行“静音（媒体键，只读）”、页脚 v0.3.1；**本次未写设备**，当前仍为 `0ee8f278…5da4e`、active 3、sleep 30、原始 K1–K6。

**交付**：`dist/G920Studio.exe` v0.3.1 SHA-256 `69f271cd71db1fcdd7b4bd07544072ec8fa95e7688c5ba83008757d151dae48f`；`xstctl.exe` v0.3.1 SHA-256 `ab2fe856a9f264bf7bad5d184711967e753a1732093235c8eba11121ce507e53`。截图：[03-buttons.png](../screenshots/03-buttons.png)（v0.3.1）。详细记录：[`key_mapping_v030.md`](../../../_analysis/roundtrip/key_mapping_v030.md)（含 v0.3.1 更正）。

## v0.3.0 按键映射写入（2026-12-24 09:30–09:48）

**范围（v0.3.1 更正为 6 个实体键）**：K1–K6 可映射到已验证直接动作：未分配、鼠标左/右/中键、前进/后退、DPI +/−/Loop、火力键、RGB 开关、灯效切换。每槽写 4 字节 `[code0,code1,code2,0x55−sum]`（`0x60+4*i`），只改实际变化的槽。媒体/键盘复合动作（0x05 + 0x100 组合数据）、组合键、宏、K7 起无实体键槽位仍只读；K6 当前为静音媒体键，只读显示。

**依据**：动作码来自原版 `keyinfo_to_hardware_code`（`FUN_004103e0`）低 24 位；写入格式由 `FUN_00451640` 证实（`[low,mid,high,0x55−sum]`）；标签/顺序由 `FUN_00414d50` + text.xml 124–138 与用户物理按键确认。修正：K4=后退（`01 08 00`）、K5=前进（`01 10 00`）；K6 当前为媒体键（记录 `05 00 00 50`，0x1A0 组合数据 = 静音），界面改为“媒体 / 键盘动作（只读）”，不再误标“DPI 循环”。

**核心/GUI**：`ConfigDraft.key_edits`、`KeyEditDraft`、`KEY_ACTIONS`；`plan_patch` 单槽 4 B 补丁 + 左键保留规则 + 拒绝未知/媒体码；`APPLY_SAFE_OFFSETS` 加 `(0x60,4,"key_slots[0..10]")`；`changed_count` 计入按键；`build_core_draft` 仅发送变化槽；按钮页重写为“键列表 + 动作 tile + raw/校验预览 + 恢复此键”，复用 action bar/只读提示。

**实机验证（v0.3.0 release，2.4G，基线 `0ee8f2…5da4e`）**：

| 测试 | 写入补丁 | 回读 | 用户确认 |
|---|---|---|---|
| K3 滚轮中键 → 鼠标右键 | `key_slots[2] 0x68 01 02 00 52` | `verified=true`，SHA `558160cb…e011` | “滚轮点击变成了右键菜单” |
| K4 侧键 → 鼠标右键 | `key_slots[3] 0x6C 01 02 00 52` | `verified=true`，SHA `85a8b6b7…a0e6` | “靠后的后退键弹出右键菜单”（K4=后退、K5=前进） |
| K3 → DPI + | `key_slots[2] 0x68 02 02 00 51` | `verified=true`，SHA `74158b14…196d` | “DPI 升高了一档”（active index 3→5） |

**恢复**：写回 `key_slots[2]=01 04 00 50`、`key_slots[3]=01 08 00 4C`、`active_dpi_index=3`；最终 SHA 精确回到 `0ee8f278799388aa505663e8d0aa25a8edecaa5d24ec5fb6615f4d229685da4e`，原始 K1–K6 全部恢复、K6 仍是 `05 00 00 50` 静音媒体记录；0x100 组合区未动。当前设备为用户选定的流光 `00 00 00 00 03 98 ba 00 55`、active 3、sleep 30。

**测试**：`cargo test -p g920-studio` → **72 lib + 14 integration + 2 doc = 88 passed，0 failed，2 ignored**；新增动作表/校验/单槽 4 B 补丁/保留其它槽/左键规则/媒体码拒绝/no-op 测试。日志：[cargo_test_default.log](cargo_test_default.log)。v0.3.0 按钮页截图：[03-buttons.png](../screenshots/03-buttons.png)。详细记录：[`key_mapping_v030.md`](../../../_analysis/roundtrip/key_mapping_v030.md)。

**交付**：`dist/G920Studio.exe` v0.3.0 SHA-256 `16bd0470ebc84d31c67739003e40fe9cfa833548d3e44203438b133a2dcb0d4d`；`xstctl.exe` v0.3.0 SHA-256 `d1cc9ca4502dec97eb61ec622c54f15f96e08e9c7b674c1c45416469c5bdc5f0`。

**说明**：GUI 按钮点击仍无法自动化；实机写入走 GUI 共用的 `plan_patch`/`apply_draft`（`xstctl apply --yes`），动作效果由用户实际按键确认；GUI 做了真实设备渲染抓图。

## v0.2.1 跑马（0x05）写入熄灭修复（2026-12-24 09:00–09:09）

**用户反馈**：其他灯效正常，设置为跑马（0x05）时无效、灯光实际熄灭。

**现场**：修复前 `lighting raw = 05 00 00 00 6e 7d 65 00 55`（SHA `bcd106a6…cc977`）：mode 5、RGB 全 0、speed raw 110（档 8）、brightness raw 125（档 5）。设置跑马前的自动备份为 `eeprom_20261224_085920.bin`（SHA `0ee8f278…5da4e`，流光 `00 00 00 00 03 98 ba`）。

**根因**：v0.2.0 把跑马误归类为 RGB 多色，写入 RGB `0,0,0`。跑马实际是**单色灯效**，RGB 就是跑马颜色；原版 `FUN_00410ee0` 写入路径对 mode 5 使用其它模式档位表，但 RGB 来自记录颜色，全黑即看似熄灭。

**修复**：

- raw 5（跑马）改为 `MainLedState::OnSingle`；核心 `main_led_mode_is_multi` 只含 `0/3/7`。
- 单色模式（常亮/呼吸/跑马）校验拒绝全黑 RGB；跑马显示单色预设色 + RGB ±8；从多色/关闭切到跑马默认白色。
- 多色（流光/霓虹/混彩呼吸）仍要求 RGB `0,0,0`；关闭仍 `04 00 00 00 00 00 51`。

**实机验证**：保留用户速度档 8 / 亮度档 5，只把 RGB 改成红色并重算校验：写 `0xA0` `05 ff 00 00 6e 7d 66`，`verified=true`，回读 SHA `3a5896929603a083bc8630c119fb60731a852d80b2effad3dec163d3f0c51934`，probe `lighting raw = 05 ff 00 00 6e 7d 66 00 55`。**用户实机确认：“红色跑马已亮起”**。v0.2.1 GUI 抓图：`04-lighting.png`（主灯已开启 · 跑马、当前跑马）。

**当前设备（保留，供继续使用）**：跑马红色已亮起，SHA `3a58…c51934`，speed 档 8 / brightness 档 5 / sleep 30 s / active index 3 / DPI 3/4 黄绿保留。设置跑马前流光备份见上。修复前现场另存 `_analysis/roundtrip/v021_before_marquee.bin`。详细记录：[`marquee_fix_v021.md`](../../../_analysis/roundtrip/marquee_fix_v021.md)。

**测试**：`cargo test -p g920-studio` → **67 lib + 14 integration + 2 doc = 83 passed，0 failed，2 ignored**；新增跑马单色/全黑拒绝/`05 ff 00 00 6e 7d 66` 补丁测试。

**交付**：`dist/G920Studio.exe` v0.2.1 SHA-256 `5531c676abb43fe8ebc2e35ad845f2c980e51576ab58367e3e7379ad15158c01`；`xstctl.exe` v0.2.1 SHA-256 `08b95f8ab815e1e7a0118ab23b80c30792063b897d46717b683765619d4970c4`。

## v0.2.0 主灯与休眠时间写入（17:52–17:58）

**范围**：把已验证部分接入写入——主灯（用户已实机验证 7 个模式映射；原版 `FUN_00410050` 的 10 档速度/亮度表）与休眠时间（`0xAD` pair，之前 GUI 未暴露）。按键映射 / Profile / 宏 / 主灯 raw 0x06 / `0xA7–0xA8` 仍只读。

**核心实现**：

- `MainLedDraft {mode,color,speed,brightness}`；`ConfigDraft.main_led` 为 `Option`（None 不触碰）；`APPLY_SAFE_OFFSETS` 加 `(0xA0,7,"main_led")`；`plan_patch` 生成单个 7 B 块（含 `0x55−sum` 校验），`0xA7–0xA8` 不动。
- 校验：仅 7 个已验证模式；多色（流光/霓虹/混彩呼吸）与关闭 RGB 必须 `0,0,0`；**单色（常亮/呼吸/跑马）RGB 必须非黑**（v0.2.1 修正；v0.2.0 误把跑马算入多色）；亮度必须在对应 10 档表；速度必须在对应表（常亮可为 0 或合法表值）；关闭时 RGB/speed/brightness 必须 0。坏校验/未知模式/表外值不会被顺带重写。
- GUI：灯光页改为“主灯模式 → 主灯调节（亮度/速度/单色预设色 + RGB ±8）→ 当前值只读摘要 + DPI 颜色预览”，复用性能页 action bar；性能页 LOD/Debounce 卡片新增休眠时间（±10 s、预设 30/60/120/300/600/900）；`changed_count` 补上 `main_led` 与 `sleep_seconds`。

**实机写入（v0.2.0 release，2.4G FA7C；基线 `e9a0…82c8`，关闭 / sleep 30 s）**：

| 测试 | 写入补丁 | 回读结果 | 恢复 |
|---|---|---|---|
| 关闭 → 常亮红（RGB 255,0,0，brightness 75，speed 150） | `0xA0` `02 ff 00 00 96 4b 73` | `verified=true`，SHA `98074ac6…cb1616`，probe `02 ff 00 00 96 4b 73 00 55` | 写回 `04 00 00 00 00 00 51`，SHA `e9a0…82c8` |
| 关闭 → 流光默认（mode0, speed5, brightness0x70） | `0xA0` `00 00 00 00 05 70 e0` | `verified=true`，SHA `5abf…346c`；GUI 自动刷新为“流光（RGB 多色）”，04-lighting 截图 | 写回关闭，SHA `e9a0…82c8` |
| 休眠 30 → 60 | `0xAD` `06 4f` | `verified=true`，SHA `6f0b0697…0d18`，probe `sleep: 60 s` | 写回 `03 52`，SHA `e9a0…82c8`，`sleep: 30 s` |

最终状态：`e9a0…82c8`、`active index 3`、`lighting raw 04 00 00 00 00 00 51 00 55`、`sleep 30 s`、DPI 3/4 黄绿保留。全过程只发 `0x07` 于上述显式 apply；应用自身不写设备（测试由 xstctl 执行并恢复）。

**测试**：`cargo test -p g920-studio` → **66 lib + 14 integration + 2 doc = 82 passed，0 failed，2 ignored**；新增主灯表/校验/7 B 补丁/关闭块/未知模式不重写等单测。日志：[cargo_test_default.log](cargo_test_default.log)。

**交付**：`dist/G920Studio.exe` v0.2.0 SHA-256 `6a106dbc967dcc47fd7724957e35d3ae1546fa6c2fb10e3e8cd2a6d5eb64d2b9`；`xstctl.exe` v0.2.0 SHA-256 `154c71e4eefecbbd10fbbfba4e63cbb703c8b8fb43ec58b68d003b06944c1869`。

**说明**：桌面自动化仍不能点击新 exe；GUI 的“解锁→选模式→应用”按钮链未逐键录制。实机写入使用与 GUI 相同的 `plan_patch`/`apply_draft`（`xstctl apply --yes`）；GUI 做了真实 2.4G 渲染抓图（`04-lighting.png`、`05-device.png` 为 v0.2.0）。详细记录：[`main_led_write_v020.md`](../../../_analysis/roundtrip/main_led_write_v020.md)。

## v0.1.5 间歇性断联 / 超时放宽（17:09–17:27）

**用户反馈**：日志在“鼠标进入休眠”与“设备连接已断开：no response to 0x08 (read_eeprom) at 0x0000 within 2000 ms”间交替；建议放宽超时。

**根因**：

1. 休眠竞态：`poll()` 的 `0x03` 检查通过后鼠标在 `0x08` 读取期间入睡 → 2 s 超时 → 记“断开”；下一轮 `0x03` 未连接 → 记“休眠”，形成成对日志。
2. 2000 ms 对完整 19 块 EEPROM 读取偏紧。
3. v0.1.4 单次失败即下线，未做连续失败确认。

**v0.1.5 修复**：

- `DEFAULT_TIMEOUT_MS` 2000 → **4000 ms**（写 2500、探测 750 不变）；`xstctl` 一起受益。
- `bridge::poll()` 快照失败后复查 `0x03`：若 link 未连接，按 `Sleeping` 返回并保留上次配置；若仍在线，对 timeout/transport/unexpected report 重试一次完整快照；重试后仍失败才返回 `Err`。
- GUI 连续失败确认：在线时首次硬失败只记 Info“设备响应超时（第 1 次）…”并保留上次状态；**连续 2 次**才离线并记 Error“设备连续 2 次无响应…”；恢复记“设备响应已恢复”。
- 每条 Activity 追加写入 `<G920StudioDataDir>\activity.log`（默认 `%LOCALAPPDATA%\G920Studio\activity.log`）；Windows 下用 `.create(true).write(true).append(true)`。

**实机验证（2.4G、2 秒设置、v0.1.5 release）**：

- 隔离数据目录、鼠标启动时休眠：首次主动读取 4 s 超时（`17:24:53 ERROR 读取设备失败`），`17:24:54` 进入休眠提示。
- 鼠标唤醒：`17:25:21 OK 设备已重新连接（2.4G 无线）· 电量 100% · 配置已刷新`。
- 再次入睡：`17:25:35 INFO 鼠标进入休眠…`；**之后没有 `0x08` 超时 / `设备连接已断开` / `设备响应超时` 日志**，sleep/disconnect 交替不再出现。
- 鼠标再次唤醒：`17:27:18` 设备页“上次读取”自动更新（静默刷新，不重复记 reconnect）。
- 日志证据：[`activity_timeout_v015.log`](../../../_analysis/roundtrip/activity_timeout_v015.log)；全过程见 [`timeout_reconnect_v015.md`](../../../_analysis/roundtrip/timeout_reconnect_v015.md)。
- 测试说明：沙箱内 `Start-Process` 启动的 GUI 为低完整性，默认无法写数据目录；验证时给隔离测试目录设置 `Low` 完整性标签后才能写 `activity.log`。用户正常从资源管理器启动时无此限制。
- 交付：`dist/G920Studio.exe` v0.1.5 SHA-256 `2d8b7555f07a05fd658ffaa460aea7903defa0fa912a50043552f532bbb69516`；`xstctl.exe` v0.1.5。默认测试 **77 passed，0 failed，2 ignored**。

## v0.1.4 自动刷新完整配置（16:51–17:01）

**用户反馈**：轮询间隔已设为 2 秒（`%LOCALAPPDATA%\G920Studio\settings.json` 实测为 2），但鼠标按键切光效后界面不更新，手动“刷新”才更新。

**根因**：v0.1.3 在线监测只调用 `read_battery()`（0x04 电量 + 0x0E profile），未读 190B EEPROM；灯光/DPI/按键都在 EEPROM 中。

**v0.1.4 修复**：

- 每次在线轮询改为完整只读快照：`bridge::poll()` → `read_connect_status` → `read_snapshot`（0x03/0x04/0x0E/0x08；从不发 0x07）。鼠标按键切光效、切 DPI、切 profile 后界面在轮询间隔内自动更新。
- 未应用更改时（`changes()>0`）只更新设备/电量/连接视图，保留 `config`/`draft`，并在日志与底栏提示“自动轮询已暂停配置同步”；应用或放弃后恢复。
- 休眠处理：0x03 返回未连接时跳过 0x08（避免 2 秒超时），只读 0x04/0x0E，保持上次配置与在线视图；唤醒后下一轮读取完整快照并刷新。用户设置 2 秒时，休眠/唤醒都不会出现假断线或超时风暴。
- 成功轮询更新“上次读取”；EEPROM 变化时记录“检测到设备配置变化，已自动刷新（灯光/按键/DPI 等只读项）”。

**实机验证（真实 2.4G，用户 2 秒设置，v0.1.4 release）**：

1. 鼠标休眠时启动 → 提示“鼠标处于休眠/未连接状态”；移动唤醒后**无需手动刷新**自动连接，16:57:57 读到完整配置（`_analysis/roundtrip/pollfix/pollfix_before.png`：已连接、主灯关闭、第 4 档、#00FF00）。
2. 应用停在灯光页，用 `xstctl apply --yes` 从外部把 `active_dpi_index` 3→4（只写 0x0004）；**未点应用/刷新**，约 4 秒后自动变为：**当前第 5 档**、**当前 DPI 色 #00FFFF**、上次读取 `16:59:48`（`pollfix_after_external_change.png`）。
3. 写回 `active_dpi_index=3`，回读 SHA 恢复 `e9a0…82c8`（当前 active index 3、主灯关闭 `04…`、DPI 3/4 黄绿保留）。
4. 应用全程只读；测试外部写入仅 `active_dpi_index` 并已恢复。

证据：`_analysis/roundtrip/pollfix/`（`sleep_state.png`、`pollfix_before.png`、`pollfix_after_external_change.png`、`apply_active4.txt`、`apply_restore.txt`）、`_analysis/roundtrip/poll_auto_refresh_v014.md`。

交付：`dist/G920Studio.exe` v0.1.4，SHA-256 `c030bc4e4af0e37f792af4c9752d85382c4c392e54dbf0e8fa0e29c4b9752b7a`；`xstctl.exe` v0.1.4。默认测试 **61 + 14 + 2 = 77 passed，0 failed，2 ignored**（[cargo_test_default.log](cargo_test_default.log)）。

## v0.1.3 上位机轮询间隔可调（16:37–16:39）

- 设备页新增“上位机轮询间隔”卡片：1 / 2 / 5 / 10 / 20 / 30 / 60 秒，默认 20 秒；只读/离线时也可改。
- v0.1.3 当时只控制上位机读取电量/连接状态/profile 的频率；**v0.1.4 起同时读取完整 EEPROM 配置并自动刷新界面**（不写 EEPROM，不改变鼠标回报率）；离线重连间隔 `min(4, 所选间隔)` 秒。
- 持久化：`G920Studio` 数据目录 `settings.json`，例如 `{"poll_interval_secs": 2}`。
- **验证方式**：隔离数据目录 `_analysis/roundtrip/poll_test_data2s` 预置 2 秒；v0.1.3 真实连接 2.4G，设备页显示“当前 2 秒”；间隔 7 s 的两张截图“上次读取”分别为 `16:38:48`、`16:38:55`（2 秒周期内有多次刷新）。截图：[05-device.png](../screenshots/05-device.png)、[poll-2s-t18.png](poll-2s-t18.png)。
- 本轮未写设备；当前 EEPROM `e9a044d5f0d593868f75b6a0339c2191303514d7ab05cb79ff565ad99d8b82c8`，`lighting raw = 04 00 00 00 00 00 51 00 55`（用户灯光模式测试后，mode=04=关闭），DPI 3/4 黄/绿配色保留。
- 说明：桌面自动化对新 exe 的点击不可用，因此“点击选项 → 保存”的按钮点击未自动录制；本轮验证了 `settings.json` 加载、2 秒轮询节奏与卡片渲染；“点击保存”与加载共用同一格式/路径，且编译通过。
- 默认测试：**61 lib + 14 integration + 2 doc = 77 passed，0 failed，2 ignored**；日志：[cargo_test_default.log](cargo_test_default.log)。
- 交付 exe：`dist/G920Studio.exe` v0.1.3，SHA-256 `d4243386334d1673f920d0af18ef42dca940092dd23195ed246b2923bd23bfc1`；旧的 v0.1.2 在旧窗口运行期间被改名为 `G920Studio-v0.1.2.exe`（旧窗口关闭后可删除）。

## v0.1.2 主灯语义修复（16:19–16:28）

现场：用户已拔出数据线，2.4G `25a7:fa7c` 在线，电量 100%（未充电）；EEPROM SHA 仍为 `5abf…346c`；`lighting raw = 00 00 00 00 05 70 e0 00 55`。

- 主灯块实际为 **7 字节 `0xA0..0xA6`** = `[mode, r, g, b, speed, brightness, checksum]`，`checksum=0xA6=0xE0`（`0x55−0x75`）；`0xA7=0x00` 为相邻字节。
- 原程序 `FUN_00410050` 把原始 `mode=0x00` 映射为 UI 模式 3 = **流光（RGB 多色）**；原版灯光页截图当时也显示“流光”。多色灯效下 RGB 字节 `0,0,0` 不是黑色/关闭。
- v0.1.2 灯光页显示：**主灯已开启 · 流光（RGB 多色）**、`RGB 多色` 渐变、`RGB 多色（原始 0,0,0）`、`流光（原始 0x00）`、`0x70（112）`、`5`、`通过（0x55）`。当前截图：[04-lighting.png](../screenshots/04-lighting.png)（整页五图都已用 v0.1.2 重新抓取）。
- 用 v0.1.2 release（`G920Studio.exe` SHA-256 `f77a41c851dd17c7a42bb08b7e1984007008c8055904f388897aeee76599a547`）在 2.4G 下真实读取并抓图；另修复了灯光页 Hero 被 flex 压缩导致徽标不可见的问题（`.flex_none()`）。
- EEPROM 未改动，仍是含用户 DPI 3/4 换色的 `5abf…346c` 配置。记录：[lighting_state_v012.md](../../../_analysis/roundtrip/lighting_state_v012.md)。
- 默认测试：**61 lib + 14 integration + 2 doc = 77 passed，0 failed，2 ignored**；日志：[cargo_test_default.log](cargo_test_default.log)。本轮仅 UI 显示语义改动，不涉及写入路径。

## v0.1.1 插电双链路修复（16:00–16:06）

现场：数据线插上、正在充电；`FA7C`（2.4G 接收器）和 `FA7B`（有线鼠标）**同时枚举**。旧版固定优先 `FA7C`，导致偶发刷新后立即断开。

| 验证 | 结果 | 证据 |
|---|---|---|
| `xstctl list` | 仍有 2 组 command/notify（`FA7C` + `FA7B`），确认是双链路并存 | [probe_wired_v011.txt](../../../_analysis/roundtrip/probe_wired_v011.txt) |
| 连续 5 次 `xstctl probe` | 5/5 选中 `25a7:fa7b`（2.4G Dual Mode Mouse）；每次 0.48–0.65 s；`link connected`、`95% charging` | 同上 |
| 只读硬件测试 | `pid=0xFA7B connected=true battery=95% charging=true`，EEPROM SHA `5abf…346c`，8 档 400..19000，issues=0 | [hardware_readonly_wired.log](hardware_readonly_wired.log) |
| 有线链路上的同值 `0x07` 写入 | `0xA9 ← 08 4D`；整份 190 B 前后相等，SHA 仍 `5abf…346c` | [hardware_samevalue_wired.log](hardware_samevalue_wired.log) |
| GUI 稳定性 | 启动 7 s → 30 s 之间跨过一次 20 s 电量轮询：“上次读取” `16:05:50 → 16:06:10`，仍在线、USB、正在充电、PID FA7B，stderr 为空 | [wired-charging-t7.png](wired-charging-t7.png)、[wired-charging-t30.png](wired-charging-t30.png) |

**当前 EEPROM（用户配置，未覆盖）**：SHA-256  
`5abf05bbdef3a7cc1790a412cc201fb26614cd4ce4a2c529e2ae580a32aa346c`。

与最初基线 `f981456884771d05b7ec2e4e3f0a09310694f1a583a19f50f212f6626da91c65` 仅有 4 个字节不同（`0x34/0x37/0x38/0x3B`）：用户已通过 GUI 把 DPI 3 与 DPI 4 的颜色从绿/黄改为黄/绿，并确认鼠标灯色正确。本轮**没有覆盖或恢复**这份用户配置。详见 [`wired_state_v011.md`](../../../_analysis/roundtrip/wired_state_v011.md)。

测试汇总（最终代码）：`cargo test -p g920-studio` → **61 lib + 14 integration + 2 doc = 77 passed，0 failed，2 ignored**；日志：[cargo_test_default.log](cargo_test_default.log)。另显式运行了两个 `#[ignore]` 硬件测试（只读 + 同值写入），均通过。

## v0.1.0 历史测试（修复前，无线链路）

当时的设备状态：无线 `FA7C`、电量 95%、未充电、profile 0；基线 EEPROM SHA-256 `f981…1c65`。

| 测试 | 结果 | 日志 |
|---|---|---|
| `xstctl probe` / 只读快照 | 连接、95%、profile 0、250 Hz、6 档、active 3、8 档 `400/800/1600/2400/3200/6400/12000/19000`、`issues=0`；SHA `f981…1c65` | [hardware_readonly.log](hardware_readonly.log) |
| 同值写入 `0x07`（`0xA9 ← 08 4D`） | 回读整份 190 B 后 SHA 仍为 `f981…1c65` | [hardware_samevalue_write.log](hardware_samevalue_write.log) |
| 可逆 3 字段写入（Debounce 8→9、DPI 第 8 档 19000→19050、DPI1 颜色 `#FF0000→#FE0000`） | 3 个补丁；预期/回读 SHA `dc56764a8bc1619c012b2ffa6ca2b4839fb8a44c348d401df0be95ede70c7b05`；`verified=true` | `../../../_analysis/roundtrip/apply_roundtrip.txt` |
| 基线草稿写回 | 3 个补丁；回读 SHA 回到 `f981…1c65` | `../../../_analysis/roundtrip/apply_restore.txt` |

说明：

- `xstctl apply --yes` 是 v0.1.0 唯一发送 `0x07` 的入口；未发送 `0x01/0x02/0x09/0x0F/0x10`。
- GUI 五页用真实设备只读快照抓图；因桌面自动化对新 exe 的访问审批超时，GUI 的点击未被自动化录制。GUI 的“应用更改”与 CLI 共用同一 `apply_draft` 核心路径。

## 截图

当前版本（v0.6.1）的深/浅主题截图在 [`../screenshots/v061/`](../screenshots/v061/)（DEMO 快照）：每个页面 `{overview,performance,buttons,lighting,device}_{dark,light}.png`；v0.6.0/v0.5.0/v0.4.0 截图保留在 `v060/`、`v050/`、`v040/`。历史真实设备截图保留在 [`../screenshots/`](../screenshots/)：`03-buttons.png` 是 v0.3.1（真实设备，K6 静音只读）、`04-lighting.png` 是 v0.2.1（跑马红色）、`05-device.png` 是 v0.2.0；其余为更早版本。截图均由 `tools/capture_window.py`（`PrintWindow(PW_RENDERFULLCONTENT)`）抓取，窗口被遮挡时也能得到自身画面。v0.1.1 插电状态的两张 QA 截图保存在本目录（`wired-charging-t7.png` / `wired-charging-t30.png`）。
