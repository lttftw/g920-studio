//! View-side data model. Kept separate from the hardware layer so the UI can
//! render demo/preview data without touching the mouse.

use gpui::{Hsla, rgb};
use serde::{Deserialize, Serialize};

use g920_studio::core::{
    main_led_brightness_level, main_led_brightness_raw, main_led_mode_known, main_led_speed_level,
    main_led_speed_raw, MainLedDraft, MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL,
    MAIN_LED_DEFAULT_SINGLE_COLOR, MAIN_LED_DEFAULT_SPEED_LEVEL, WRITABLE_KEY_COUNT,
};

pub const SENSOR_NAME: &str = "PMW3395";
pub const MAX_DPI: u16 = 26000;
pub const DPI_SLOTS: usize = 8;
pub const KEY_SLOTS: usize = 16;

pub fn color_hsla(rgb8: [u8; 3]) -> Hsla {
    rgb(((rgb8[0] as u32) << 16) | ((rgb8[1] as u32) << 8) | rgb8[2] as u32).into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Performance,
    Buttons,
    Lighting,
    Device,
}

impl Page {
    pub const ALL: [Page; 5] = [
        Page::Overview,
        Page::Performance,
        Page::Buttons,
        Page::Lighting,
        Page::Device,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Overview => "总览",
            Page::Performance => "性能调校",
            Page::Buttons => "按键映射",
            Page::Lighting => "灯光",
            Page::Device => "设备与备份",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Page::Overview => "layout-dashboard",
            Page::Performance => "sliders-horizontal",
            Page::Buttons => "mouse-pointer-click",
            Page::Lighting => "sparkles",
            Page::Device => "hard-drive",
        }
    }

}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DpiView {
    pub x: u16,
    pub y: u16,
    pub color: [u8; 3],
    pub raw_flags: u8,
}

impl DpiView {
    pub fn linked(dpi: u16, color: [u8; 3]) -> Self {
        Self {
            x: dpi,
            y: dpi,
            color,
            raw_flags: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MainLedView {
    pub mode: u8,
    pub speed: u8,
    pub brightness: u8,
    pub color: [u8; 3],
}

impl MainLedView {
    /// 1-based brightness level (1..=10), if the raw byte is in the
    /// firmware's table for this mode.
    pub fn brightness_level(&self) -> Option<u8> {
        main_led_brightness_level(self.mode, self.brightness)
    }

    /// 1-based speed level (1..=10); `None` for 常亮/关闭 or invalid raw.
    pub fn speed_level(&self) -> Option<u8> {
        main_led_speed_level(self.mode, self.speed)
    }

    /// Switch to another verified mode while keeping the same UI levels
    /// where possible, mapping them onto the destination mode's raw table.
    ///
    /// - switching from off/defaults to an on mode gets the original
    ///   firmware defaults (流光: speed level 6/raw 5, brightness level
    ///   3/raw 0x70; other modes use the same level index on their tables);
    /// - 关闭 writes zeros for RGB/speed/brightness (matching firmware);
    /// - multi-colour modes (流光/霓虹/混彩呼吸) keep raw RGB at 0,0,0;
    ///   single-colour modes (常亮/呼吸/跑马) keep a non-zero colour or fall
    ///   back to white;
    /// - clicking the already-selected canonical mode is a no-op.
    pub fn with_mode(&self, raw_mode: u8) -> Option<Self> {
        if !main_led_mode_known(raw_mode) {
            return None;
        }
        let current = MainLedDraft {
            mode: self.mode,
            color: self.color,
            speed: self.speed,
            brightness: self.brightness,
        };
        if raw_mode == self.mode && current.validation_issues("main_led").is_empty() {
            return Some(self.clone());
        }
        let new_state = main_led_mode(raw_mode).state;
        if new_state == MainLedState::Off {
            return Some(MainLedView {
                mode: raw_mode,
                speed: 0,
                brightness: 0,
                color: [0, 0, 0],
            });
        }
        if new_state == MainLedState::Unknown {
            return None;
        }
        let brightness_level = self
            .brightness_level()
            .unwrap_or(MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL);
        let speed_level = self
            .speed_level()
            .unwrap_or(MAIN_LED_DEFAULT_SPEED_LEVEL);
        let brightness = main_led_brightness_raw(raw_mode, brightness_level);
        let speed = main_led_speed_raw(raw_mode, speed_level);
        let color = if new_state == MainLedState::OnSingle {
            if self.color != [0, 0, 0] {
                self.color
            } else {
                MAIN_LED_DEFAULT_SINGLE_COLOR
            }
        } else {
            [0, 0, 0]
        };
        Some(MainLedView {
            mode: raw_mode,
            speed,
            brightness,
            color,
        })
    }
}

/// Semantics of the main LED block at EEPROM 0xA0..0xA6.
///
/// Raw mode → UI mode index (decoded from `FUN_00410050`, cross-checked with
/// the original UI's "灯光模式 = 流光" for raw 0):
///
/// | raw | UI index | label |
/// |-----|----------|-------|
/// | 4   | 0        | 关闭 |
/// | 2   | 1        | 常亮 |
/// | 1   | 2        | 呼吸 |
/// | 0   | 3        | 流光（RGB 多色） |
/// | 3   | 4        | 霓虹（RGB 多色） |
/// | 5   | 5        | 跑马（RGB 多色） |
/// | 7   | 6        | 混彩呼吸（RGB 多色） |
/// | 6   | —        | 未识别 |
///
/// In the multi-colour effects (流光/霓虹/混彩呼吸) the stored RGB bytes are
/// `0,0,0` even while the light is on; treating that colour as "black = off"
/// was the v0.1.1 lighting read bug. 跑马 (raw 5) is a **single-colour**
/// marquee: its stored RGB is the actual marquee colour, so writing 0,0,0
/// makes it look off (fixed in v0.2.1). Only mode 4 means off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainLedState {
    Off,
    OnSingle,
    OnMulti,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainLedMode {
    pub name: &'static str,
    pub state: MainLedState,
}

/// Decode the raw main-LED mode byte as the original program does.
pub fn main_led_mode(raw: u8) -> MainLedMode {
    match raw {
        4 => MainLedMode { name: "关闭", state: MainLedState::Off },
        2 => MainLedMode { name: "常亮", state: MainLedState::OnSingle },
        1 => MainLedMode { name: "呼吸", state: MainLedState::OnSingle },
        0 => MainLedMode { name: "流光", state: MainLedState::OnMulti },
        3 => MainLedMode { name: "霓虹", state: MainLedState::OnMulti },
        5 => MainLedMode { name: "跑马", state: MainLedState::OnSingle },
        7 => MainLedMode { name: "混彩呼吸", state: MainLedState::OnMulti },
        _ => MainLedMode { name: "未知模式", state: MainLedState::Unknown },
    }
}

/// The main-LED block is 7 bytes at 0xA0..0xA6; byte 0xA6 is
/// `0x55 - sum(bytes 0..6)`. Byte 0xA7 is a neighbouring (other/retained) byte,
/// not part of the main RGB checksum.
pub fn main_led_checksum_ok(eeprom: &[u8]) -> bool {
    if eeprom.len() < 0x00A7 {
        return false;
    }
    eeprom[0x00A0..0x00A7]
        .iter()
        .fold(0u8, |acc, b| acc.wrapping_add(*b))
        == 0x55
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConfigView {
    pub polling_rate_hz: u16,
    pub dpi_count: u8,
    pub active_dpi: u8,
    pub lod: u8,
    pub dpi_stages: Vec<DpiView>,
    pub debounce_ms: u8,
    pub motion_sync: bool,
    pub sleep_seconds: u16,
    pub angle_snap: bool,
    pub ripple_control: bool,
    pub led_off_on_moving: bool,
    /// 16 hardware key records from EEPROM 0x60. Only the first 10 are
    /// user-remappable; the rest are preserved raw records.
    pub keys: Vec<[u8; 4]>,
    pub main_led: MainLedView,
    pub raw: Vec<u8>,
}

impl ConfigView {
    pub fn dpi_at_active(&self) -> u16 {
        self.dpi_stages
            .get(self.active_dpi as usize)
            .map(|s| s.x)
            .unwrap_or(0)
    }

    pub fn active_color(&self) -> [u8; 3] {
        self.dpi_stages
            .get(self.active_dpi as usize)
            .map(|s| s.color)
            .unwrap_or([255, 255, 255])
    }

    pub fn lod_label(&self) -> &'static str {
        match self.lod {
            1 => "1.0 mm",
            2 => "2.0 mm",
            _ => "未知",
        }
    }

    /// Count editable categories that differ from the baseline.
    pub fn changed_count(&self, baseline: &Self) -> usize {
        let mut changed = 0;
        if self.polling_rate_hz != baseline.polling_rate_hz {
            changed += 1;
        }
        if self.dpi_count != baseline.dpi_count {
            changed += 1;
        }
        if self.active_dpi != baseline.active_dpi {
            changed += 1;
        }
        if self.lod != baseline.lod {
            changed += 1;
        }
        if self.debounce_ms != baseline.debounce_ms {
            changed += 1;
        }
        if self.motion_sync != baseline.motion_sync {
            changed += 1;
        }
        if self.angle_snap != baseline.angle_snap {
            changed += 1;
        }
        if self.ripple_control != baseline.ripple_control {
            changed += 1;
        }
        if self.led_off_on_moving != baseline.led_off_on_moving {
            changed += 1;
        }
        if self.sleep_seconds != baseline.sleep_seconds {
            changed += 1;
        }
        if self.main_led != baseline.main_led {
            changed += 1;
        }
        for i in 0..WRITABLE_KEY_COUNT.min(self.keys.len()).min(baseline.keys.len()) {
            if self.keys[i] != baseline.keys[i] {
                changed += 1;
            }
        }
        for i in 0..DPI_SLOTS.min(self.dpi_stages.len()).min(baseline.dpi_stages.len()) {
            if self.dpi_stages[i] != baseline.dpi_stages[i] {
                changed += 1;
            }
        }
        changed
    }

    /// Offline preview built from the 190-byte dump captured on this exact
    /// device during the first investigation. Used only by `G920_DEMO=1`.
    pub fn demo() -> Self {
        let raw = include_bytes!("../assets/eeprom_demo.bin").to_vec();
        let mut keys = Vec::with_capacity(KEY_SLOTS);
        for i in 0..KEY_SLOTS {
            let base = 0x60 + i * 4;
            keys.push([raw[base], raw[base + 1], raw[base + 2], raw[base + 3]]);
        }
        let colors = [
            [255, 0, 0],
            [0, 0, 255],
            [0, 255, 0],
            [255, 255, 0],
            [0, 255, 255],
            [255, 0, 255],
            [0, 255, 255],
            [255, 255, 255],
        ];
        // Stage 8 (flags 0x44) decodes to 19000 DPI on PMW3395, not 6200:
        // hardware code 0x17B -> (0x17B + 1) * 50 = 19000.
        let dpi_values = [400, 800, 1600, 2400, 3200, 6400, 12000, 19000];
        let dpi_stages = dpi_values
            .into_iter()
            .enumerate()
            .map(|(i, dpi)| DpiView {
                x: dpi,
                y: dpi,
                color: colors[i],
                raw_flags: if i == 7 { 0x44 } else { 0 },
            })
            .collect();
        Self {
            polling_rate_hz: 250,
            dpi_count: 6,
            active_dpi: 3,
            lod: 1,
            dpi_stages,
            debounce_ms: 8,
            motion_sync: true,
            sleep_seconds: 30,
            angle_snap: false,
            ripple_control: false,
            led_off_on_moving: true,
            keys,
            main_led: MainLedView {
                mode: 0,
                speed: 5,
                brightness: 0x70,
                color: [0, 0, 0],
            },
            raw,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceView {
    pub online: bool,
    pub wired: bool,
    pub product: String,
    pub manufacturer: String,
    pub pid: u16,
    pub profile: u8,
    pub battery_percent: u8,
    pub charging: bool,
    pub connected: bool,
    pub command_path: String,
    pub notify_path: String,
}

impl DeviceView {
    pub fn demo() -> Self {
        Self {
            online: true,
            wired: false,
            product: "2.4G Wireless Receiver".into(),
            manufacturer: "Compx".into(),
            pid: 0xFA7C,
            profile: 0,
            battery_percent: 95,
            charging: false,
            connected: true,
            command_path: r"\\?\hid#vid_25a7&pid_fa7c&mi_01&col07#...".into(),
            notify_path: r"\\?\hid#vid_25a7&pid_fa7c&mi_01&col05#...".into(),
        }
    }

    pub fn disconnected() -> Self {
        Self {
            online: false,
            wired: false,
            product: "未检测到设备".into(),
            manufacturer: "—".into(),
            pid: 0,
            profile: 0,
            battery_percent: 0,
            charging: false,
            connected: false,
            command_path: String::new(),
            notify_path: String::new(),
        }
    }

    pub fn transport_label(&self) -> &'static str {
        if self.wired {
            "有线 USB"
        } else {
            "2.4G 无线"
        }
    }

    pub fn pid_label(&self) -> String {
        if self.pid == 0 {
            "—".into()
        } else {
            format!("{:04X}", self.pid)
        }
    }
}
