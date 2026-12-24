//! Decoding and editing of the 190-byte JM03 configuration EEPROM window
//! (`0x0000..=0x00BD`).
//!
//! The parser is deliberately forgiving: a bad pair / stage checksum never
//! throws away data. The raw dump is always kept verbatim, the affected field
//! becomes `None`, and a [`ConfigIssue`] explains what was wrong. Callers can
//! decide whether to show, repair (by explicitly writing a field) or ignore it.
//!
//! Editing lives in [`ConfigDraft`]: `None` means "leave this field as it is
//! on the device". Only fields with confirmed write semantics can be changed
//! (scalar pairs, DPI stages and DPI indicator colours); see
//! [`crate::core::apply`] for the byte-level patch planner and the hardware
//! writer.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::core::dpi::{DecodedDpiStage, DpiCodec, DPI_STAGE_COUNT};

/// Base address of the decoded configuration window.
pub const CONFIG_BASE: u16 = 0x0000;
/// Length of the decoded configuration window (`0x0000..=0x00BD`).
pub const CONFIG_LEN: usize = 0x00BE;
/// Number of DPI stages.
pub const DPI_COUNT_MAX: usize = DPI_STAGE_COUNT;
/// Number of DPI indicator colours.
pub const COLOR_COUNT: usize = 8;
/// Number of key-matrix slots.
pub const KEY_COUNT: usize = 16;
/// Number of physical custom keys that actually exist on this mouse
/// (K1..=K6). The user confirmed that there are no K7+ physical buttons; the
/// remaining matrix slots (and the factory residual values in them) must stay
/// untouched.
pub const WRITABLE_KEY_COUNT: usize = 6;

/// Offset of the polling-rate pair.
pub const OFF_POLLING: usize = 0x00;
/// Offset of the DPI-stage-count pair.
pub const OFF_DPI_COUNT: usize = 0x02;
/// Offset of the active DPI index pair (0-based).
pub const OFF_ACTIVE_DPI: usize = 0x04;
/// Offset of the LOD pair (`1` or `2` mm).
pub const OFF_LOD: usize = 0x0A;
/// Offset of the first of 8 DPI stages (`0x0C..0x2B`).
pub const OFF_DPI_STAGES: usize = 0x0C;
/// Offset of the 8 DPI indicator colours (`0x2C..0x4B`).
pub const OFF_COLORS: usize = 0x2C;
/// Offset of the 20-byte DPI effect block (`0x4C..0x5F`, read-only).
pub const OFF_DPI_EFFECT: usize = 0x4C;
/// Length of the DPI effect block (kept raw, read-only).
pub const DPI_EFFECT_LEN: usize = 0x60 - 0x4C;
/// Offset of the 16 key-matrix slots (`0x60..0x9F`, read-only).
pub const OFF_KEYS: usize = 0x60;
/// Offset of the 9-byte lighting area (`0xA0..0xA8`). Only the first 7 bytes
/// (`0xA0..=0xA6`) are the main-LED block; `0xA7..=0xA8` stay read-only.
pub const OFF_LIGHTING: usize = 0xA0;
/// Length of the whole lighting area kept raw for display (9 bytes).
pub const LIGHTING_LEN: usize = 0xA9 - 0xA0;
/// Main-LED block length: `[mode, r, g, b, speed, brightness, checksum]`.
pub const MAIN_LED_BLOCK_LEN: usize = 7;

// --- Main LED tables, recovered from the original OemDrv.exe ----------------
//
// FUN_00410050 (EEPROM_To_MainRGB) maps the raw byte at 0xA4 / 0xA5 to a
// 1-based UI level via four 10-byte lookup tables at 0x5dd584..0x5dd5b1:
//   mode 0 (流光)     speed 0x5dd590, brightness 0x5dd584
//   modes 1/2/3/5/7   speed 0x5dd59c, brightness 0x5dd5a8
// Writing any of the 10 valid values is therefore the verified encoding the
// firmware itself expects; arbitrary 0..255 values are rejected.

/// Main-LED modes in UI order: 关闭, 常亮, 呼吸, 流光, 霓虹, 跑马, 混彩呼吸.
/// Raw 0x06 is unverified / unknown and is never writable.
pub const MAIN_LED_MODE_OPTIONS: [u8; 7] = [4, 2, 1, 0, 3, 5, 7];
pub const MAIN_LED_DEFAULT_SPEED_LEVEL: u8 = 6; // 1..=10; mode 0 raw 5 (original)
pub const MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL: u8 = 3; // 1..=10; mode 0 raw 0x70 (original)
pub const MAIN_LED_DEFAULT_SINGLE_COLOR: [u8; 3] = [255, 255, 255];
pub const MAIN_LED_SPEED_FLOW: [u8; 10] = [10, 9, 8, 7, 6, 5, 4, 3, 2, 1];
pub const MAIN_LED_BRIGHTNESS_FLOW: [u8; 10] = [72, 92, 112, 132, 152, 172, 192, 212, 232, 252];
pub const MAIN_LED_SPEED_OTHER: [u8; 10] = [255, 230, 210, 190, 170, 150, 130, 110, 70, 40];
pub const MAIN_LED_BRIGHTNESS_OTHER: [u8; 10] = [45, 50, 75, 100, 125, 150, 175, 200, 225, 255];

pub fn main_led_mode_known(mode: u8) -> bool {
    MAIN_LED_MODE_OPTIONS.contains(&mode)
}

pub fn main_led_mode_is_on(mode: u8) -> bool {
    matches!(mode, 0 | 1 | 2 | 3 | 5 | 7)
}

/// 流光/霓虹/混彩呼吸 store RGB 0,0,0; firmware generates the colours.
/// 跑马 is single-colour: its RGB bytes are the marquee colour, so it must
/// NOT be zeroed (a zero RGB marquee looks like the light is off).
pub fn main_led_mode_is_multi(mode: u8) -> bool {
    matches!(mode, 0 | 3 | 7)
}

/// 常亮 (2) and 关闭 (4) have no speed control in the original UI.
pub fn main_led_mode_has_speed(mode: u8) -> bool {
    matches!(mode, 0 | 1 | 3 | 5 | 7)
}

pub fn main_led_speed_table(mode: u8) -> &'static [u8; 10] {
    if mode == 0 { &MAIN_LED_SPEED_FLOW } else { &MAIN_LED_SPEED_OTHER }
}

pub fn main_led_brightness_table(mode: u8) -> &'static [u8; 10] {
    if mode == 0 { &MAIN_LED_BRIGHTNESS_FLOW } else { &MAIN_LED_BRIGHTNESS_OTHER }
}

fn main_led_level(table: &[u8; 10], raw: u8) -> Option<u8> {
    table.iter().position(|v| *v == raw).map(|i| i as u8 + 1)
}

/// 1-based brightness level (1..=10) for an on mode; `None` for off/unknown
/// or a raw value that is not in the firmware's table.
pub fn main_led_brightness_level(mode: u8, raw: u8) -> Option<u8> {
    if !main_led_mode_is_on(mode) {
        return None;
    }
    main_led_level(main_led_brightness_table(mode), raw)
}

/// 1-based speed level (1..=10). Off and 常亮 have no active speed; `None`.
pub fn main_led_speed_level(mode: u8, raw: u8) -> Option<u8> {
    if !main_led_mode_has_speed(mode) {
        return None;
    }
    main_led_level(main_led_speed_table(mode), raw)
}

/// Convert a 1..=10 UI level to the raw speed byte for `mode` (clamped).
pub fn main_led_speed_raw(mode: u8, level: u8) -> u8 {
    main_led_speed_table(mode)[(level.clamp(1, 10) - 1) as usize]
}

/// Convert a 1..=10 UI level to the raw brightness byte for `mode` (clamped).
pub fn main_led_brightness_raw(mode: u8, level: u8) -> u8 {
    main_led_brightness_table(mode)[(level.clamp(1, 10) - 1) as usize]
}
/// Offset of the debounce-time pair (`ms`).
pub const OFF_DEBOUNCE: usize = 0xA9;
/// Offset of the motion-sync pair (`0`/`1`).
pub const OFF_MOTION_SYNC: usize = 0xAB;
/// Offset of the sleep-time pair (raw value = seconds / 10).
pub const OFF_SLEEP: usize = 0xAD;
/// Offset of the angle-snap / line-fix pair (`0`/`1`).
pub const OFF_ANGLE_SNAP: usize = 0xAF;
/// Offset of the ripple-control pair (`0`/`1`).
pub const OFF_RIPPLE: usize = 0xB1;
/// Offset of the "LED off while moving" pair (`0`/`1`).
pub const OFF_LED_OFF_MOVING: usize = 0xB3;
/// Offset of the undecoded tail (`0xB5..0xBD`, kept raw).
pub const OFF_TAIL: usize = 0xB5;
/// Length of the undecoded tail.
pub const TAIL_LEN: usize = CONFIG_LEN - OFF_TAIL;

/// Polling rates that may be written. The `0x10` code (2000 Hz) is understood
/// when decoding but is intentionally not editable because its write path has
/// not been verified on this hardware.
pub const ALLOWED_POLLING_RATES: [u16; 4] = [125, 250, 500, 1000];
/// The highest selectable DPI count.
pub const MAX_DPI_COUNT: u8 = DPI_STAGE_COUNT as u8;
/// Minimum debounce time in ms.
pub const MIN_DEBOUNCE_MS: u8 = 1;
/// Maximum debounce time in ms.
pub const MAX_DEBOUNCE_MS: u8 = 16;
/// Maximum sleep time in seconds (raw u8 × 10).
pub const MAX_SLEEP_SECONDS: u16 = 2550;
/// Allowed LOD values in millimetres.
pub const ALLOWED_LOD_MM: [u8; 2] = [1, 2];

/// Errors raised while parsing the configuration window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// The supplied dump was not exactly 190 bytes.
    InvalidLength { expected: usize, actual: usize },
    /// A field-level error (used by callers that demand a strict parse).
    Field { field: &'static str, message: String },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::InvalidLength { expected, actual } => {
                write!(f, "configuration dump must be {expected} bytes, got {actual}")
            }
            ConfigError::Field { field, message } => write!(f, "{field}: {message}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// A non-fatal problem found while decoding the dump. The raw bytes are always
/// preserved; the affected field is `None` when its checksum failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigIssue {
    /// EEPROM offset the issue refers to.
    pub offset: usize,
    /// Field name, e.g. `"polling_rate"` or `"dpi_stage[3]"`.
    pub field: String,
    /// Human readable explanation.
    pub message: String,
}

/// A validation problem in a [`ConfigDraft`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    /// Draft field name, e.g. `"polling_rate_hz"` or `"dpi_stages[2].x_dpi"`.
    pub field: String,
    /// Human readable explanation.
    pub message: String,
}

impl fmt::Display for ValidationIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

/// Serialise byte vectors as lower-case hex strings and accept either a hex
/// string or a JSON array of bytes when deserialising.
pub mod hex_bytes {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::{hex_decode, hex_encode};

    /// Serialise `bytes` as a lower-case hex string.
    pub fn serialize<S: Serializer>(bytes: &Vec<u8>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&hex_encode(bytes))
    }

    /// Deserialise from a lower-case/upper-case hex string or from an array of
    /// byte values.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Hex(String),
            Seq(Vec<u8>),
        }
        match Repr::deserialize(deserializer)? {
            Repr::Hex(s) => hex_decode(&s).map_err(serde::de::Error::custom),
            Repr::Seq(v) => Ok(v),
        }
    }
}

/// Serde helper for `Option<Vec<u8>>`: `Some` is a lower-case hex string and
/// `None` is JSON `null`. Deserialisation accepts hex, a byte array, or null.
pub mod hex_bytes_opt {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::{hex_decode, hex_encode};

    /// Serialise `Some(bytes)` as hex and `None` as null.
    pub fn serialize<S: Serializer>(
        bytes: &Option<Vec<u8>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match bytes {
            Some(bytes) => serializer.serialize_some(&hex_encode(bytes)),
            None => serializer.serialize_none(),
        }
    }

    /// Deserialise `Option` from hex, byte array or null.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Vec<u8>>, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Hex(String),
            Seq(Vec<u8>),
        }
        let opt: Option<Repr> = Option::deserialize(deserializer)?;
        match opt {
            None => Ok(None),
            Some(Repr::Hex(s)) => hex_decode(&s).map(Some).map_err(serde::de::Error::custom),
            Some(Repr::Seq(v)) => Ok(Some(v)),
        }
    }
}

/// Encode bytes as a compact lower-case hex string.
pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Decode a compact hex string (whitespace and `0x` prefixes tolerated).
pub fn hex_decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':' && *c != '-' && *c != ',')
        .collect();
    let cleaned = cleaned.strip_prefix("0x").or_else(|| cleaned.strip_prefix("0X")).unwrap_or(&cleaned);
    if cleaned.len() % 2 != 0 {
        return Err(format!("hex string has an odd number of digits ({})", cleaned.len()));
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    let bytes = cleaned.as_bytes();
    for pair in bytes.chunks(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(c: u8) -> Result<u8, String> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        other => Err(format!("invalid hex digit '{}'", other as char)),
    }
}

/// Build a JM03 `[value, 0x55 - value]` pair.
#[inline]
pub const fn pair_from_value(value: u8) -> [u8; 2] {
    [value, 0x55u8.wrapping_sub(value)]
}

/// Validate a `[value, 0x55 - value]` pair and return its value.
#[inline]
pub const fn pair_value(raw: [u8; 2]) -> Option<u8> {
    if raw[1] == 0x55u8.wrapping_sub(raw[0]) {
        Some(raw[0])
    } else {
        None
    }
}

/// Map a wire polling-rate code to Hz. `None` for unknown codes.
///
/// `1=1000, 2=500, 4=250, 8=125, 0x10=2000` (the last one is decoded but not
/// writable by this crate).
pub const fn polling_code_to_hz(code: u8) -> Option<u16> {
    match code {
        1 => Some(1000),
        2 => Some(500),
        4 => Some(250),
        8 => Some(125),
        0x10 => Some(2000),
        _ => None,
    }
}

/// Map a polling rate in Hz to its verified wire code. Only the four values in
/// [`ALLOWED_POLLING_RATES`] are accepted.
pub const fn polling_hz_to_code(hz: u16) -> Option<u8> {
    match hz {
        125 => Some(8),
        250 => Some(4),
        500 => Some(2),
        1000 => Some(1),
        _ => None,
    }
}

/// Checksum check for a `[r, g, b, 0x55 - r - g - b]` DPI colour.
pub const fn color_checksum_ok(raw: [u8; 4]) -> bool {
    raw[3] == 0x55u8.wrapping_sub(raw[0]).wrapping_sub(raw[1]).wrapping_sub(raw[2])
}

/// Checksum check for a 4-byte key-matrix slot (`0x55 - sum(first 3)`).
pub const fn key_checksum_ok(raw: [u8; 4]) -> bool {
    raw[3] == 0x55u8.wrapping_sub(raw[0]).wrapping_sub(raw[1]).wrapping_sub(raw[2])
}

/// One verified, directly writable button action.
///
/// The 3-byte `code` is the low 24 bits of the original app's
/// `keyinfo_to_hardware_code` (FUN_004103e0), i.e. the first three bytes of
/// the 4-byte EEPROM key record. The fourth byte is always
/// `0x55 - sum(code)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyActionInfo {
    pub group: &'static str,
    pub name: &'static str,
    pub code: [u8; 3],
    pub note: &'static str,
}

/// Verified direct key actions. Media/keyboard/combo actions (record
/// `0x05 00 00` plus the 0x100 combo area) and macros are intentionally not
/// in this table: they require the extended data area and stay read-only.
pub const KEY_ACTIONS: &[KeyActionInfo] = &[
    KeyActionInfo {
        group: "鼠标",
        name: "未分配",
        code: [0x00, 0x00, 0x00],
        note: "不发送任何动作（原版“待定义按键”；空槽也是 00 00 00）",
    },
    KeyActionInfo {
        group: "鼠标",
        name: "鼠标左键",
        code: [0x01, 0x01, 0x00],
        note: "主按键；原版要求至少保留一个左键功能，否则拒绝应用",
    },
    KeyActionInfo {
        group: "鼠标",
        name: "鼠标右键",
        code: [0x01, 0x02, 0x00],
        note: "副按键（原版“右键”）",
    },
    KeyActionInfo {
        group: "鼠标",
        name: "鼠标中键",
        code: [0x01, 0x04, 0x00],
        note: "滚轮点击（原版“中键”）",
    },
    KeyActionInfo {
        group: "鼠标",
        name: "鼠标前进",
        code: [0x01, 0x10, 0x00],
        note: "前进侧键；对应原版 keyinfo 0x14（EEPROM 01 10 00）",
    },
    KeyActionInfo {
        group: "鼠标",
        name: "鼠标后退",
        code: [0x01, 0x08, 0x00],
        note: "后退侧键；对应原版 keyinfo 0x15（EEPROM 01 08 00）",
    },
    KeyActionInfo {
        group: "DPI",
        name: "DPI +",
        code: [0x02, 0x02, 0x00],
        note: "提高一档 DPI（原版 keyinfo 0xA8 → 硬件码 0x202）",
    },
    KeyActionInfo {
        group: "DPI",
        name: "DPI -",
        code: [0x02, 0x03, 0x00],
        note: "降低一档 DPI（原版 keyinfo 0xA9 → 硬件码 0x302）",
    },
    KeyActionInfo {
        group: "DPI",
        name: "DPI Loop",
        code: [0x02, 0x01, 0x00],
        note: "在已启用档位间循环（原版 keyinfo 0xAA → 硬件码 0x102）",
    },
    KeyActionInfo {
        group: "特色功能",
        name: "火力键",
        code: [0x04, 0x0A, 0x03],
        note: "原厂火力键动作（keyinfo 0xA4 参数 0x0A03；默认键 7 即此值）",
    },
    KeyActionInfo {
        group: "特色功能",
        name: "RGB 开关",
        code: [0x08, 0x00, 0x00],
        note: "主灯/灯效总开关（原版 keyinfo 0xA7 → 硬件码 0x08）",
    },
    KeyActionInfo {
        group: "特色功能",
        name: "灯效切换",
        code: [0x07, 0x00, 0x00],
        note: "切换主灯灯效（原版 keyinfo 0xAC → 硬件码 0x07）",
    },
];

/// Build the 4-byte EEPROM key record for a verified 3-byte code.
pub const fn key_record_from_code(code: [u8; 3]) -> [u8; 4] {
    [
        code[0],
        code[1],
        code[2],
        0x55u8.wrapping_sub(code[0]).wrapping_sub(code[1]).wrapping_sub(code[2]),
    ]
}

/// Look up a verified direct action by its 3-byte code.
pub fn key_action_for_code(code: [u8; 3]) -> Option<&'static KeyActionInfo> {
    KEY_ACTIONS.iter().find(|a| a.code == code)
}

/// One edited key slot in a [`ConfigDraft`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEditDraft {
    /// 0-based custom-key index (`0..=5` = K1..=K6; only physical buttons).
    #[serde(default)]
    pub index: u8,
    /// Verified 3-byte direct action code.
    #[serde(default)]
    pub code: [u8; 3],
}

impl KeyEditDraft {
    /// Full 4-byte record including the `0x55 - sum` checksum.
    pub const fn to_record(&self) -> [u8; 4] {
        key_record_from_code(self.code)
    }
}

/// One decoded DPI stage (`[x_low8, y_low8, flags, checksum]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiStage {
    /// Stage index `0..=7`.
    pub index: u8,
    /// Decoded X DPI; `None` when the stage checksum failed.
    pub x_dpi: Option<u16>,
    /// Decoded Y DPI; `None` when the stage checksum failed.
    pub y_dpi: Option<u16>,
    /// Raw flags byte (always preserved).
    pub flags: u8,
    /// The exact 4 raw bytes.
    pub raw: [u8; 4],
    /// Whether the stage checksum is valid.
    pub checksum_ok: bool,
    /// Whether reserved flag bits (`0x22`) are set. They are preserved
    /// verbatim when the stage is edited; the field is informational.
    pub unverified_flags: bool,
}

impl DpiStage {
    /// Whether this stage can be safely rewritten by [`DpiCodec`].
    ///
    /// A stage with a valid checksum can always be edited: multiplier bits are
    /// decoded as ×100 and reserved bits (`0x22`) are preserved by
    /// [`DpiCodec::edit_stage`].
    pub fn is_editable(&self) -> bool {
        self.checksum_ok
    }
}

/// One DPI indicator colour (`[r, g, b, 0x55 - r - g - b]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiColor {
    /// Colour index `0..=7`, matching the DPI stage index.
    pub index: u8,
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
    /// The exact 4 raw bytes.
    pub raw: [u8; 4],
    /// Whether the colour checksum is valid.
    pub checksum_ok: bool,
}

/// One key-matrix slot (`[code_lo, code_hi, modifier, 0x55 - sum(first 3)]`),
/// kept raw and read-only. The exact meaning of the first three bytes is not
/// needed for the features this crate writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySlot {
    /// Slot index `0..=15`.
    pub index: u8,
    /// The exact 4 raw bytes.
    pub raw: [u8; 4],
    /// Whether the slot checksum is valid.
    pub checksum_ok: bool,
}

/// Decoded contents of the 190-byte configuration window.
///
/// The full raw dump is always kept in [`MouseConfig::raw`]. Decoded fields
/// whose checksum failed are `None` and reported in [`MouseConfig::issues`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MouseConfig {
    /// The exact 190-byte dump (`0x0000..=0x00BD`), hex-encoded in JSON.
    #[serde(with = "hex_bytes")]
    pub raw: Vec<u8>,
    /// Raw polling-rate code at `0x00`.
    pub polling_rate_code: u8,
    /// Polling rate in Hz (`125/250/500/1000/2000`), `None` if unknown/bad.
    pub polling_rate_hz: Option<u16>,
    /// Number of active DPI stages (`1..=8`).
    pub dpi_count: Option<u8>,
    /// Active DPI stage index, 0-based (`0x04`).
    pub active_dpi_index: Option<u8>,
    /// Lift-off distance in mm (`1` or `2`, `0x0A`).
    pub lod_mm: Option<u8>,
    /// The 8 DPI stages (`0x0C..0x2B`).
    pub dpi_stages: Vec<DpiStage>,
    /// The 8 DPI indicator colours (`0x2C..0x4B`).
    pub colors: Vec<DpiColor>,
    /// Raw DPI effect block (`0x4C..0x5F`, read-only).
    #[serde(with = "hex_bytes")]
    pub dpi_effect_raw: Vec<u8>,
    /// The 16 key-matrix slots (`0x60..0x9F`, read-only).
    pub key_slots: Vec<KeySlot>,
    /// Raw main-lighting block (`0xA0..0xA8`, 9 bytes, read-only).
    #[serde(with = "hex_bytes")]
    pub lighting_raw: Vec<u8>,
    /// Debounce time in ms (`1..=16`, `0xA9`).
    pub debounce_ms: Option<u8>,
    /// Motion sync (`0xAB`).
    pub motion_sync: Option<bool>,
    /// Sleep time in seconds (`0xAD`, raw value × 10).
    pub sleep_seconds: Option<u16>,
    /// Angle snapping / line fix (`0xAF`).
    pub angle_snap: Option<bool>,
    /// Ripple control (`0xB1`).
    pub ripple_control: Option<bool>,
    /// LED off while moving (`0xB3`).
    pub led_off_on_moving: Option<bool>,
    /// Raw undecoded tail (`0xB5..0xBD`, read-only).
    #[serde(with = "hex_bytes")]
    pub tail_raw: Vec<u8>,
    /// Non-fatal decode issues; empty for the known-good device dump.
    pub issues: Vec<ConfigIssue>,
}

fn read_pair(
    raw: &[u8],
    offset: usize,
    field: &str,
    issues: &mut Vec<ConfigIssue>,
) -> Option<u8> {
    let value = raw[offset];
    let check = raw[offset + 1];
    if check == 0x55u8.wrapping_sub(value) {
        Some(value)
    } else {
        issues.push(ConfigIssue {
            offset,
            field: field.to_string(),
            message: format!(
                "pair checksum mismatch: value 0x{value:02X}, check 0x{check:02X}, expected 0x{:02X}",
                0x55u8.wrapping_sub(value)
            ),
        });
        None
    }
}

fn read_bool_pair(
    raw: &[u8],
    offset: usize,
    field: &str,
    issues: &mut Vec<ConfigIssue>,
) -> Option<bool> {
    match read_pair(raw, offset, field, issues) {
        Some(0) => Some(false),
        Some(1) => Some(true),
        Some(other) => {
            issues.push(ConfigIssue {
                offset,
                field: field.to_string(),
                message: format!("unexpected boolean value 0x{other:02X} (expected 0 or 1)"),
            });
            None
        }
        None => None,
    }
}

impl MouseConfig {
    /// Parse a 190-byte dump. Fails only if the length is wrong; checksum and
    /// range problems are recorded in [`MouseConfig::issues`] and the raw dump
    /// is always preserved.
    pub fn parse(raw: &[u8]) -> Result<Self, ConfigError> {
        if raw.len() != CONFIG_LEN {
            return Err(ConfigError::InvalidLength { expected: CONFIG_LEN, actual: raw.len() });
        }
        let mut issues: Vec<ConfigIssue> = Vec::new();

        // 0x00 polling rate
        let polling_rate_code = raw[OFF_POLLING];
        let polling_rate_hz = match read_pair(raw, OFF_POLLING, "polling_rate", &mut issues) {
            Some(code) => match polling_code_to_hz(code) {
                Some(hz) => Some(hz),
                None => {
                    issues.push(ConfigIssue {
                        offset: OFF_POLLING,
                        field: "polling_rate".to_string(),
                        message: format!("unknown polling-rate code 0x{code:02X}"),
                    });
                    None
                }
            },
            None => None,
        };

        // 0x02 DPI stage count
        let dpi_count = match read_pair(raw, OFF_DPI_COUNT, "dpi_count", &mut issues) {
            Some(n) if (1..=MAX_DPI_COUNT).contains(&n) => Some(n),
            Some(n) => {
                issues.push(ConfigIssue {
                    offset: OFF_DPI_COUNT,
                    field: "dpi_count".to_string(),
                    message: format!("DPI count {n} is outside 1..={MAX_DPI_COUNT}"),
                });
                None
            }
            None => None,
        };

        // 0x04 active DPI index (0-based)
        let active_dpi_index = match read_pair(raw, OFF_ACTIVE_DPI, "active_dpi_index", &mut issues) {
            Some(v) if v < MAX_DPI_COUNT => {
                if let Some(count) = dpi_count {
                    if v >= count {
                        issues.push(ConfigIssue {
                            offset: OFF_ACTIVE_DPI,
                            field: "active_dpi_index".to_string(),
                            message: format!(
                                "active DPI index {v} is not below the DPI count {count}"
                            ),
                        });
                    }
                }
                Some(v)
            }
            Some(v) => {
                issues.push(ConfigIssue {
                    offset: OFF_ACTIVE_DPI,
                    field: "active_dpi_index".to_string(),
                    message: format!("active DPI index {v} is outside 0..={}", MAX_DPI_COUNT - 1),
                });
                None
            }
            None => None,
        };

        // 0x0A LOD
        let lod_mm = match read_pair(raw, OFF_LOD, "lod_mm", &mut issues) {
            Some(v) if ALLOWED_LOD_MM.contains(&v) => Some(v),
            Some(v) => {
                issues.push(ConfigIssue {
                    offset: OFF_LOD,
                    field: "lod_mm".to_string(),
                    message: format!("unsupported LOD value {v} (expected 1 or 2 mm)"),
                });
                None
            }
            None => None,
        };

        // 0x0C..0x2B DPI stages
        let mut dpi_stages = Vec::with_capacity(DPI_STAGE_COUNT);
        for i in 0..DPI_STAGE_COUNT {
            let offset = OFF_DPI_STAGES + i * 4;
            let raw4 = [raw[offset], raw[offset + 1], raw[offset + 2], raw[offset + 3]];
            let decoded: DecodedDpiStage = DpiCodec::decode_stage(raw4);
            if !decoded.checksum_ok {
                issues.push(ConfigIssue {
                    offset,
                    field: format!("dpi_stage[{i}]"),
                    message: format!(
                        "stage checksum mismatch: stored 0x{:02X}, expected 0x{:02X}",
                        raw4[3],
                        DpiCodec::stage_checksum(raw4[0], raw4[1], raw4[2])
                    ),
                });
            }
            if decoded.unverified_flags {
                issues.push(ConfigIssue {
                    offset,
                    field: format!("dpi_stage[{i}]"),
                    message: format!(
                        "flags 0x{:02X} contain reserved bits 0x{:02X}; they are ignored by the decoder and preserved on edit",
                        decoded.flags,
                        decoded.flags & crate::core::dpi::FLAG_RESERVED_MASK
                    ),
                });
            }
            dpi_stages.push(DpiStage {
                index: i as u8,
                x_dpi: if decoded.checksum_ok { Some(decoded.x_dpi) } else { None },
                y_dpi: if decoded.checksum_ok { Some(decoded.y_dpi) } else { None },
                flags: decoded.flags,
                raw: raw4,
                checksum_ok: decoded.checksum_ok,
                unverified_flags: decoded.unverified_flags,
            });
        }

        // 0x2C..0x4B DPI colours
        let mut colors = Vec::with_capacity(COLOR_COUNT);
        for i in 0..COLOR_COUNT {
            let offset = OFF_COLORS + i * 4;
            let raw4 = [raw[offset], raw[offset + 1], raw[offset + 2], raw[offset + 3]];
            let ok = color_checksum_ok(raw4);
            if !ok {
                issues.push(ConfigIssue {
                    offset,
                    field: format!("color[{i}]"),
                    message: format!(
                        "color checksum mismatch: stored 0x{:02X}, expected 0x{:02X}",
                        raw4[3],
                        0x55u8.wrapping_sub(raw4[0]).wrapping_sub(raw4[1]).wrapping_sub(raw4[2])
                    ),
                });
            }
            colors.push(DpiColor {
                index: i as u8,
                r: raw4[0],
                g: raw4[1],
                b: raw4[2],
                raw: raw4,
                checksum_ok: ok,
            });
        }

        // 0x4C..0x5F DPI effect (raw only)
        let dpi_effect_raw = raw[OFF_DPI_EFFECT..OFF_DPI_EFFECT + DPI_EFFECT_LEN].to_vec();

        // 0x60..0x9F key matrix
        let mut key_slots = Vec::with_capacity(KEY_COUNT);
        for i in 0..KEY_COUNT {
            let offset = OFF_KEYS + i * 4;
            let raw4 = [raw[offset], raw[offset + 1], raw[offset + 2], raw[offset + 3]];
            let ok = key_checksum_ok(raw4);
            if !ok {
                issues.push(ConfigIssue {
                    offset,
                    field: format!("key_slot[{i}]"),
                    message: format!(
                        "key-slot checksum mismatch: stored 0x{:02X}, expected 0x{:02X}",
                        raw4[3],
                        0x55u8.wrapping_sub(raw4[0]).wrapping_sub(raw4[1]).wrapping_sub(raw4[2])
                    ),
                });
            }
            key_slots.push(KeySlot { index: i as u8, raw: raw4, checksum_ok: ok });
        }

        // 0xA0..0xA8 main lighting (raw only)
        let lighting_raw = raw[OFF_LIGHTING..OFF_LIGHTING + LIGHTING_LEN].to_vec();

        // 0xA9 debounce
        let debounce_ms = match read_pair(raw, OFF_DEBOUNCE, "debounce_ms", &mut issues) {
            Some(v) if (MIN_DEBOUNCE_MS..=MAX_DEBOUNCE_MS).contains(&v) => Some(v),
            Some(v) => {
                issues.push(ConfigIssue {
                    offset: OFF_DEBOUNCE,
                    field: "debounce_ms".to_string(),
                    message: format!(
                        "debounce {v} ms is outside {MIN_DEBOUNCE_MS}..={MAX_DEBOUNCE_MS}"
                    ),
                });
                None
            }
            None => None,
        };

        // 0xAB motion sync
        let motion_sync = read_bool_pair(raw, OFF_MOTION_SYNC, "motion_sync", &mut issues);
        // 0xAD sleep: raw value × 10 s
        let sleep_seconds = read_pair(raw, OFF_SLEEP, "sleep_seconds", &mut issues)
            .map(|raw_units| raw_units as u16 * 10);
        // 0xAF angle snap
        let angle_snap = read_bool_pair(raw, OFF_ANGLE_SNAP, "angle_snap", &mut issues);
        // 0xB1 ripple control
        let ripple_control = read_bool_pair(raw, OFF_RIPPLE, "ripple_control", &mut issues);
        // 0xB3 LED off while moving
        let led_off_on_moving = read_bool_pair(raw, OFF_LED_OFF_MOVING, "led_off_on_moving", &mut issues);

        // 0xB5..0xBD undecoded tail (raw only)
        let tail_raw = raw[OFF_TAIL..OFF_TAIL + TAIL_LEN].to_vec();

        Ok(MouseConfig {
            raw: raw.to_vec(),
            polling_rate_code,
            polling_rate_hz,
            dpi_count,
            active_dpi_index,
            lod_mm,
            dpi_stages,
            colors,
            dpi_effect_raw,
            key_slots,
            lighting_raw,
            debounce_ms,
            motion_sync,
            sleep_seconds,
            angle_snap,
            ripple_control,
            led_off_on_moving,
            tail_raw,
            issues,
        })
    }

    /// Whether any non-fatal decode issue was found.
    pub fn has_issues(&self) -> bool {
        !self.issues.is_empty()
    }

    /// DPI values of the active stages, X axis. Stops at the first stage that
    /// cannot be decoded or at `dpi_count` (defaults to all 8).
    pub fn active_dpi_values(&self) -> Vec<u16> {
        let count = self.dpi_count.unwrap_or(MAX_DPI_COUNT) as usize;
        self.dpi_stages
            .iter()
            .take(count)
            .filter_map(|s| s.x_dpi)
            .collect()
    }

    /// Return the stage at `index` if it is in range.
    pub fn stage(&self, index: usize) -> Option<&DpiStage> {
        self.dpi_stages.get(index)
    }
}

/// Editable DPI stage for a [`ConfigDraft`].
///
/// `None` means "keep the device value". X and Y are independent; a linked XY
/// stage is simply one where both values are equal. Setting only `x_dpi`
/// mirrors X onto Y (the conservative default), while setting only `y_dpi`
/// changes Y and keeps X.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiStageDraft {
    /// Requested X DPI (`50..=26000`, step 50), or `None` to keep it.
    #[serde(default)]
    pub x_dpi: Option<u16>,
    /// Requested Y DPI (`50..=26000`, step 50), or `None` to keep / mirror X.
    #[serde(default)]
    pub y_dpi: Option<u16>,
}

impl DpiStageDraft {
    /// A linked-XY stage: both axes get `dpi`.
    pub const fn linked(dpi: u16) -> Self {
        DpiStageDraft { x_dpi: Some(dpi), y_dpi: Some(dpi) }
    }

    /// Leave this stage untouched.
    pub const fn unchanged() -> Self {
        DpiStageDraft { x_dpi: None, y_dpi: None }
    }
}

/// Complete main-LED target. The seven bytes share one checksum, so unlike
/// scalar fields the whole block is written together as one ≤10-byte patch at
/// `0xA0..=0xA6`. `0xA7..=0xA8` are never touched.
///
/// `mode` uses the raw firmware values already verified on hardware:
/// `4=关闭, 2=常亮, 1=呼吸, 0=流光, 3=霓虹, 5=跑马, 7=混彩呼吸`.
/// `speed` / `brightness` must be one of the 10 raw values the original
/// `EEPROM_To_MainRGB` decoder accepts for that mode; arbitrary 0..255 bytes
/// are rejected. Multi-colour effects carry RGB `0,0,0` (not black/off).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MainLedDraft {
    /// Raw firmware mode byte (one of [`MAIN_LED_MODE_OPTIONS`]).
    pub mode: u8,
    /// RGB triple; must be `[0, 0, 0]` for multi-colour/off, any RGB for
    /// single-colour modes.
    pub color: [u8; 3],
    /// Raw speed byte from the mode's 10-value table.
    pub speed: u8,
    /// Raw brightness byte from the mode's 10-value table.
    pub brightness: u8,
}

impl MainLedDraft {
    /// Decode a main-LED block only when it is canonical and writable. An
    /// unknown mode, a non-zero RGB in a multi-colour mode, or a raw
    /// speed/brightness outside the firmware table yields `None`, so applying
    /// an unrelated draft never rewrites the lighting block.
    pub fn from_config(config: &MouseConfig) -> Option<Self> {
        let block = config.lighting_raw.get(..MAIN_LED_BLOCK_LEN)?;
        let draft = MainLedDraft {
            mode: block[0],
            color: [block[1], block[2], block[3]],
            speed: block[4],
            brightness: block[5],
        };
        // A bad 0xA6 checksum makes the block non-canonical: leave it alone
        // for unrelated edits, and only rebuild it once the user actually
        // edits a main-LED field (draft != baseline).
        if draft.validation_issues("main_led").is_empty()
            && draft.to_eeprom_bytes()[6] == block[6]
        {
            Some(draft)
        } else {
            None
        }
    }

    pub fn validation_issues(&self, field: &str) -> Vec<ValidationIssue> {
        let mut out = Vec::new();
        let mut push = |sub: &str, message: String| {
            out.push(ValidationIssue {
                field: format!("{field}.{sub}"),
                message,
            });
        };
        if !main_led_mode_known(self.mode) {
            push(
                "mode",
                format!(
                    "主灯模式 0x{:02X} 未验证，不能写入；只支持 关闭/常亮/呼吸/流光/霓虹/跑马/混彩呼吸",
                    self.mode
                ),
            );
            return out;
        }
        if self.mode == 4 {
            if self.color != [0, 0, 0] {
                push("color", "主灯关闭时原始 RGB 必须为 0,0,0".into());
            }
            if self.speed != 0 {
                push("speed", "主灯关闭时速度原始值必须为 0".into());
            }
            if self.brightness != 0 {
                push("brightness", "主灯关闭时亮度原始值必须为 0".into());
            }
            return out;
        }
        if main_led_mode_is_multi(self.mode) && self.color != [0, 0, 0] {
            push(
                "color",
                "RGB 多色灯效的原始 RGB 必须为 0,0,0（由固件生成颜色，0 不是黑色）".into(),
            );
        }
        if !main_led_mode_is_multi(self.mode) && self.color == [0, 0, 0] {
            push(
                "color",
                "单色模式（常亮/呼吸/跑马）的 RGB 不能为 0,0,0，否则灯会熄灭；请选择非黑颜色".into(),
            );
        }
        if main_led_brightness_level(self.mode, self.brightness).is_none() {
            push(
                "brightness",
                format!(
                    "亮度原始值 0x{:02X} 不在该模式的 10 档表内，不能写入",
                    self.brightness
                ),
            );
        }
        if main_led_mode_has_speed(self.mode) {
            if main_led_speed_level(self.mode, self.speed).is_none() {
                push(
                    "speed",
                    format!(
                        "速度原始值 0x{:02X} 不在该模式的 10 档表内，不能写入",
                        self.speed
                    ),
                );
            }
        } else if self.mode == 2
            && self.speed != 0
            && !main_led_speed_table(2).contains(&self.speed)
        {
            // 常亮 ignores speed; allow 0 (as firmware stores when unused) or
            // a valid table value, but never an arbitrary byte.
            push(
                "speed",
                format!(
                    "常亮模式不使用速度；速度必须为 0 或该表内的合法值（收到 0x{:02X}）",
                    self.speed
                ),
            );
        }
        out
    }

    /// Encode `[mode, r, g, b, speed, brightness, checksum]`.
    pub fn to_eeprom_bytes(&self) -> [u8; MAIN_LED_BLOCK_LEN] {
        let checksum = 0x55u8
            .wrapping_sub(self.mode)
            .wrapping_sub(self.color[0])
            .wrapping_sub(self.color[1])
            .wrapping_sub(self.color[2])
            .wrapping_sub(self.speed)
            .wrapping_sub(self.brightness);
        [
            self.mode,
            self.color[0],
            self.color[1],
            self.color[2],
            self.speed,
            self.brightness,
            checksum,
        ]
    }
}

/// Editable values for [`crate::core::apply::plan_patch`].
///
/// Every field is optional; `None` means "leave the device value unchanged".
/// Use [`ConfigDraft::from_config`] to obtain a complete editable copy of a
/// [`MouseConfig`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigDraft {
    /// Polling rate in Hz: `125`, `250`, `500` or `1000`.
    #[serde(default)]
    pub polling_rate_hz: Option<u16>,
    /// Number of active DPI stages, `1..=8`.
    #[serde(default)]
    pub dpi_count: Option<u8>,
    /// Active DPI stage index (0-based), `< dpi_count`.
    #[serde(default)]
    pub active_dpi_index: Option<u8>,
    /// Lift-off distance in mm: `1` or `2`.
    #[serde(default)]
    pub lod_mm: Option<u8>,
    /// 8 DPI stages. Leave empty to make no DPI-stage edits; otherwise the
    /// length must be exactly 8.
    #[serde(default)]
    pub dpi_stages: Vec<DpiStageDraft>,
    /// 8 DPI indicator colours as RGB triplets (`[r, g, b]`). Leave empty to
    /// make no colour edits; otherwise the length must be exactly 8. Each
    /// colour is written as `[r, g, b, 0x55 - r - g - b]` at `0x2C + 4*i`.
    #[serde(default)]
    pub dpi_colors: Vec<[u8; 3]>,
    /// Debounce time in ms, `1..=16`.
    #[serde(default)]
    pub debounce_ms: Option<u8>,
    /// Motion sync on/off.
    #[serde(default)]
    pub motion_sync: Option<bool>,
    /// Sleep time in seconds, multiple of 10, `0..=2550`.
    #[serde(default)]
    pub sleep_seconds: Option<u16>,
    /// Angle snapping on/off.
    #[serde(default)]
    pub angle_snap: Option<bool>,
    /// Ripple control on/off.
    #[serde(default)]
    pub ripple_control: Option<bool>,
    /// Turn the LED off while the mouse is moving.
    #[serde(default)]
    pub led_off_on_moving: Option<bool>,
    /// Complete main-LED target (`0xA0..=0xA6`); `None` leaves it untouched.
    /// Editing any of mode/color/speed/brightness writes the whole 7-byte
    /// block together because of the shared checksum.
    #[serde(default)]
    pub main_led: Option<MainLedDraft>,
    /// Edited physical-key slots (K1..=K6). Each edit rewrites one complete
    /// 4-byte record at `0x60 + 4*index`; untouched slots — including the
    /// K6 media/keyboard record and the slots of non-existent K7+ buttons —
    /// stay as-is.
    #[serde(default)]
    pub key_edits: Vec<KeyEditDraft>,
}

impl ConfigDraft {
    /// Build a complete draft from decoded configuration.
    ///
    /// Fields that failed to decode become `None` (and therefore stay
    /// untouched if the draft is applied without explicitly setting them).
    pub fn from_config(config: &MouseConfig) -> Self {
        ConfigDraft {
            polling_rate_hz: config.polling_rate_hz,
            dpi_count: config.dpi_count,
            active_dpi_index: config.active_dpi_index,
            lod_mm: config.lod_mm,
            dpi_stages: config
                .dpi_stages
                .iter()
                .map(|stage| DpiStageDraft { x_dpi: stage.x_dpi, y_dpi: stage.y_dpi })
                .collect(),
            dpi_colors: config.colors.iter().map(|c| [c.r, c.g, c.b]).collect(),
            debounce_ms: config.debounce_ms,
            motion_sync: config.motion_sync,
            sleep_seconds: config.sleep_seconds,
            angle_snap: config.angle_snap,
            ripple_control: config.ripple_control,
            led_off_on_moving: config.led_off_on_moving,
            main_led: MainLedDraft::from_config(config),
            key_edits: Vec::new(),
        }
    }

    /// Validate the draft on its own. Returns every problem found (empty =
    /// valid). Cross-field checks that need the original configuration (e.g.
    /// `active_dpi_index < dpi_count`) are performed by
    /// [`crate::core::apply::plan_patch`].
    pub fn validate(&self) -> Vec<ValidationIssue> {
        let mut out = Vec::new();
        let mut push = |field: &str, message: String| {
            out.push(ValidationIssue { field: field.to_string(), message });
        };

        if let Some(hz) = self.polling_rate_hz {
            if polling_hz_to_code(hz).is_none() {
                push(
                    "polling_rate_hz",
                    format!(
                        "回报率只支持 125 / 250 / 500 / 1000 Hz（收到 {hz} Hz）"
                    ),
                );
            }
        }
        if let Some(n) = self.dpi_count {
            if !(1..=MAX_DPI_COUNT).contains(&n) {
                push("dpi_count", format!("DPI 档数必须在 1..={MAX_DPI_COUNT} 之间（收到 {n}）"));
            }
        }
        if let Some(idx) = self.active_dpi_index {
            if idx >= MAX_DPI_COUNT {
                push(
                    "active_dpi_index",
                    format!("当前 DPI 档索引必须在 0..={} 之间（收到 {idx}）", MAX_DPI_COUNT - 1),
                );
            } else if let Some(count) = self.dpi_count {
                if idx >= count {
                    push(
                        "active_dpi_index",
                        format!("当前 DPI 档索引 {idx} 必须小于 DPI 档数 {count}"),
                    );
                }
            }
        }
        if let Some(lod) = self.lod_mm {
            if !ALLOWED_LOD_MM.contains(&lod) {
                push("lod_mm", format!("LOD 只支持 1 或 2 mm（收到 {lod}）"));
            }
        }
        if !self.dpi_stages.is_empty() && self.dpi_stages.len() != DPI_STAGE_COUNT {
            push(
                "dpi_stages",
                format!(
                    "dpi_stages 要么留空，要么必须正好 {DPI_STAGE_COUNT} 项（收到 {} 项）",
                    self.dpi_stages.len()
                ),
            );
        } else {
            for (i, stage) in self.dpi_stages.iter().enumerate() {
                for (axis, value) in [("x_dpi", stage.x_dpi), ("y_dpi", stage.y_dpi)] {
                    if let Some(dpi) = value {
                        if dpi < crate::core::dpi::DPI_MIN || dpi > crate::core::dpi::DPI_MAX {
                            push(
                                &format!("dpi_stages[{i}].{axis}"),
                                format!(
                                    "DPI 必须在 {}..={} 之间（收到 {dpi}）",
                                    crate::core::dpi::DPI_MIN,
                                    crate::core::dpi::DPI_MAX
                                ),
                            );
                        } else if dpi % crate::core::dpi::DPI_STEP != 0 {
                            push(
                                &format!("dpi_stages[{i}].{axis}"),
                                format!("DPI 必须是 50 的整数倍（收到 {dpi}）"),
                            );
                        }
                    }
                }
            }
        }
        if !self.dpi_colors.is_empty() && self.dpi_colors.len() != COLOR_COUNT {
            push(
                "dpi_colors",
                format!(
                    "dpi_colors 要么留空，要么必须正好 {COLOR_COUNT} 项（收到 {} 项）",
                    self.dpi_colors.len()
                ),
            );
        }
        if let Some(ms) = self.debounce_ms {
            if !(MIN_DEBOUNCE_MS..=MAX_DEBOUNCE_MS).contains(&ms) {
                push(
                    "debounce_ms",
                    format!("按键响应时间必须在 {MIN_DEBOUNCE_MS}..={MAX_DEBOUNCE_MS} ms 之间（收到 {ms} ms）"),
                );
            }
        }
        if let Some(sec) = self.sleep_seconds {
            if sec > MAX_SLEEP_SECONDS {
                push("sleep_seconds", format!("休眠时间不能超过 {MAX_SLEEP_SECONDS} 秒（收到 {sec} 秒）"));
            } else if sec % 10 != 0 {
                push("sleep_seconds", format!("休眠时间必须是 10 秒的整数倍（收到 {sec} 秒）"));
            }
        }
        if let Some(led) = &self.main_led {
            out.extend(led.validation_issues("main_led"));
        }
        let mut seen_keys = std::collections::BTreeSet::new();
        for edit in &self.key_edits {
            let index = edit.index as usize;
            if index >= WRITABLE_KEY_COUNT {
                out.push(ValidationIssue {
                    field: format!("key_edits[{}].index", edit.index),
                    message: format!(
                        "只能编辑前 {WRITABLE_KEY_COUNT} 个实体按键（K1–K6）；槽 {} 不是可映射键",
                        index + 1
                    ),
                });
                continue;
            }
            if !seen_keys.insert(edit.index) {
                out.push(ValidationIssue {
                    field: format!("key_edits[{}]", edit.index),
                    message: format!("按键 {} 在草稿中重复出现", index + 1),
                });
            }
            if key_action_for_code(edit.code).is_none() {
                out.push(ValidationIssue {
                    field: format!("key_edits[{}]", edit.index),
                    message: format!(
                        "按键 {} 的动作 {:02X} {:02X} {:02X} 未验证，不能写入（仅支持鼠标键、DPI+/-/Loop、火力键、RGB 开关、灯效切换、未分配）",
                        index + 1,
                        edit.code[0],
                        edit.code[1],
                        edit.code[2]
                    ),
                });
            }
        }
        out
    }

    /// Whether this draft would leave everything untouched (all editable
    /// fields `None`/empty).
    pub fn is_empty(&self) -> bool {
        self.polling_rate_hz.is_none()
            && self.dpi_count.is_none()
            && self.active_dpi_index.is_none()
            && self.lod_mm.is_none()
            && self.dpi_stages.iter().all(|s| s.x_dpi.is_none() && s.y_dpi.is_none())
            && self.dpi_colors.is_empty()
            && self.debounce_ms.is_none()
            && self.motion_sync.is_none()
            && self.sleep_seconds.is_none()
            && self.angle_snap.is_none()
            && self.ripple_control.is_none()
            && self.led_off_on_moving.is_none()
            && self.main_led.is_none()
            && self.key_edits.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &[u8] = include_bytes!("../../tests/fixtures/eeprom_0x0000_0x00bd.bin");

    fn sample() -> MouseConfig {
        MouseConfig::parse(DUMP).unwrap()
    }

    #[test]
    fn parses_the_known_good_device_dump() {
        let cfg = sample();
        assert_eq!(cfg.raw, DUMP);
        assert!(cfg.issues.is_empty(), "unexpected issues: {:?}", cfg.issues);
        assert_eq!(cfg.polling_rate_code, 4);
        assert_eq!(cfg.polling_rate_hz, Some(250));
        assert_eq!(cfg.dpi_count, Some(6));
        assert_eq!(cfg.active_dpi_index, Some(3));
        assert_eq!(cfg.lod_mm, Some(1));
        assert_eq!(cfg.active_dpi_values(), vec![400, 800, 1600, 2400, 3200, 6400]);
        let all: Vec<u16> = cfg.dpi_stages.iter().map(|s| s.x_dpi.unwrap()).collect();
        assert_eq!(all, vec![400, 800, 1600, 2400, 3200, 6400, 12000, 19000]);
        for stage in &cfg.dpi_stages {
            assert!(stage.checksum_ok);
            assert!(!stage.unverified_flags);
            assert_eq!(stage.x_dpi, stage.y_dpi);
            assert!(stage.is_editable());
        }
        assert_eq!(cfg.dpi_stages[7].raw, [0x7B, 0x7B, 0x44, 0x1B]);
        assert_eq!(cfg.dpi_stages[7].flags, 0x44);
    }

    #[test]
    fn parses_colors_keys_and_lighting() {
        let cfg = sample();
        let colors: Vec<(u8, u8, u8)> = cfg.colors.iter().map(|c| (c.r, c.g, c.b)).collect();
        assert_eq!(
            colors,
            vec![
                (0xFF, 0x00, 0x00),
                (0x00, 0x00, 0xFF),
                (0x00, 0xFF, 0x00),
                (0xFF, 0xFF, 0x00),
                (0x00, 0xFF, 0xFF),
                (0xFF, 0x00, 0xFF),
                (0x00, 0xFF, 0xFF),
                (0xFF, 0xFF, 0xFF),
            ]
        );
        assert!(cfg.colors.iter().all(|c| c.checksum_ok));
        assert_eq!(cfg.key_slots.len(), 16);
        assert_eq!(cfg.key_slots[0].raw, [0x01, 0x01, 0x00, 0x53]);
        assert!(cfg.key_slots.iter().all(|k| k.checksum_ok));
        assert_eq!(cfg.key_slots[15].raw, [0x00, 0x00, 0x00, 0x55]);
        assert_eq!(cfg.lighting_raw, [0x00, 0x00, 0x00, 0x00, 0x05, 0x70, 0xE0, 0x00, 0x55]);
        assert_eq!(cfg.dpi_effect_raw.len(), 20);
        assert_eq!(&cfg.dpi_effect_raw[..8], &[0x02, 0x53, 0x80, 0xD5, 0x03, 0x52, 0x00, 0x55]);
        assert_eq!(cfg.tail_raw, [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn parses_the_remaining_scalar_fields() {
        let cfg = sample();
        assert_eq!(cfg.debounce_ms, Some(8));
        assert_eq!(cfg.motion_sync, Some(true));
        assert_eq!(cfg.sleep_seconds, Some(30));
        assert_eq!(cfg.angle_snap, Some(false));
        assert_eq!(cfg.ripple_control, Some(false));
        assert_eq!(cfg.led_off_on_moving, Some(true));
    }

    #[test]
    fn rejects_wrong_dump_length() {
        assert_eq!(
            MouseConfig::parse(&DUMP[..189]),
            Err(ConfigError::InvalidLength { expected: 190, actual: 189 })
        );
        let mut too_long = DUMP.to_vec();
        too_long.push(0);
        assert!(matches!(MouseConfig::parse(&too_long), Err(ConfigError::InvalidLength { .. })));
    }

    #[test]
    fn bad_pair_keeps_raw_and_reports_issue() {
        let mut raw = DUMP.to_vec();
        raw[OFF_POLLING + 1] = 0x00; // break the check byte
        let cfg = MouseConfig::parse(&raw).unwrap();
        assert_eq!(cfg.raw, raw);
        assert_eq!(cfg.polling_rate_code, 4);
        assert_eq!(cfg.polling_rate_hz, None);
        assert!(cfg.has_issues());
        assert!(cfg.issues.iter().any(|i| i.field == "polling_rate" && i.offset == 0));
        // Unaffected fields still decode.
        assert_eq!(cfg.dpi_count, Some(6));
        assert_eq!(cfg.debounce_ms, Some(8));
    }

    #[test]
    fn bad_scalar_pairs_report_issues() {
        let mut raw = DUMP.to_vec();
        raw[OFF_DPI_COUNT + 1] = 0; // dpi count pair broken
        raw[OFF_LOD + 1] = 0; // LOD pair broken
        raw[OFF_DEBOUNCE + 1] = 0; // debounce pair broken
        raw[OFF_MOTION_SYNC + 1] = 0; // motion sync pair broken
        raw[OFF_SLEEP + 1] = 0; // sleep pair broken
        raw[OFF_ANGLE_SNAP + 1] = 0;
        raw[OFF_RIPPLE + 1] = 0;
        raw[OFF_LED_OFF_MOVING + 1] = 0;
        let cfg = MouseConfig::parse(&raw).unwrap();
        assert_eq!(cfg.dpi_count, None);
        assert_eq!(cfg.lod_mm, None);
        assert_eq!(cfg.debounce_ms, None);
        assert_eq!(cfg.motion_sync, None);
        assert_eq!(cfg.sleep_seconds, None);
        assert_eq!(cfg.angle_snap, None);
        assert_eq!(cfg.ripple_control, None);
        assert_eq!(cfg.led_off_on_moving, None);
        for field in [
            "dpi_count",
            "lod_mm",
            "debounce_ms",
            "motion_sync",
            "sleep_seconds",
            "angle_snap",
            "ripple_control",
            "led_off_on_moving",
        ] {
            assert!(
                cfg.issues.iter().any(|i| i.field == field),
                "missing issue for {field}: {:?}",
                cfg.issues
            );
        }
    }

    #[test]
    fn bad_dpi_stage_checksum_sets_value_none_but_preserves_raw() {
        let mut raw = DUMP.to_vec();
        raw[OFF_DPI_STAGES + 3] ^= 0xFF; // stage 0 checksum
        let cfg = MouseConfig::parse(&raw).unwrap();
        let stage = &cfg.dpi_stages[0];
        assert!(!stage.checksum_ok);
        assert_eq!(stage.x_dpi, None);
        assert_eq!(stage.y_dpi, None);
        assert_eq!(stage.raw, [0x07, 0x07, 0x00, 0x47 ^ 0xFF]);
        assert!(cfg.issues.iter().any(|i| i.field == "dpi_stage[0]"));
        // Other stages still decode.
        assert_eq!(cfg.dpi_stages[1].x_dpi, Some(800));
    }

    #[test]
    fn multiplier_bits_are_decoded_as_x100_and_reserved_bits_are_reported() {
        // X multiplier bit (bit 0) set on stage 1: X becomes ×100 = 1600, Y stays 800.
        let mut raw = DUMP.to_vec();
        let off = OFF_DPI_STAGES + 4; // stage 1: 0f 0f 00 37
        raw[off + 2] = 0x01;
        raw[off + 3] = DpiCodec::stage_checksum(raw[off], raw[off + 1], raw[off + 2]);
        let cfg = MouseConfig::parse(&raw).unwrap();
        let stage = &cfg.dpi_stages[1];
        assert!(stage.checksum_ok);
        assert!(!stage.unverified_flags);
        assert!(stage.is_editable());
        assert_eq!(stage.x_dpi, Some(1600));
        assert_eq!(stage.y_dpi, Some(800));
        assert!(!cfg.issues.iter().any(|i| i.field == "dpi_stage[1]"));

        // Reserved bit 0x22 set: reported, value unaffected, still editable
        // (edit_stage preserves the reserved bits).
        let mut raw = DUMP.to_vec();
        raw[off + 2] = 0x22;
        raw[off + 3] = DpiCodec::stage_checksum(raw[off], raw[off + 1], raw[off + 2]);
        let cfg = MouseConfig::parse(&raw).unwrap();
        let stage = &cfg.dpi_stages[1];
        assert!(stage.checksum_ok);
        assert!(stage.unverified_flags);
        assert!(stage.is_editable());
        assert_eq!((stage.x_dpi, stage.y_dpi), (Some(800), Some(800)));
        assert!(cfg.issues.iter().any(|i| i.field == "dpi_stage[1]"));
    }

    #[test]
    fn bad_color_and_key_checksums_are_reported() {
        let mut raw = DUMP.to_vec();
        raw[OFF_COLORS + 3] ^= 0xFF;
        raw[OFF_KEYS + 3] ^= 0xFF;
        let cfg = MouseConfig::parse(&raw).unwrap();
        assert!(!cfg.colors[0].checksum_ok);
        assert!(!cfg.key_slots[0].checksum_ok);
        assert!(cfg.colors[1].checksum_ok);
        assert!(cfg.key_slots[1].checksum_ok);
        assert!(cfg.issues.iter().any(|i| i.field == "color[0]"));
        assert!(cfg.issues.iter().any(|i| i.field == "key_slot[0]"));
    }

    #[test]
    fn polling_mapping() {
        assert_eq!(polling_code_to_hz(1), Some(1000));
        assert_eq!(polling_code_to_hz(2), Some(500));
        assert_eq!(polling_code_to_hz(4), Some(250));
        assert_eq!(polling_code_to_hz(8), Some(125));
        assert_eq!(polling_code_to_hz(0x10), Some(2000));
        assert_eq!(polling_code_to_hz(3), None);
        assert_eq!(polling_hz_to_code(125), Some(8));
        assert_eq!(polling_hz_to_code(250), Some(4));
        assert_eq!(polling_hz_to_code(500), Some(2));
        assert_eq!(polling_hz_to_code(1000), Some(1));
        assert_eq!(polling_hz_to_code(2000), None);
        assert_eq!(pair_from_value(0x04), [0x04, 0x51]);
        assert_eq!(pair_from_value(0x00), [0x00, 0x55]);
        assert_eq!(pair_from_value(0xFF), [0xFF, 0x56]);
        assert_eq!(pair_value([0x04, 0x51]), Some(0x04));
        assert_eq!(pair_value([0x04, 0x52]), None);
    }

    #[test]
    fn draft_from_config_round_trips_every_editable_field() {
        let cfg = sample();
        let draft = ConfigDraft::from_config(&cfg);
        assert!(draft.validate().is_empty(), "{:?}", draft.validate());
        assert_eq!(draft.polling_rate_hz, Some(250));
        assert_eq!(draft.dpi_count, Some(6));
        assert_eq!(draft.active_dpi_index, Some(3));
        assert_eq!(draft.lod_mm, Some(1));
        assert_eq!(draft.dpi_stages.len(), 8);
        assert_eq!(draft.dpi_stages[0], DpiStageDraft::linked(400));
        assert_eq!(draft.dpi_stages[7], DpiStageDraft::linked(19000));
        assert_eq!(
            draft.dpi_colors,
            vec![
                [0xFF, 0x00, 0x00],
                [0x00, 0x00, 0xFF],
                [0x00, 0xFF, 0x00],
                [0xFF, 0xFF, 0x00],
                [0x00, 0xFF, 0xFF],
                [0xFF, 0x00, 0xFF],
                [0x00, 0xFF, 0xFF],
                [0xFF, 0xFF, 0xFF],
            ]
        );
        assert_eq!(draft.debounce_ms, Some(8));
        assert_eq!(draft.motion_sync, Some(true));
        assert_eq!(draft.sleep_seconds, Some(30));
        assert_eq!(draft.angle_snap, Some(false));
        assert_eq!(draft.ripple_control, Some(false));
        assert_eq!(draft.led_off_on_moving, Some(true));
        assert!(!draft.is_empty());
        assert!(ConfigDraft::default().is_empty());
        assert!(ConfigDraft::default().validate().is_empty());
    }

    #[test]
    fn draft_validation_accepts_boundaries() {
        let valid = ConfigDraft {
            polling_rate_hz: Some(125),
            dpi_count: Some(8),
            active_dpi_index: Some(7),
            lod_mm: Some(2),
            dpi_stages: vec![DpiStageDraft::linked(50); 8],
            dpi_colors: vec![[0, 0, 0]; 8],
            debounce_ms: Some(16),
            motion_sync: Some(false),
            sleep_seconds: Some(2550),
            angle_snap: Some(true),
            ripple_control: Some(true),
            led_off_on_moving: Some(false),
            main_led: None,
            key_edits: Vec::new(),
        };
        assert!(valid.validate().is_empty(), "{:?}", valid.validate());
        let mut min = valid.clone();
        min.dpi_stages[0] = DpiStageDraft::linked(26000);
        min.dpi_stages[1] = DpiStageDraft::linked(12850);
        min.dpi_colors[0] = [0xFF, 0xFF, 0xFF];
        min.dpi_colors[7] = [1, 2, 3];
        min.debounce_ms = Some(1);
        min.sleep_seconds = Some(0);
        assert!(min.validate().is_empty(), "{:?}", min.validate());
    }

    #[test]
    fn draft_validation_rejects_bad_values() {
        let mut d = ConfigDraft { polling_rate_hz: Some(2000), ..ConfigDraft::default() };
        assert!(d.validate().iter().any(|i| i.field == "polling_rate_hz"));
        d.polling_rate_hz = Some(100);
        assert!(d.validate().iter().any(|i| i.field == "polling_rate_hz"));
        d.polling_rate_hz = Some(1000);
        assert!(d.validate().is_empty());

        let mut d = ConfigDraft { dpi_count: Some(0), active_dpi_index: Some(0), ..ConfigDraft::default() };
        assert!(d.validate().iter().any(|i| i.field == "dpi_count"));
        d.dpi_count = Some(9);
        assert!(d.validate().iter().any(|i| i.field == "dpi_count"));
        d.dpi_count = Some(6);
        d.active_dpi_index = Some(6);
        assert!(d.validate().iter().any(|i| i.field == "active_dpi_index"));
        d.active_dpi_index = Some(5);
        assert!(d.validate().is_empty());
        d.active_dpi_index = Some(8);
        assert!(d.validate().iter().any(|i| i.field == "active_dpi_index"));

        let mut d = ConfigDraft { lod_mm: Some(3), ..ConfigDraft::default() };
        assert!(d.validate().iter().any(|i| i.field == "lod_mm"));
        d.lod_mm = Some(0);
        assert!(d.validate().iter().any(|i| i.field == "lod_mm"));
        d.lod_mm = Some(2);
        assert!(d.validate().is_empty());

        let mut d = ConfigDraft { debounce_ms: Some(0), ..ConfigDraft::default() };
        assert!(d.validate().iter().any(|i| i.field == "debounce_ms"));
        d.debounce_ms = Some(17);
        assert!(d.validate().iter().any(|i| i.field == "debounce_ms"));
        d.debounce_ms = Some(16);
        assert!(d.validate().is_empty());

        let mut d = ConfigDraft { sleep_seconds: Some(15), ..ConfigDraft::default() };
        assert!(d.validate().iter().any(|i| i.field == "sleep_seconds"));
        d.sleep_seconds = Some(2560);
        assert!(d.validate().iter().any(|i| i.field == "sleep_seconds"));
        d.sleep_seconds = Some(2550);
        assert!(d.validate().is_empty());
    }

    #[test]
    fn draft_validation_checks_dpi_colors_length() {
        // Empty means "no colour edits" and is valid.
        assert!(ConfigDraft::default().validate().is_empty());
        // Any 8 RGB triplets are valid (all channels are u8).
        let draft = ConfigDraft { dpi_colors: vec![[0, 0, 0]; 8], ..ConfigDraft::default() };
        assert!(draft.validate().is_empty());
        let draft = ConfigDraft {
            dpi_colors: vec![[0, 0, 0], [255, 0, 128], [1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12], [13, 14, 15], [255, 255, 255]],
            ..ConfigDraft::default()
        };
        assert!(draft.validate().is_empty());
        // Wrong (non-zero, non-8) lengths are rejected.
        for len in [1usize, 3, 7, 9, 16] {
            let draft = ConfigDraft { dpi_colors: vec![[1, 2, 3]; len], ..ConfigDraft::default() };
            let issues = draft.validate();
            assert!(
                issues.iter().any(|i| i.field == "dpi_colors"),
                "expected dpi_colors issue for len {len}, got {issues:?}"
            );
        }
        // A draft that only changes colours is not empty.
        let draft = ConfigDraft { dpi_colors: vec![[1, 2, 3]; 8], ..ConfigDraft::default() };
        assert!(!draft.is_empty());
    }

    #[test]
    fn draft_validation_rejects_bad_dpi_stages() {
        let bad_values = [0u16, 49, 51, 12849, 26050, 26100, 30000];
        for bad in bad_values {
            let draft = ConfigDraft {
                dpi_stages: vec![DpiStageDraft::linked(bad); 8],
                ..ConfigDraft::default()
            };
            let issues = draft.validate();
            assert!(
                issues.iter().any(|i| i.field.starts_with("dpi_stages[0]")),
                "expected issue for {bad}, got {issues:?}"
            );
        }
        let wrong_len = ConfigDraft {
            dpi_stages: vec![DpiStageDraft::linked(400); 3],
            ..ConfigDraft::default()
        };
        assert!(wrong_len.validate().iter().any(|i| i.field == "dpi_stages"));
        // Empty stage vector means "no DPI edits" and is valid.
        let empty = ConfigDraft { dpi_stages: Vec::new(), ..ConfigDraft::default() };
        assert!(empty.validate().is_empty());
        // Y-only invalid value is reported too.
        let draft = ConfigDraft {
            dpi_stages: vec![DpiStageDraft { x_dpi: None, y_dpi: Some(26050) }; 8],
            ..ConfigDraft::default()
        };
        assert!(draft.validate().iter().any(|i| i.field == "dpi_stages[0].y_dpi"));
    }

    #[test]
    fn serialises_with_hex_bytes_and_reads_back() {
        let cfg = sample();
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("\"raw\":\"0451064f0352"));
        let back: MouseConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cfg);
        // Hex strings and byte arrays are both accepted for raw fields.
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["raw"] = serde_json::json!(DUMP);
        let back: MouseConfig = serde_json::from_value(value).unwrap();
        assert_eq!(back, cfg);
        // Draft round trip
        let draft = ConfigDraft::from_config(&cfg);
        let text = serde_json::to_string(&draft).unwrap();
        let back: ConfigDraft = serde_json::from_str(&text).unwrap();
        assert_eq!(back, draft);
        // Partial JSON draft works thanks to #[serde(default)].
        let partial: ConfigDraft = serde_json::from_str(r#"{"polling_rate_hz":1000}"#).unwrap();
        assert_eq!(partial.polling_rate_hz, Some(1000));
        assert!(partial.dpi_stages.is_empty());
        assert_eq!(partial.debounce_ms, None);
    }

    #[test]
    fn hex_helpers() {
        assert_eq!(hex_encode(&[0x00, 0x0F, 0xA5, 0xFF]), "000fa5ff");
        assert_eq!(hex_decode("000fA5ff").unwrap(), vec![0x00, 0x0F, 0xA5, 0xFF]);
        assert_eq!(hex_decode("04 51 06 4F").unwrap(), vec![0x04, 0x51, 0x06, 0x4F]);
        assert!(hex_decode("0").is_err());
        assert!(hex_decode("zz").is_err());
    }

    #[test]
    fn main_led_tables_and_levels_match_the_original_decoder() {
        // Raw bytes recovered from OemDrv.exe FUN_00410050 lookup tables:
        // mode 0 uses different speed/brightness tables than modes 1/2/3/5/7.
        assert_eq!(MAIN_LED_SPEED_FLOW, [10, 9, 8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(
            MAIN_LED_BRIGHTNESS_FLOW,
            [72, 92, 112, 132, 152, 172, 192, 212, 232, 252]
        );
        assert_eq!(
            MAIN_LED_SPEED_OTHER,
            [255, 230, 210, 190, 170, 150, 130, 110, 70, 40]
        );
        assert_eq!(
            MAIN_LED_BRIGHTNESS_OTHER,
            [45, 50, 75, 100, 125, 150, 175, 200, 225, 255]
        );
        // The original device block 00 00 00 00 05 70 e0: mode 0 speed raw 5
        // is UI level 6 and brightness raw 0x70 (112) is UI level 3.
        assert_eq!(main_led_speed_level(0, 5), Some(6));
        assert_eq!(main_led_brightness_level(0, 0x70), Some(3));
        assert_eq!(main_led_speed_raw(0, 6), 5);
        assert_eq!(main_led_brightness_raw(0, 3), 0x70);
        // Other modes share their own tables; 常亮/关闭 have no speed UI.
        assert_eq!(main_led_brightness_level(2, 75), Some(3));
        assert_eq!(main_led_brightness_raw(2, 3), 75);
        assert_eq!(main_led_speed_level(2, 150), None);
        assert_eq!(main_led_speed_level(4, 0), None);
        assert_eq!(main_led_brightness_level(4, 0), None);
        assert_eq!(main_led_speed_level(0, 0x70), None);
        assert!(!main_led_mode_known(6));
        assert!(
            main_led_mode_is_multi(0)
                && main_led_mode_is_multi(3)
                && main_led_mode_is_multi(7)
                && !main_led_mode_is_multi(2)
                && !main_led_mode_is_multi(5)
        );
        assert!(main_led_mode_has_speed(1) && !main_led_mode_has_speed(2));
    }

    #[test]
    fn main_led_draft_roundtrips_fixture_and_validates_safely() {
        let cfg = sample();
        let led = MainLedDraft::from_config(&cfg).expect("fixture main LED must be canonical");
        assert_eq!(led.mode, 0);
        assert_eq!(led.color, [0, 0, 0]);
        assert_eq!(led.speed, 5);
        assert_eq!(led.brightness, 0x70);
        assert_eq!(&led.to_eeprom_bytes()[..], &cfg.lighting_raw[..7]);
        assert!(led.validation_issues("main_led").is_empty());
        assert_eq!(ConfigDraft::from_config(&cfg).main_led, Some(led));

        // 关闭 canonical block.
        let off = MainLedDraft { mode: 4, color: [0, 0, 0], speed: 0, brightness: 0 };
        assert_eq!(off.to_eeprom_bytes(), [4, 0, 0, 0, 0, 0, 0x51]);
        assert!(off.validation_issues("main_led").is_empty());

        // 常亮 red; 0 speed is allowed because speed is unused in this mode.
        let steady = MainLedDraft { mode: 2, color: [255, 0, 0], speed: 0, brightness: 255 };
        assert!(steady.validation_issues("main_led").is_empty());
        assert_eq!(
            steady.to_eeprom_bytes()[6],
            0x55u8.wrapping_sub(2).wrapping_sub(255).wrapping_sub(255)
        );

        // 跑马 is a single-colour marquee: RGB is the light colour, NOT
        // 0,0,0 (v0.2.0 wrongly zeroed it, so the marquee looked off).
        let marquee = MainLedDraft { mode: 5, color: [255, 0, 0], speed: 150, brightness: 75 };
        assert!(marquee.validation_issues("main_led").is_empty());
        assert_eq!(
            marquee.to_eeprom_bytes(),
            [5, 255, 0, 0, 150, 75, 0x70]
        );
        assert!(!MainLedDraft { mode: 5, color: [0, 0, 0], speed: 150, brightness: 75 }
            .validation_issues("main_led")
            .is_empty());
        assert!(!MainLedDraft { mode: 1, color: [0, 0, 0], speed: 150, brightness: 75 }
            .validation_issues("main_led")
            .is_empty());

        // Unknown mode, arbitrary brightness/speed, non-zero RGB on multi
        // effects, and non-zero fields on 关闭 are all rejected.
        assert!(!MainLedDraft { mode: 6, color: [0, 0, 0], speed: 5, brightness: 0x70 }
            .validation_issues("main_led")
            .is_empty());
        assert!(!MainLedDraft { mode: 0, color: [0, 0, 0], speed: 5, brightness: 113 }
            .validation_issues("main_led")
            .is_empty());
        assert!(!MainLedDraft { mode: 0, color: [0, 0, 0], speed: 11, brightness: 0x70 }
            .validation_issues("main_led")
            .is_empty());
        assert!(!MainLedDraft { mode: 0, color: [255, 0, 0], speed: 5, brightness: 0x70 }
            .validation_issues("main_led")
            .is_empty());
        assert!(!MainLedDraft { mode: 4, color: [0, 0, 0], speed: 0, brightness: 1 }
            .validation_issues("main_led")
            .is_empty());
        assert!(!MainLedDraft { mode: 2, color: [255, 0, 0], speed: 5, brightness: 75 }
            .validation_issues("main_led")
            .is_empty());

        // An invalid 0xA6 checksum keeps the block untouched for unrelated
        // drafts; editing a main-LED field rebuilds a correct block.
        let mut bad = cfg.clone();
        bad.lighting_raw[6] ^= 0xFF;
        bad.raw[0xA6] ^= 0xFF;
        assert!(MainLedDraft::from_config(&bad).is_none());
        let rebuilt = MainLedDraft { mode: 0, color: [0, 0, 0], speed: 5, brightness: 112 };
        assert_eq!(&rebuilt.to_eeprom_bytes()[..], &cfg.lighting_raw[..7]);
    }

    #[test]
    fn verified_key_actions_match_original_keyinfo_encoder() {
        // keyinfo_to_hardware_code (FUN_004103e0) mappings, low 24 bits.
        let expected: &[([u8; 3], &str)] = &[
            ([0x00, 0x00, 0x00], "未分配"),
            ([0x01, 0x01, 0x00], "鼠标左键"),
            ([0x01, 0x02, 0x00], "鼠标右键"),
            ([0x01, 0x04, 0x00], "鼠标中键"),
            ([0x01, 0x10, 0x00], "鼠标前进"),
            ([0x01, 0x08, 0x00], "鼠标后退"),
            ([0x02, 0x02, 0x00], "DPI +"),
            ([0x02, 0x03, 0x00], "DPI -"),
            ([0x02, 0x01, 0x00], "DPI Loop"),
            ([0x04, 0x0A, 0x03], "火力键"),
            ([0x08, 0x00, 0x00], "RGB 开关"),
            ([0x07, 0x00, 0x00], "灯效切换"),
        ];
        assert_eq!(KEY_ACTIONS.len(), expected.len());
        for (code, name) in expected {
            let info = key_action_for_code(*code).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(info.name, *name);
            let rec = key_record_from_code(*code);
            assert!(key_checksum_ok(rec), "bad checksum for {name}");
            assert_eq!(&rec[..3], code);
        }
        // Media/keyboard code 0x05 is deliberately not directly writable.
        assert!(key_action_for_code([0x05, 0x00, 0x00]).is_none());
        // The four-button forward/back order is the original keyinfo order:
        // 0x14 -> EEPROM 01 10 00, 0x15 -> EEPROM 01 08 00.
        assert_eq!(key_action_for_code([0x01, 0x10, 0x00]).unwrap().name, "鼠标前进");
        assert_eq!(key_action_for_code([0x01, 0x08, 0x00]).unwrap().name, "鼠标后退");
    }

    #[test]
    fn key_edit_validation_rejects_wrong_index_and_unknown_actions() {
        let valid = ConfigDraft {
            key_edits: vec![
                KeyEditDraft { index: 2, code: [0x02, 0x02, 0x00] },
                KeyEditDraft { index: 4, code: [0x04, 0x0A, 0x03] },
            ],
            ..ConfigDraft::default()
        };
        assert!(valid.validate().is_empty(), "{:?}", valid.validate());
        let bad_index = ConfigDraft {
            key_edits: vec![KeyEditDraft { index: 6, code: [0x02, 0x02, 0x00] }],
            ..ConfigDraft::default()
        };
        assert!(bad_index.validate().iter().any(|i| i.field.contains("index")));
        let media = ConfigDraft {
            key_edits: vec![KeyEditDraft { index: 2, code: [0x05, 0x00, 0x00] }],
            ..ConfigDraft::default()
        };
        assert!(!media.validate().is_empty());
        let duplicate = ConfigDraft {
            key_edits: vec![
                KeyEditDraft { index: 2, code: [0x01, 0x01, 0x00] },
                KeyEditDraft { index: 2, code: [0x01, 0x02, 0x00] },
            ],
            ..ConfigDraft::default()
        };
        assert!(duplicate.validate().iter().any(|i| i.message.contains("重复")));
    }
}
