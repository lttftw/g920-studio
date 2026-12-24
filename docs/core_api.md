# G920 Studio 核心库 API 与写入边界

适用版本：`g920-studio 0.6.1`（Rust 2024，PMW3395 + JM03）。v0.4.0–v0.6.1 的 UI 主题、硬朗化与流程简化不改核心库 API/EEPROM 写入逻辑。
源码位置：`g920-studio/src/core/`；CLI：`g920-studio/src/bin/xstctl.rs`。  
设备：VID `0x25A7`，无线 PID `0xFA7C` / 有线（数据线插电）PID `0xFA7B`。插电后两者可能同时枚举，`DeviceSession::open()` 会自动选择有响应的链路。

核心库分五层，均可通过 `g920_studio::core::*`（或 `g920_studio::*` 便捷重导出）使用：

| 模块 | 职责 | 是否触达 HID |
|---|---|---|
| `protocol` | JM03 报文常量、`Command`、`Request`/`Response`、校验和、严格解析与错误 | 否（纯函数） |
| `dpi` | PMW3395 DPI 档编解码 `DpiCodec` | 否（纯函数） |
| `config` | 190 字节 EEPROM 解码 `MouseConfig`、`ConfigDraft` 与校验 | 否（纯函数） |
| `hid` | `DeviceSession`（枚举/打开/读/写/快照）、`DeviceSnapshot`、`HidError`、`list_devices` | 是 |
| `apply` | `plan_patch` 纯补丁规划；`apply_draft`/`apply_plan` 安全写入与回读 | 规划否，执行是 |

权威协议依据：根目录 `逆向可行性评估报告.md`；PMW3395 编码依据：`_analysis/pmw3395/dpi_codec.md`
与 `_analysis/pmw3395/reference.py`；颜色写入依据：`OemDrv.exe` `FUN_00451290` 反编译
（见 `_analysis/decompiled_callers/00410ee0_FUN_00410ee0.c` 的 `Set DPI Color` 调用链）。

---

## 1. 快速开始

```rust
use g920_studio::core::{
    apply_draft, dry_run_draft, ConfigDraft, DeviceSession, MouseConfig,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 1) 打开（不发送任何报文）并完整只读快照
    let mut session = DeviceSession::open()?;
    let snapshot = session.read_snapshot()?;

    // 2) 从当前配置生成草稿；None = 保持设备原值
    let mut draft = ConfigDraft::from_config(&snapshot.config);
    draft.polling_rate_hz = Some(1000);
    draft.dpi_stages[0] = g920_studio::core::DpiStageDraft::linked(800);
    draft.dpi_colors[0] = [0x12, 0x34, 0x56];
    draft.debounce_ms = Some(8);

    // 3) 预览（纯函数，不发 HID 写命令）
    let preview = dry_run_draft(&snapshot.config, &draft)?;
    println!("would write {} patch(es)", preview.patches.len());

    // 4) 真正写入：先校验 baseline，再逐项写、逐项回读，最后整份 190B 再核对
    let report = session.apply_draft(&snapshot.config, &draft)?;
    assert!(report.verified);
    Ok(())
}
```

模块级便捷函数（内部各自 open + drop）：

```rust
let snap = g920_studio::core::read_snapshot()?;       // 只读
let ifs  = g920_studio::core::list_devices()?;        // 仅枚举，不打开
```

`DeviceSession` 是 `Send`（可移入后台线程）但不是 `Sync`；`Drop` 时两个 `HidDevice` 自动
`hid_close`。也可显式 `session.close()`。只存在一组完整接口时，`DeviceSession::open()` 不发送
任何 HID 报文；如果 `0xFA7B`（有线）和 `0xFA7C`（2.4G 接收器）同时存在，它会发送只读 `0x03`
探测（750 ms）来选出活跃链路，详见 §2.1。

---

## 2. 协议（`protocol`）

### 2.1 传输通道

| 角色 | HID 使用页 / usage | 报告 | 长度 |
|---|---|---|---|
| 命令 | `0xFF02` / `0x0002`（COL07） | Feature report ID `0x08`（`send_feature_report`，17B 含 ID） | 17 |
| 通知/应答 | `0xFF01` / `0x0000`（COL05） | Input report ID `0x09`（`read_timeout`，17B 含 ID） | 17 |
| 非应答事件 | 同上 | Input report ID `0x0A`（等待应答时忽略） | 17 |

`DeviceSession::open()` 用 `hidapi` 枚举 `25A7:FA7C` 与 `25A7:FA7B`，**同时按 usage_page 和
usage** 选定 command / notify 集合，然后 `open_path`。不会仅凭 VID/PID 拿第一个接口。

### 2.1.1 插电后的双链路选择（v0.1.1 修复）

使用数据线插电时，鼠标会枚举成有线 `25A7:FA7B`，而原来的 2.4G 接收器仍作为 `25A7:FA7C` 留在
系统里。停用的接收器接口可以打开，但**不会应答命令**。旧版 `open()` 固定优先 `FA7C`，所以会出现
“偶尔刷新出最新状态，随即又断开”的闪断。

v0.1.1 的处理：

1. 枚举两组 PID 的完整 command（`0xFF02/2`）+ notify（`0xFF01/0`）对；先尝试有线 `FA7B`。
2. 只有一组存在：直接使用，不额外发报文。
3. 两组都存在：各发一次只读 `0x03`（超时 750 ms）；优先采用返回 `connected == true` 的链路。
   应答 `connected == false` 的链路作为兜底；都不应答则返回带两组探测详情的 `NoDevice`。
4. 返回前把超时恢复为默认 4000 ms；全程不发送任何写命令。

GUI 的在线监测在 2.4G/有线切换后会自动重连：在线时每 20 s 读一次电量，离线时每 4 s 尝试一次完整
快照；重连成功会切换到当前链路（例如显示“有线 USB / 正在充电”）并刷新配置。

### 2.2 报文

```text
请求: [08][cmd][00][addr_hi][addr_lo][len][data*10][checksum]
应答: [09][cmd][status][addr_hi][addr_lo][len][data*10][checksum]
checksum = 0x55 - sum(first 16 bytes)  (u8 wrapping)
```

`Command` 只建模已确认命令，**无法**表达 `0x01/0x02/0x09/0x0F/0x10`：

| 变体 | 码 | 说明 |
|---|---|---|
| `ConnectStatus` | `0x03` | `data[0] == 1` 表示在线 |
| `Battery` | `0x04` | `data[0]` 电量百分比，`data[1] != 0` 充电 |
| `WriteEeprom` | `0x07` | 写 EEPROM，1..=10 字节（唯一写命令） |
| `ReadEeprom` | `0x08` | 读 EEPROM，1..=10 字节 |
| `CurrentProfile` | `0x0E` | `data[0]` 当前 profile（0 基） |

公开函数/类型：

- `checksum(&[u8]) -> u8`；`hex_spaced(&[u8]) -> String`。
- `Request::{connect_status, battery, current_profile, read_eeprom(addr,len), write_eeprom(addr,&data), new(cmd,addr,length,&data), to_bytes()}`。
- `Response::{decode(raw), parse(raw, expected_cmd), payload(), ensure_ok()}`；`parse_response(raw, expected_cmd)`。
- `is_event(raw)` / `is_response(raw)`。
- 错误 `ProtocolError`：`InvalidLength`、`InvalidReportId`、`UnknownCommand`、`UnexpectedCommand`、
  `ChecksumMismatch`、`PayloadTooLong`、`DataExceedsLength`、`DeviceStatus(u8)`、
  `AddressOutOfRange`、`RangeOutOfRange`、`LengthOutOfRange`、`FieldMismatch`（均实现 `Display`/`Error`）。

严格性：`Response::parse` 校验 17B 长度、report id `0x09`、校验和、已知命令、echo 长度 ≤ 10、
`status == 0`、`cmd == expected`。`Response::decode` 保留 `status` 供诊断（`ensure_ok()` 再判 0）。

### 2.3 会话读取行为（`hid`）

- `send_request` 发送前用 1 ms 正超时排空通知队列（不使用零超时）；等待循环用 `read_timeout`
  200 ms 分片直到 `timeout_ms`（默认 `DEFAULT_TIMEOUT_MS = 4000`；v0.1.5 从 2000 ms 放宽，避免
  休眠/唤醒过渡时单次慢 EEPROM 读取被误判成断联）。
- 等待时忽略 `0x0A` 事件、非期望 cmd 的旧应答；EEPROM 读还要求 echo 的 `addr`/`len` 与请求一致，
  不一致视为陈旧应答继续等。
- **写应答**只要求 cmd=0x07、checksum 合法、`status == 0`；写应答的 echo addr/len 未在实机观测，
  不作要求。写是否成功最终由回读决定。
- 任何合法应答 `status != 0` 立即返回 `HidError::DeviceStatus { cmd, status, raw }`。
- 超时返回 `HidError::Timeout { cmd, addr, timeout_ms }`。

`DeviceSession` 方法：

| 方法 | 返回 | 说明 |
|---|---|---|
| `open()` | `Result<DeviceSession, HidError>` | 枚举并打开 command+notify；两组同时存在时用只读 `0x03` 选活跃链路（优先有线，750 ms 探测） |
| `read_connect_status()` | `Result<bool, HidError>` | `data[0] == 1` |
| `read_battery()` | `Result<BatteryInfo, HidError>` | 要求 data 至少 2 字节 |
| `read_current_profile()` | `Result<u8, HidError>` | data[0] |
| `read_eeprom(addr: u16, len: usize)` | `Result<Vec<u8>, HidError>` | 只读，≤10B 分块；`len >= 1`，不越 0xFFFF |
| `read_config()` | `Result<Vec<u8>, HidError>` | `read_eeprom(0, 190)` |
| `read_snapshot()` | `Result<DeviceSnapshot, HidError>` | 一次读 connect/battery/profile/190B |
| `write_eeprom(addr, data: &[u8])` | `Result<(), HidError>` | 1..=10B；写后回读逐字节比较（详见 §5） |
| `apply_draft(&MouseConfig, &ConfigDraft)` | `Result<ApplyReport, ApplyError>` | 见 §5 |
| `apply_plan(&PatchPlan, Option<&[u8]>)` | `Result<ApplyReport, ApplyError>` | 见 §5 |
| `set_timeout_ms` / `set_write_timeout_ms` | — | 最小 50 ms；默认 4000 / 2500 ms |
| `command_interface()` / `notify_interface()` / `timeout_ms()` / `write_timeout_ms()` / `close()` | — | 元数据/控制 |

`BatteryInfo { percent: u8, charging: bool }`。

`InterfaceInfo`（`Serialize`/`Deserialize`）字段：`vendor_id: u16`、`product_id: u16`、
`usage_page: u16`、`usage: u16`、`interface_number: i32`、`path: String`、
`product_string: Option<String>`、`manufacturer_string: Option<String>`、
`serial_number: Option<String>`、`release_number: u16`；方法 `is_command()`、`is_notify()`、`role()`。

`DeviceSnapshot`（`Serialize`/`Deserialize`）字段：

| 字段 | 类型 | 说明 |
|---|---|---|
| `captured_at` | `String` | 本地时间 RFC 3339 |
| `vendor_id` / `product_id` | `u16` | `0x25A7` / `0xFA7C` 或 `0xFA7B` |
| `product_string` / `manufacturer_string` | `Option<String>` | 来自 HID |
| `command_interface` / `notify_interface` | `InterfaceInfo` | 实际打开的集合 |
| `connected` | `bool` | `0x03` 在线标志 |
| `battery` | `BatteryInfo` | |
| `profile` | `u8` | `0x0E` 返回值 |
| `eeprom` | `Vec<u8>` | 190 字节原始 dump（JSON 中为小写 hex 字符串） |
| `eeprom_sha256` | `String` | dump 的 SHA-256（小写 hex） |
| `config` | `MouseConfig` | 解码结果 |
| `warnings` | `Vec<String>` | 离线/电量越界/配置 issue 等非致命提示 |

`HidError` 变体：`Hid(hidapi::HidError)`、`Transport{operation,source}`、`NoDevice{detail}`、
`InterfaceOpen{interface,source}`、`Protocol(ProtocolError)`、`Config(ConfigError)`、
`Timeout{cmd,addr,timeout_ms}`、`UnexpectedReport{raw}`、`MalformedData{what,raw}`、
`DeviceStatus{cmd,status,raw}`、`ReadbackMismatch{addr,expected,actual}`、
`InvalidArgument(String)`。实现 `Display`/`Error`/`From<hidapi::HidError>`/`From<ProtocolError>`/`From<ConfigError>`。

---

## 3. 配置解码（`config`）

`MouseConfig::parse(raw: &[u8]) -> Result<MouseConfig, ConfigError>`：输入必须正好 190 字节，
否则 `ConfigError::InvalidLength`。**解码永不丢弃 raw**：校验失败/未知值的字段变成 `None`，
raw 字节原样保留，`issues: Vec<ConfigIssue>` 记录 `{ offset, field, message }`。本机 dump 的
`issues` 为空。

字段与 EEPROM 偏移（`raw` 为 190B，`0x0000..=0x00BD`）：

| 字段 | 偏移 | 类型 | 编码/解码 |
|---|---|---|---|
| `polling_rate_code` | `0x00` | `u8` | 原始码（本机 `0x04`） |
| `polling_rate_hz` | `0x00..0x02` | `Option<u16>` | pair `[code,0x55-code]`；`1=1000, 2=500, 4=250, 8=125, 0x10=2000` |
| `dpi_count` | `0x02..0x04` | `Option<u8>` | pair；`1..=8` |
| `active_dpi_index` | `0x04..0x06` | `Option<u8>` | pair；0 基，`< dpi_count`（否则记 issue 但保留 Some） |
| `lod_mm` | `0x0A..0x0C` | `Option<u8>` | pair；`1` 或 `2` |
| `dpi_stages` | `0x0C..0x2C` | `Vec<DpiStage>` | 8 × `[x_low,y_low,flags,chk]`，见 §4 |
| `colors` | `0x2C..0x4C` | `Vec<DpiColor>` | 8 × `[r,g,b,0x55-r-g-b]` |
| `dpi_effect_raw` | `0x4C..0x60` | `Vec<u8>` | 20B，只读原样 |
| `key_slots` | `0x60..0xA0` | `Vec<KeySlot>` | 16 × 4B：`[code0,code1,code2,0x55−sum]`。前 6 槽（实体键 K1–K6）可经 `ConfigDraft.key_edits` 写入已验证直接动作；K6 当前是媒体键静音记录（只读，可被直接动作替换）；K7 起无实体键槽位与媒体/键盘/宏记录只读保留 |
| `lighting_raw` | `0xA0..0xA9` | `Vec<u8>` | 9B 原样；前 7B 是主灯块（`0xA0..=0xA6`，可经 `ConfigDraft.main_led` 写入），`0xA7–0xA8` 只读保留（`0xA8=0x55`） |
| `debounce_ms` | `0xA9..0xAB` | `Option<u8>` | pair；`1..=16` |
| `motion_sync` | `0xAB..0xAD` | `Option<bool>` | pair；`0/1` |
| `sleep_seconds` | `0xAD..0xAF` | `Option<u16>` | pair，raw 值 ×10 秒（本机 raw 3 → 30 s） |
| `angle_snap` | `0xAF..0xB1` | `Option<bool>` | pair；`0/1` |
| `ripple_control` | `0xB1..0xB3` | `Option<bool>` | pair；`0/1` |
| `led_off_on_moving` | `0xB3..0xB5` | `Option<bool>` | pair；`0/1` |
| `tail_raw` | `0xB5..0xBE` | `Vec<u8>` | 9B，未解码，只读原样 |
| `raw` | — | `Vec<u8>` | 完整 190B 原始 dump（JSON 中为 hex 字符串） |
| `issues` | — | `Vec<ConfigIssue>` | 非致命解码问题 |

`DpiStage`：`index: u8`、`x_dpi: Option<u16>`、`y_dpi: Option<u16>`、`flags: u8`、
`raw: [u8;4]`、`checksum_ok: bool`、`unverified_flags: bool`（仅表示 flags 保留位 `0x22` 被置位，
信息提示；编辑时原样保留）、`is_editable() -> bool`（= `checksum_ok`）。校验失败的档
`x_dpi/y_dpi = None`，raw 保留。**解码全部 8 档**（公式通用）；原 OEM 界面只显示前 `dpi_count`
档，所以槽 6/7 是未启用数据，本机分别为 12000 / 19000。

`DpiColor { index, r, g, b, raw:[u8;4], checksum_ok }`；`KeySlot { index, raw:[u8;4], checksum_ok }`。

主灯辅助公开项（v0.2.0）：`MAIN_LED_MODE_OPTIONS`（UI 顺序 `[4,2,1,0,3,5,7]`）、
`MAIN_LED_SPEED_FLOW`/`MAIN_LED_BRIGHTNESS_FLOW`（raw mode 0 的表）、
`MAIN_LED_SPEED_OTHER`/`MAIN_LED_BRIGHTNESS_OTHER`（其它开启模式的表）、
`main_led_mode_known`、`main_led_mode_is_on`、`main_led_mode_is_multi`、`main_led_mode_has_speed`、
`main_led_speed_level`/`main_led_brightness_level`（raw→1..=10 档）、
`main_led_speed_raw`/`main_led_brightness_raw`（档→raw）、`MAIN_LED_DEFAULT_SPEED_LEVEL=6`、
`MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL=3`、`MAIN_LED_DEFAULT_SINGLE_COLOR=[255,255,255]`、
`MAIN_LED_BLOCK_LEN=7`。表值来自原版 `FUN_00410050` 的 4 张 10 字节查表
（VA `0x5dd584/0x5dd590/0x5dd59c/0x5dd5a8`）。
**单色/多色**：单色 = `常亮(2)/呼吸(1)/跑马(5)`（RGB 是实际灯色，必须非黑）；多色 =
`流光(0)/霓虹(3)/混彩呼吸(7)`（RGB 固定 0,0,0，由固件生成颜色）。`main_led_mode_is_multi`
因此只含 0/3/7；v0.2.1 修正了把跑马误算多色、写全黑导致熄灭的问题。

按键辅助公开项（v0.3.1）：`WRITABLE_KEY_COUNT=6`（实体键 K1–K6 对应矩阵槽 0..5；本机不存在 K7 及以后实体按键）、
`KEY_ACTIONS: &[KeyActionInfo]`（12 个已验证直接动作）、`KeyActionInfo { group, name, code:[u8;3], note }`、
`key_record_from_code([u8;3]) -> [u8;4]`（补 `0x55−sum` 校验）、`key_action_for_code([u8;3])`、
`KeyEditDraft { index: u8, code: [u8;3] }`。动作码是原版 `keyinfo_to_hardware_code`（`FUN_004103e0`）的低 24 位；
记录布局由 `FUN_00451640` 确认。`0x05`（媒体/键盘复合动作）、组合键、宏不在表内。

辅助公开项：`pair_from_value(u8) -> [u8;2]`、`pair_value([u8;2]) -> Option<u8>`、
`polling_code_to_hz`、`polling_hz_to_code`、`color_checksum_ok`、`key_checksum_ok`、
`hex_encode`/`hex_decode`、`hex_bytes`（serde hex 模块）、`hex_bytes_opt`；
常量 `CONFIG_BASE`、`CONFIG_LEN`、`OFF_*`、`ALLOWED_POLLING_RATES=[125,250,500,1000]`、
`ALLOWED_LOD_MM=[1,2]`、`MIN_DEBOUNCE_MS=1`、`MAX_DEBOUNCE_MS=16`、
`MAX_SLEEP_SECONDS=2550`、`MAX_DPI_COUNT=8`、`DPI_EFFECT_LEN=20`、`LIGHTING_LEN=9`、`TAIL_LEN=9` 等。

JSON：`MouseConfig` 的 `raw` / `dpi_effect_raw` / `lighting_raw` / `tail_raw` / `eeprom` /
`PatchItem.data` 等字节字段序列化为小写 hex 字符串；反序列化接受 hex 字符串或字节数组。

---

## 4. PMW3395 DPI 编解码（`dpi`）

每档 4 字节：`[x_low8, y_low8, flags, checksum]`，`checksum = 0x55 - x_low8 - y_low8 - flags`。

```text
x_code = x_low8 | ((flags & 0x0C) << 6)      # flags bits 3..2 = X code bits 9..8
y_code = y_low8 | ((flags & 0xC0) << 2)      # flags bits 7..6 = Y code bits 9..8
x_mul  = flags & 0x01                         # bit 0: 0 → ×50, 1 → ×100
y_mul  = (flags >> 4) & 0x01                  # bit 4: 0 → ×50, 1 → ×100
x_dpi  = (x_code + 1) * (100 if x_mul else 50)
y_dpi  = (y_code + 1) * (100 if y_mul else 50)
domain: dpi < 26100 → code = dpi/50 - 1, mul = 0
```

- 本机 `Cfg.ini Sensor3395Max=26000`：**可编辑/可编码范围 = 50..=26000，步进 50（520 个值）**。
  该范围内 `mul` 恒 0，>12800 只靠 flags 高位；`x_hi` 写 bits 3..2、`y_hi` 写 bits 7..6。
- 向量：`26000 → 07 07 88 BF`；`19000 → 7B 7B 44 1B`；`12000 → EF EF 00 77`；
  `12800 → FF FF 00 57`；`12850 → 00 00 44 11`；`16000/8000 → 3F 9F 04 73`；
  `26000/6400 → 07 7F 08 C7`；`6400 → 7F 7F 00 57`。
- `flags` 保留位 `0x22`：OEM 从不置位、解码器不读；`edit_stage` 原样保留。
- **OEM bug 不复现**：`FUN_004513b0` 的“整块写 8 档”分支把 X 高位放错位（>12800 会写坏 X，
  19000 会被写成 `7B 7B 41 1E`）。本库只按正确单档布局（= OEM 单档路径 = 工厂 EEPROM 数据）
  写每一档，并且只写被修改的那一档 4 字节。
- 超过 26000 的 ×100 分支（需调高 `Sensor3395Max`）：现有记录中的倍率位可正确**解码**，
  但本库**不编码** >26000 的值，也不会生成 ×100 编码。
- 只改一个轴：`edit_stage(raw, Some(x), None)` 保留旧 Y 的 low8、高 2 位与倍率位；
  `edit_stage(raw, None, Some(y))` 保留旧 X 的对应位；两轴都改时同 `encode_stage`。
  仅改一轴时不会扰动另一轴的表示（与 `reference.py::edit_record` 一致）。
- `DpiCodec` API：
  - `is_valid_dpi(u16) -> bool`；`encode(u16) -> Result<DpiCode, DpiError>`（`DpiCode{low,high}`）；
  - `decode(low, high)`（×50 基准）、`decode_with_multiplier(low, high, double)`、
    `decode_x(x_low, flags)`、`decode_y(y_low, flags)`；
  - `stage_checksum(x_low,y_low,flags)`、`decode_stage([u8;4]) -> DecodedDpiStage`、
    `encode_stage(x_dpi, y_dpi, original_flags) -> Result<[u8;4], DpiError>`（两轴一起编码，
    ×50 分支，保留原 reserved 位）；
  - `edit_stage(raw, Option<u16>, Option<u16>) -> Result<[u8;4], DpiError>`（推荐编辑入口）。
  - `DpiError::{OutOfRange(u16), NotMultipleOfStep(u16)}`。

---

## 5. 草稿、校验与写入（`config::ConfigDraft` + `apply`）

### 5.1 `ConfigDraft` 字段（全部可选；`None` / 空 = 保持设备原值）

| 字段 | 类型 | 校验/写入 |
|---|---|---|
| `polling_rate_hz` | `Option<u16>` | 仅 `125/250/500/1000`（2000 能解码但不可写）→ `0x00` pair |
| `dpi_count` | `Option<u8>` | `1..=8` → `0x02` pair |
| `active_dpi_index` | `Option<u8>` | `< 生效的 dpi_count` → `0x04` pair |
| `lod_mm` | `Option<u8>` | `1` 或 `2` → `0x0A` pair |
| `dpi_stages` | `Vec<DpiStageDraft>` | 空=不改；否则必须 8 项。每项 `{ x_dpi: Option<u16>, y_dpi: Option<u16> }`，值须 50..=26000 且 50 倍数 → `0x0C+4*i` 4B |
| `dpi_colors` | `Vec<[u8;3]>` | 空=不改；否则必须 8 项 RGB → `0x2C+4*i` `[r,g,b,0x55-r-g-b]` |
| `debounce_ms` | `Option<u8>` | `1..=16` → `0xA9` pair |
| `motion_sync` | `Option<bool>` | → `0xAB` pair（0/1） |
| `sleep_seconds` | `Option<u16>` | `0..=2550` 且 10 的倍数 → `0xAD` pair（raw = sec/10） |
| `angle_snap` | `Option<bool>` | → `0xAF` pair |
| `ripple_control` | `Option<bool>` | → `0xB1` pair |
| `led_off_on_moving` | `Option<bool>` | → `0xB3` pair |
| `main_led` | `Option<MainLedDraft>` | `None`=不触碰主灯。`Some({mode,color,speed,brightness})` → `0xA0` 单个 7B 块 `[mode,r,g,b,speed,brightness,0x55−sum]`。仅 `MAIN_LED_MODE_OPTIONS` 7 个模式；多色（0/3/7）与关闭 RGB 必须 `[0,0,0]`；单色（1/2/5，含跑马）RGB 必须非黑；关闭则 RGB/speed/brightness 均 0；亮度必须是该模式 10 档表值；速度必须是该模式表值（常亮可为 0 或表值）；`0xA7–0xA8` 不动 |
| `key_edits` | `Vec<KeyEditDraft>` | 空=不触碰按键。每项 `{index:0..=5, code:[u8;3]}` → `0x60+4*index` 写 4B `[code0,code1,code2,0x55−sum]`。只允许 `KEY_ACTIONS` 12 个直接动作（未分配/左/右/中键/前进/后退/DPI+/-/Loop/火力键/RGB开关/灯效切换）；索引不得≥6、不得重复；计划阶段额外要求最终 K1–K6 至少保留一个“鼠标左键”。K6 当前媒体记录与 K7 起槽位不在编辑范围内；未列出的槽与 0x100 组合数据不动 |

- `ConfigDraft::from_config(&MouseConfig) -> ConfigDraft`：复制全部当前值（坏校验的标量/DPI 档
  为 `None`；颜色按解码出的 r,g,b 给出）。对正常 dump，`plan_patch(cfg, from_config(cfg))`
  为空（no-op）。
- `ConfigDraft::from_config` 只在主灯块字段规范且 `0xA6` 校验正确时填 `main_led: Some(...)`；
  未知模式/坏校验/非规范块为 `None`，所以对其它字段的编辑不会顺带重写它。只有在 draft 的
  `main_led` 与基线不同时，GUI 才会显式写入完整 7B 块（并重算校验）。
- `ConfigDraft::from_config` 的 `key_edits` 为空（按键默认不触碰）；GUI/CLI 只为实际修改的
  K1–K6 槽填入 `KeyEditDraft`。`validate` 拒绝索引 ≥6、未知动作码（含 `0x05` 媒体/键盘）、
  重复索引；“至少一个鼠标左键”的跨字段检查在 `plan_patch` 中完成。
- `ConfigDraft::validate() -> Vec<ValidationIssue>`（`field` + 中文 `message`；空 = 通过）。
  跨字段的 `active_dpi_index < dpi_count` 在 `plan_patch` 里结合原配置再检一次。
- `DpiStageDraft` XY 语义：
  - `x_dpi=Some(x), y_dpi=None` → **联动**：X、Y 都变为 `x`（UI 默认）；
  - `y_dpi=Some(y), x_dpi=None` → 保留原 X，只把 Y 改为 `y`；
  - 两者 `Some` → 独立 X/Y；
  - 两者 `None` → 该档不动。
  - `DpiStageDraft::linked(dpi)` / `DpiStageDraft::unchanged()` 便捷构造。
  - 原档 `checksum_ok == false` 时，必须同时给出可确定的 X 和 Y（例如 `linked(dpi)` 或两者
    都 Some），否则 `ApplyError::Unsupported`；写完校验和会被修复。
- 注意：`from_config` 会把 8 档都填成当前解码值（含未启用的槽 6/7 = 12000/19000）。只要不改
  这些槽，就不会产生写入；若把 `dpi_count` 调到 7/8，设备会启用其现有槽位值。

### 5.2 纯规划：`plan_patch(&MouseConfig, &ConfigDraft) -> Result<PatchPlan, ApplyError>`

- 不发任何 HID 调用。先 `draft.validate()`；失败 → `ApplyError::Validation(Vec<ValidationIssue>)`。
- 只把“期望字节 != 基线字节”的字段加入补丁；按 `addr` 排序；每项 1..=10B；互不重叠。
- 结果：

```rust
pub struct PatchItem { pub addr: u16, pub data: Vec<u8>, pub field: String }
pub struct PatchPlan { pub baseline: Vec<u8>, pub expected: Vec<u8>, pub items: Vec<PatchItem> }
```

- `APPLY_SAFE_OFFSETS: &[(u16, usize, &str)]` 列出唯一可能写入的范围/长度/标签，是机器可读的
  写入边界（见 §6）。
- `dry_run_draft(&MouseConfig, &ConfigDraft) -> Result<ApplyReport, ApplyError>`；
  `dry_run_report(&PatchPlan) -> ApplyReport`：`dry_run=true, verified=false, readback=None`。

### 5.3 `ApplyReport` / `ApplyError`

```rust
pub struct ApplyReport {
    pub dry_run: bool,
    pub patches: Vec<PatchItem>,
    pub expected: Vec<u8>,             // 完整 190B 预期镜像（hex in JSON）
    pub readback: Option<Vec<u8>>,     // 实际写入后的 190B 回读；dry-run 为 None
    pub verified: bool,                // 仅实际写入且所有目标字节回读一致时为 true
    pub unexpected_diffs: Vec<usize>,  // 非目标偏移上 readback != expected 的字节（仅提示）
}

pub enum ApplyError {
    Validation(Vec<ValidationIssue>),
    InvalidBaseline(String),
    Unsupported { field: String, message: String },
    BaselineMismatch { addr: u16, expected: Vec<u8>, actual: Vec<u8> },
    ReadbackMismatch { offset: usize, expected: u8, actual: u8 },
    Hid(HidError),
}
```

`apply_draft(&mut DeviceSession, original: &MouseConfig, draft: &ConfigDraft) -> Result<ApplyReport, ApplyError>`
（`DeviceSession::apply_draft` 方法同签名）。`apply_plan(&mut DeviceSession, plan: &PatchPlan, baseline: Option<&[u8]>)`
允许直接执行已有计划；`baseline` 传 `Some(&original.raw)` 即启用陈旧检测。

### 5.4 写入执行顺序（`apply_plan`）

1. 校验 plan 形状（`expected` 190B；每项 1..=10B、落在窗口内、与 `expected` 一致）。**不通过
   不会打开/写入 HID**。
2. 若 `items` 为空：不发送任何命令，返回 `verified=true` 的报告。
3. 读设备当前 190B；若给了 `baseline`，逐个补丁范围比较 `current == baseline`。不一致 →
   `ApplyError::BaselineMismatch`，**尚未发送任何写命令**。
4. 依次对每个 `PatchItem` 调 `session.write_eeprom(addr, data)`：
   - 单次 `0x07` 写入（1..=10B），等应答（`write_timeout_ms`，默认 2500 ms）；`status != 0`
     立即报 `HidError::DeviceStatus`、**不重试**。
   - 无论应答成功/超时，都回读目标范围逐字节比较；相等才算成功（所以“应答丢了但写成功”不会
     被误判失败，也不会重复写）。
   - 不等时最多再尝试 **1 次**（`WRITE_MAX_ATTEMPTS=2`，只有回读证明未生效才会重发）；仍不一致
     → `HidError::ReadbackMismatch { addr, expected, actual }`，`apply` 立即中止并返回错误。
5. 全部写完后再次 `read_config()` 读整份 190B；对每个被 patch 的字节与 `expected` 比较，任何
   不一致 → `ApplyError::ReadbackMismatch { offset, expected, actual }`。非目标字节若与预期不同，
   记入 `unexpected_diffs` 并在报告中返回（不写入、不静默）。
6. 成功返回 `verified=true`，`readback=Some(190B)`。

**没有自动回滚**：若多个补丁中途失败，已写入的补丁保持写入状态；错误会明确指出失败的
地址/字节。需要恢复请使用此前保存的 dump（`xstctl dump --out`）或重新读取后反向规划。

---

## 6. 写入边界

已确认语义、本库唯一允许写入的字段（`APPLY_SAFE_OFFSETS`）：

| 字段 | 地址 | 写入大小 | 编码 |
|---|---|---|---|
| 回报率 | `0x0000` | 2B | `[code, 0x55-code]`；125→8、250→4、500→2、1000→1 |
| DPI 档数 | `0x0002` | 2B | pair，1..=8 |
| 当前 DPI 索引 | `0x0004` | 2B | pair，0 基 |
| LOD | `0x000A` | 2B | pair，1/2 mm |
| DPI 档 `i`（0..8） | `0x000C + 4*i` | 4B | `[x_low,y_low,flags,0x55-sum]`（§4）；只写改动档 |
| DPI 指示灯颜色 `i`（0..8） | `0x002C + 4*i` | 4B | `[r,g,b,0x55-r-g-b]`；只写改动色 |
| 按键响应 | `0x00A9` | 2B | pair，1..=16 ms |
| 动作同步 | `0x00AB` | 2B | pair，0/1 |
| 休眠 | `0x00AD` | 2B | pair，raw=秒/10 |
| 直线修正 | `0x00AF` | 2B | pair，0/1 |
| 波纹控制 | `0x00B1` | 2B | pair，0/1 |
| 移动关灯 | `0x00B3` | 2B | pair，0/1 |
| 主灯 | `0x00A0` | 7B | `[mode,r,g,b,speed,brightness,0x55−sum]`；已验证 7 模式 + 原版 10 档速度/亮度表；多色（0/3/7）/关闭 RGB=0,0,0；单色（1/2/5，含跑马）RGB 非黑；`0xA7–0xA8` 不动 |
| 实体按键 K1–K6 | `0x60+4*i`（i=0..5） | 4B | `[code0,code1,code2,0x55−sum]`；仅 `KEY_ACTIONS` 12 个已验证直接动作；至少保留一个鼠标左键；未改槽/K6 媒体记录/K7 起无实体键槽位不动 |

**只读/不改写、逐字节原样保留**：DPI 效果 `0x4C..0x60`（20B）、K7 起无实体键槽位
`0x78..0xA0`（槽 7–16，含槽 11 的厂家残留 DPI− 记录）、K6 当前媒体/静音记录（除非被直接动作显式替换）、
其它媒体/键盘/宏记录及其 `0x100..0x2FF` 组合数据区、
主灯块之外的 `0xA7..0xA9`（2B）、尾部 `0xB5..0xBE`（9B），以及 `0x06..0x0A` 两个未知 pair。
主灯 raw `0x06`（未知）不可写；`0xA0..0xA6` 只在 `main_led` 被显式设置/编辑时整体写入。
实体按键 K1–K6 只写实际修改的 4 字节槽；`0x05` 媒体/键盘复合记录、组合键、宏、三连发、DPI 锁定、
回报率切换、配置切换、Windows 键等未验证动作不会被写入或顺带重写。

**不支持 / 无法表达**：`0x10` 切换 profile、`0x09` 恢复出厂/提交、`0x01/0x02/0x0F` 等未确认
命令、媒体/键盘复合动作与 0x100 组合区写入、组合键、宏编辑、主灯未验证模式（0x06）或多色强制 RGB、
固件刷写。本库不会发送这些命令。

**保守点**：`polling_rate_hz=2000`（码 `0x10`）只解码不写入；DPI 写入仅 50..=26000/50 步进；
sleep 仅 10 秒倍数且 ≤2550 s；主灯亮度/速度只能取原版 10 档表值，多色（0/3/7）/关闭 RGB 必须 0,0,0，单色（1/2/5，含跑马）RGB 不得全黑；
按键仅允许 `KEY_ACTIONS` 的 12 个直接动作，K1–K6 至少保留一个“鼠标左键”；K7 起无实体键、不可编辑；
所有 pair 写为 `value + (0x55-value)`，颜色/DPI/主灯写均重算校验。

---

## 7. `xstctl` CLI

二进制：`src/bin/xstctl.rs`（`cargo build -p g920-studio --bin xstctl`）。**除 `apply --yes` 外
只发送 0x03/0x04/0x08/0x0E；`0x07` 只由 `apply --yes` 发送。**

```text
xstctl list [--json]
xstctl probe [--json] [--timeout-ms N]      # 文本摘要；--json 输出 DeviceSnapshot
xstctl read [--json] [--timeout-ms N]       # 直接输出 DeviceSnapshot JSON
xstctl status [--json] [--timeout-ms N]     # 仅 link/battery/profile
xstctl dump [--start ADDR] [--length N] [--out PATH] [--json] [--timeout-ms N]
                                            # 默认 0x0000 / 0xbe；只读
xstctl decode --dump FILE [--draft] [--json] # 离线解码 190B dump；--draft 输出可编辑 ConfigDraft
xstctl export-draft [--out PATH]            # 读设备并输出当前 ConfigDraft JSON
xstctl apply --draft FILE [--dry-run | --yes] [--from-dump FILE] [--json] [--timeout-ms N]
xstctl --help | --version
```

- `apply --draft FILE --dry-run`：打开设备读快照（只读）→ `plan_patch` → 打印补丁；**不发写命令**。
- `apply --draft FILE --from-dump BIN --dry-run`：完全离线规划（不打开 HID）。
- `apply --draft FILE --yes`：真正写入（唯一发送 `0x07` 的路径）。
- 既没有 `--dry-run` 也没有 `--yes`，或两者同时给 → 用法错误（exit 2），不会打开设备。
- `--from-dump` 只允许配合 `--dry-run`。
- `--start/--length` 支持十进制或 `0x` 十六进制；退出码 0 成功 / 1 运行错误 / 2 用法错误。
- 典型流程：`export-draft --out draft.json` → 编辑 JSON → `apply --draft draft.json --dry-run`
  → 确认后 `apply --draft draft.json --yes`。

---

## 8. 测试与实机只读验证

`cargo test -p g920-studio`（共享 target 时设 `CARGO_TARGET_DIR` 与 `CC=clang-cl` 等，见 §9）：

- `src/core/*.rs` 内 72 个单测：协议 build/parse/错误；`MouseConfig` 解码（本机 dump 全字段）；
  DPI 编解码向量与全量 520 值往返；draft 校验；`plan_patch` 各字段/颜色/DPI 字节与保留语义；
  主灯模式/档位表、`MainLedDraft` 校验与往返、7B 主灯补丁且保留 `0xA7–0xA8`、未知模式不误写；
  跑马单色非黑校验与 `05 ff 00 00 6e 7d 66` 补丁；
  按键动作表、草稿索引/未知/重复校验、4B 单槽补丁保留其它槽、左键保留规则、媒体码拒绝、no-op。
- `tests/core_contract.rs` 14 个公开 API 契约测试（使用固定 fixture，不需要硬件）：
  抓包报文逐字节、battery/profile/connect fixture、解码断言、损坏校验、计划边界/只读块保留、
  DPI 向量（26000/19000/12800/12850/16000-8000/26000-6400）、`edit_stage` 保留语义、颜色写入、
  写边界表等。
- `tests/hardware.rs` 2 个 `#[ignore]` 硬件测试（默认不跑）：
  - `live_readonly_snapshot`：只读，验证枚举/usage/连接/电量/profile/190B/快照；本机已实测通过。
  - `live_same_value_write_roundtrip`：**双重门控**（`--ignored` 且 `XST_ALLOW_WRITE_TEST=1`）；
    只把刚读到的 debounce 两字节原值写回，再读整份 190B 确认无变化。本次未运行。
- 2 个 doc-test 通过。

实机只读验证（2026-12-23，设备空闲，未发写命令）：

- `xstctl list`：8 个 `25A7:FA7C` 接口，command=`0xFF02/2`、notify=`0xFF01/0` 各 1 个。
- `xstctl probe`：`connected=1`、battery `95%` 未充电、profile `0`；EEPROM 190B
  SHA-256 = `f981456884771d05b7ec2e4e3f0a09310694f1a583a19f50f212f6626da91c65`（与
  `_analysis/probe/eeprom_0x0000_0x00bd.bin` 一致）；250 Hz、6 档、当前索引 3、LOD 1 mm、
  DPI `400,800,1600,2400,3200,6400`（存储槽 6/7 = 12000/19000）、debounce 8 ms、motion sync on、
  sleep 30 s、angle snap off、ripple off、LED off moving on、0 issues。
- `xstctl dump --start 0 --length 0xbe --out dist/eeprom_0x0000_0x00bd.bin`：再次得到同一
  SHA-256（文件在 `g920-studio/dist/`）。
- `xstctl apply --draft dist/draft_example_changes.json --dry-run`（在线）与
  `--from-dump dist/eeprom_0x0000_0x00bd.bin --dry-run`（离线）给出完全相同的 14 个补丁和
  `expected sha256 = 0742f43ea0ed0f5c19ef2df98ee9fd7b0b813d2431399a7f4839b76cd0e06e1f`；
  只读干跑后再次 dump 的 SHA-256 仍为 `f98145…1c65`。
- `cargo test -p g920-studio --test hardware -- --ignored --nocapture live_readonly_snapshot` 通过。
- **本次没有向设备发送 `0x07` 或任何状态更改命令。** 写入路径的正确性依据为：OEM 单档/颜色
  写入路径反编译、本机 dump 双向编解码、`reference.py` 自测向量、纯规划单测；真实写后回读
  仍需用户确认后在可恢复前提下做小范围验证（`live_same_value_write_roundtrip` 可作为第一步）。

产物：`g920-studio/dist/eeprom_0x0000_0x00bd.bin`、`dist/snapshot.json`、
`dist/draft_current.json`、`dist/draft_example_changes.json`、`dist/apply_dry_run_offline.txt`、
`dist/apply_dry_run_live.txt`、`dist/apply_dry_run_offline.json`。

---

## 9. 构建与已知环境备注

```powershell
cd g920-studio
$env:CC='clang-cl'; $env:AR='llvm-lib'; $env:CC_x86_64_pc_windows_msvc='clang-cl'
$env:CARGO_TARGET_DIR='<cargo-target>'
cargo test -p g920-studio
cargo build -p g920-studio --bin xstctl
```

- 本机 MSVC `cl.exe` 编译 hidapi 的 `hid.c` 会报 `D8050`；用 `clang-cl` 作为 `CC` 即可通过。
- 共享 target 中 `target/debug/g920-studio.exe` 若正在运行，`cargo test` 链接 GUI bin 会
  “failed to remove file / 拒绝访问”；先退出 GUI 或临时重命名该 exe 再构建即可。
- 本会话中直接运行共享 target 下的 `xstctl.exe` 时，写 `--out` 文件报 `os error 5 拒绝访问`
  （HID 读取正常）；把同一 exe 复制到工作区内（如 `dist/xstctl.exe`）运行则写入正常。
  正常本机环境/`cargo run` 不受此影响。
- `Cargo.toml` 的 `[[bin]]` 加了 `test = false`（两个 bin 没有自身单测；核心经 lib 测试）。
- 本库新增依赖仅使用 Cargo.toml 已有的 `hidapi 2.6.7`、`serde`、`serde_json`、`chrono`、`sha2`。

---

## 10. 参考

- `逆向可行性评估报告.md`（根目录）
- `_analysis/probe/eeprom_0x0000_0x00bd.bin`、`_analysis/probe/jm03_readonly.py`
- `_analysis/logs/frida_startup.jsonl`、`_analysis/logs/startup_frida_spawn.log`
- `_analysis/hid/hid_enum_report.md`
- `_analysis/pmw3395/dpi_codec.md`、`_analysis/pmw3395/reference.py`
- `_analysis/decompiled/0040f660_FUN_0040f660.c`（读/解码）、`004513b0_FUN_004513b0.c`（写 DPI）、
  `_analysis/pmw3395/_decompiled/0040ca40_FUN_0040ca40.c`、`0040ce10_FUN_0040ce10.c`
- `_analysis/decompiled_callers/00410ee0_FUN_00410ee0.c`（应用/写 EEPROM 的字段与顺序）
- `FUN_00451290`（写 DPI 指示灯颜色；本次反编译确认：`0x2c+4*i ← [r,g,b,0x55-r-g-b]`）
