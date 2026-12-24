//! Application state and workflows.

use std::time::{Duration, Instant};

use chrono::Local;
use gpui::{Context, Window};
use gpui::AppContext as _;
use sha2::{Digest, Sha256};

use g920_studio::core::{
    key_record_from_code, main_led_brightness_level, main_led_brightness_raw,
    main_led_mode_has_speed, main_led_speed_level, main_led_speed_raw,
    MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL, MAIN_LED_DEFAULT_SPEED_LEVEL, WRITABLE_KEY_COUNT,
};

use crate::model::*;
use crate::ui::theme::{self, ThemeMode, DPI_PALETTE};

pub const POLLING_RATES: [u16; 4] = [125, 250, 500, 1000];
pub const LOD_OPTIONS: [u8; 2] = [1, 2];
pub const MIN_DPI: u16 = 50;
pub const MAX_EDIT_DPI: u16 = 26000;
pub const DPI_STEP: i32 = 50;
/// Selectable host-side status polling intervals, in seconds.
/// This is the G920 Studio refresh cadence, NOT the mouse's report rate.
pub const POLL_INTERVAL_OPTIONS: [u64; 7] = [1, 2, 5, 10, 20, 30, 60];
pub const DEFAULT_POLL_INTERVAL_SECS: u64 = 20;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
    Warning,
}

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Success,
    Error,
}

impl LogLevel {
    fn label(self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Success => "OK",
            LogLevel::Error => "ERROR",
        }
    }
}

#[derive(Clone)]
pub struct Activity {
    pub time: String,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Clone)]
pub struct BackupInfo {
    pub path: String,
    pub sha256: String,
    pub bytes: usize,
    pub created: String,
}

pub struct XstApp {
    pub page: Page,
    pub demo: bool,
    pub device: DeviceView,
    pub config: Option<ConfigView>,
    pub draft: Option<ConfigView>,
    pub loading: bool,
    pub applying: bool,
    pub error: Option<String>,
    pub toast: Option<Toast>,
    next_toast_id: u64,
    pub logs: Vec<Activity>,
    pub last_backup: Option<BackupInfo>,
    pub last_updated: String,
    /// Host-side status polling cadence (seconds). Persisted in settings.json.
    pub poll_interval_secs: u64,
    /// One-shot log guard for the "mouse asleep, keeping last config" notice.
    sleeping_notified: bool,
    /// Consecutive hard poll failures while the UI still shows the last state.
    /// One transient timeout must not flash the app offline.
    poll_failures: u8,
    monitor_started: bool,
    /// Selected physical key (0-based, K1..=K6) on the buttons page.
    pub selected_key: usize,
}

impl XstApp {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Apply the saved/env-selected theme before the first render.
        theme::set_mode(load_theme());
        let demo = std::env::var("G920_DEMO").ok().as_deref() == Some("1");
        let page = std::env::var("G920_START_PAGE")
            .ok()
            .and_then(|p| match p.to_ascii_lowercase().as_str() {
                "overview" => Some(Page::Overview),
                "performance" => Some(Page::Performance),
                "buttons" => Some(Page::Buttons),
                "lighting" => Some(Page::Lighting),
                "device" => Some(Page::Device),
                _ => None,
            })
            .unwrap_or(Page::Overview);

        let mut app = Self {
            page,
            demo,
            device: DeviceView::disconnected(),
            config: None,
            draft: None,
            loading: false,
            applying: false,
            error: None,
            toast: None,
            next_toast_id: 1,
            logs: Vec::new(),
            last_backup: None,
            last_updated: "—".into(),
            poll_interval_secs: load_poll_interval(),
            sleeping_notified: false,
            poll_failures: 0,
            monitor_started: false,
            selected_key: 0,
        };
        app.push_log(LogLevel::Info, "G920 Studio 已启动 · Rust + GPUI");
        if demo {
            app.device = DeviceView::demo();
            app.config = Some(ConfigView::demo());
            app.draft = app.config.clone();
            app.last_updated = Local::now().format("%H:%M:%S").to_string();
            app.push_log(LogLevel::Info, "演示模式：使用已保存的 EEPROM 快照，不访问硬件");
        } else {
            app.refresh(cx);
            app.start_monitor(cx);
        }
        app
    }

    fn start_monitor(&mut self, cx: &mut Context<Self>) {
        if self.monitor_started || self.demo {
            return;
        }
        self.monitor_started = true;
        cx.spawn(async move |this, cx| {
            // Wake once a second so a changed poll interval takes effect
            // promptly, but only talk to the device when the configured
            // cadence is actually due.
            let mut last_poll = Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(1))
                    .await;
                let (online, interval, should_poll) = this
                    .update(cx, |this, _| {
                        (
                            this.device.online,
                            this.poll_interval_secs.clamp(1, 60),
                            !this.loading && !this.applying && !this.demo,
                        )
                    })
                    .unwrap_or((false, DEFAULT_POLL_INTERVAL_SECS, false));
                // Online: the user's configured host poll interval.
                // Offline: retry quickly (at most 4 s) so plugging/unplugging
                // or waking the mouse recovers fast. A data cable makes the
                // mouse enumerate as wired FA7B while the 2.4G receiver
                // (FA7C) stays listed; core open() probes both and picks the
                // responsive link.
                let wait_secs = if online { interval } else { interval.min(4) };
                if last_poll.elapsed() < Duration::from_secs(wait_secs) {
                    continue;
                }
                if !should_poll {
                    continue;
                }
                last_poll = Instant::now();
                // Fetch a FULL read-only snapshot every tick: link, battery,
                // profile AND the 190-byte config/EEPROM. v0.1.3 polled only
                // battery/profile while online, so on-device lighting-effect
                // changes (0xA0..) or DPI changes were invisible until a
                // manual refresh. Reading the full snapshot here makes the
                // UI follow the mouse automatically. Still read-only: only
                // 0x03/0x04/0x08/0x0E, never 0x07.
                let result = cx
                    .background_spawn(async move { crate::bridge::poll() })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    let was_online = this.device.online;
                    match result {
                        Ok(crate::bridge::PollOutcome::Snapshot(snapshot))
                            if snapshot.device.online =>
                        {
                            this.sleeping_notified = false;
                            let had_failures = this.poll_failures > 0;
                            this.poll_failures = 0;
                            let has_unsaved = this.changes() > 0;
                            let transport = snapshot.device.transport_label();
                            let battery = snapshot.device.battery_percent;
                            let raw_changed = this
                                .config
                                .as_ref()
                                .map(|old| old.raw != snapshot.config.raw)
                                .unwrap_or(true);

                            if has_unsaved {
                                // Safety: never replace config/draft while the
                                // user has unapplied edits. Refresh only the
                                // device/link view; note that config sync is
                                // paused (so external config changes cannot
                                // silently invalidate the user's draft).
                                this.device = snapshot.device;
                                this.error = None;
                                this.last_updated = Local::now().format("%H:%M:%S").to_string();
                                if !was_online {
                                    this.push_log(
                                        LogLevel::Success,
                                        format!(
                                            "设备已重新连接（{transport}）· 有未应用更改，配置同步保持暂停"
                                        ),
                                    );
                                    this.toast(
                                        ToastKind::Success,
                                        "设备已重新连接",
                                        "有未应用更改：自动轮询只更新电量/连接，不覆盖草稿；应用或放弃后恢复配置同步",
                                        cx,
                                    );
                                } else if raw_changed {
                                    this.push_log(
                                        LogLevel::Info,
                                        "检测到设备配置变化；因有未应用更改，配置同步暂停（不覆盖草稿）",
                                    );
                                } else if had_failures {
                                    this.push_log(
                                        LogLevel::Success,
                                        "设备响应已恢复，自动轮询继续（配置同步保持暂停）",
                                    );
                                }
                                cx.notify();
                                return;
                            }

                            let reconnect = !was_online;
                            if reconnect || raw_changed {
                                for warning in snapshot.warnings {
                                    this.push_log(LogLevel::Info, warning);
                                }
                            }
                            this.device = snapshot.device;
                            this.config = Some(snapshot.config.clone());
                            this.draft = Some(snapshot.config);
                            this.error = None;
                            this.last_updated = Local::now().format("%H:%M:%S").to_string();
                            if reconnect {
                                this.push_log(
                                    LogLevel::Success,
                                    format!(
                                        "设备已重新连接（{transport}）· 电量 {battery}% · 配置已刷新"
                                    ),
                                );
                                this.toast(
                                    ToastKind::Success,
                                    "设备已重新连接",
                                    format!("已切换到当前可用的连接（{transport}）并刷新配置"),
                                    cx,
                                );
                            } else if raw_changed {
                                this.push_log(
                                    LogLevel::Info,
                                    "检测到设备配置变化，已自动刷新（灯光/按键/DPI 等只读项）",
                                );
                            } else if had_failures && was_online {
                                this.push_log(
                                    LogLevel::Success,
                                    "设备响应已恢复，自动轮询继续",
                                );
                            }
                            cx.notify();
                        }
                        Ok(crate::bridge::PollOutcome::Snapshot(snapshot)) => {
                            this.sleeping_notified = false;
                            this.poll_failures = 0;
                            // Receiver present but the mouse itself is off or
                            // still waking up: stay in the offline view. Keep
                            // config/draft so unsaved edits are not lost.
                            this.device = snapshot.device;
                            let message =
                                "检测到 G920PRO 接收器，但鼠标未连接。请唤醒鼠标或重新插拔数据线/接收器。";
                            if this.error.as_deref() != Some(message) {
                                this.error = Some(message.to_string());
                                this.push_log(LogLevel::Info, message);
                            }
                            cx.notify();
                        }
                        Ok(crate::bridge::PollOutcome::Sleeping {
                            battery_percent,
                            charging,
                            profile,
                        }) => {
                            // Asleep: battery/profile still answer, EEPROM does
                            // not. Keep the last known config (and an existing
                            // online view) instead of flashing "disconnected";
                            // the next wake-up poll refreshes lighting/DPI/keys.
                            this.poll_failures = 0;
                            this.device.battery_percent = battery_percent;
                            this.device.charging = charging;
                            this.device.profile = profile;
                            if this.config.is_some() {
                                this.device.online = true;
                                this.error = None;
                                if !this.sleeping_notified {
                                    this.sleeping_notified = true;
                                    this.push_log(
                                        LogLevel::Info,
                                        "鼠标进入休眠，保留上次配置；移动唤醒后会自动刷新（灯光/DPI/按键等）",
                                    );
                                }
                            } else {
                                this.device.online = false;
                                let message =
                                    "鼠标处于休眠/未连接状态；移动鼠标唤醒后将自动读取配置。";
                                if this.error.as_deref() != Some(message) {
                                    this.error = Some(message.to_string());
                                    this.push_log(LogLevel::Info, message);
                                }
                            }
                            cx.notify();
                        }
                        Err(message) => {
                            this.sleeping_notified = false;
                            this.poll_failures = this.poll_failures.saturating_add(1);
                            let failures = this.poll_failures;
                            if this.device.online {
                                if failures >= 2 {
                                    // Two consecutive hard failures (each already
                                    // retried once by bridge::poll) = real outage.
                                    // Only now do we flash the offline view.
                                    this.device.online = false;
                                    this.error = Some(message.clone());
                                    this.push_log(
                                        LogLevel::Error,
                                        format!(
                                            "设备连续 {failures} 次无响应：{message}；将在几秒后自动重连"
                                        ),
                                    );
                                } else {
                                    // First hard timeout: keep the last known
                                    // state and retry on the next poll. Do not
                                    // flash "disconnected" for a single glitch.
                                    this.push_log(
                                        LogLevel::Info,
                                        format!(
                                            "设备响应超时（第 {failures} 次），保留上次状态并重试…"
                                        ),
                                    );
                                }
                            } else if this.error.as_deref() != Some(message.as_str()) {
                                this.error = Some(message);
                            }
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn push_log(&mut self, level: LogLevel, message: impl Into<String>) {
        let time = Local::now().format("%H:%M:%S").to_string();
        let message = message.into();
        // Keep a plain-text session log next to settings.json. Users can
        // paste it for diagnostics, and QA can inspect sleep/reconnect races
        // that used to be visible only in the in-app activity list.
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        match std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(true)
            .open(dir.join("activity.log"))
        {
            Ok(mut file) => {
                use std::io::Write as _;
                if let Err(e) = writeln!(file, "{time} [{}] {message}", level.label()) {
                    eprintln!("activity log write failed ({}): {e}", dir.display());
                }
            }
            Err(e) => {
                eprintln!("activity log open failed ({}): {e}", dir.display());
            }
        }
        self.logs.push(Activity { time, level, message });
        if self.logs.len() > 80 {
            self.logs.remove(0);
        }
    }

    pub fn toast(&mut self, kind: ToastKind, title: impl Into<String>, message: impl Into<String>, cx: &mut Context<Self>) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        self.toast = Some(Toast {
            id,
            kind,
            title: title.into(),
            message: message.into(),
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(5))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.id == id) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        if self.toast.take().is_some() {
            cx.notify();
        }
    }

    pub fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            cx.notify();
        }
    }

    /// Change the host-side status polling cadence. This only controls how
    /// often G920 Studio reads battery/link/profile from the mouse; it is a
    /// local preference (no EEPROM write) and does not change the mouse's
    /// report rate.
    pub fn set_poll_interval(&mut self, secs: u64, cx: &mut Context<Self>) {
        let secs = secs.clamp(1, 60);
        if self.poll_interval_secs == secs {
            return;
        }
        self.poll_interval_secs = secs;
        match save_settings(secs, theme::mode()) {
            Ok(()) => {
                self.push_log(
                    LogLevel::Info,
                    format!(
                        "上位机轮询间隔已设为 {secs} 秒（在线 {} 秒；离线重连 {} 秒）",
                        secs,
                        secs.min(4)
                    ),
                );
                self.toast(
                    ToastKind::Success,
                    "轮询间隔已更新",
                    format!(
                        "在线每 {secs} 秒读取一次状态；离线每 {} 秒尝试重连。不影响鼠标回报率。",
                        secs.min(4)
                    ),
                    cx,
                );
            }
            Err(err) => {
                self.push_log(
                    LogLevel::Error,
                    format!("轮询间隔已应用，但保存设置失败：{err}"),
                );
                self.toast(
                    ToastKind::Warning,
                    "设置已生效，但未能保存",
                    format!("本次运行使用 {secs} 秒；下次启动会恢复默认。{err}"),
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// Switch between the dark and light palettes. The choice is a local UI
    /// preference stored in settings.json; it never touches the mouse.
    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let next = theme::mode().next();
        theme::set_mode(next);
        self.push_log(LogLevel::Info, format!("界面主题切换为{}", next.label()));
        match save_settings(self.poll_interval_secs, next) {
            Ok(()) => self.toast(
                ToastKind::Success,
                format!("已切换为{}主题", next.label()),
                "主题偏好已保存。",
                cx,
            ),
            Err(err) => self.toast(
                ToastKind::Warning,
                format!("已切换为{}主题", next.label()),
                format!("偏好保存失败：{err}"),
                cx,
            ),
        }
        cx.notify();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        self.push_log(LogLevel::Info, "正在读取设备状态与 EEPROM…");
        cx.notify();

        let demo = self.demo;
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { crate::bridge::read_snapshot(demo) }).await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(snapshot) => {
                        this.device = snapshot.device;
                        this.config = Some(snapshot.config.clone());
                        this.draft = Some(snapshot.config);
                        this.error = None;
                        this.poll_failures = 0;
                        this.sleeping_notified = false;
                        this.last_updated = Local::now().format("%H:%M:%S").to_string();
                        for warning in snapshot.warnings {
                            this.push_log(LogLevel::Info, warning);
                        }
                        this.push_log(
                            LogLevel::Success,
                            format!(
                                "已连接 {} · 电量 {}% · 当前 profile {}",
                                this.device.product, this.device.battery_percent, this.device.profile
                            ),
                        );
                        this.toast(
                            ToastKind::Success,
                            "设备已读取",
                            "状态、配置与 EEPROM 快照已同步",
                            cx,
                        );
                    }
                    Err(message) => {
                        this.device.online = false;
                        this.config = None;
                        this.draft = None;
                        this.error = Some(message.clone());
                        this.push_log(LogLevel::Error, format!("读取设备失败：{message}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn can_edit(&self) -> bool {
        self.device.online && self.draft.is_some()
    }

    pub fn changes(&self) -> usize {
        match (&self.config, &self.draft) {
            (Some(base), Some(draft)) => draft.changed_count(base),
            _ => 0,
        }
    }

    pub fn reset_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(config) = &self.config {
            self.draft = Some(config.clone());
            self.push_log(LogLevel::Info, "已放弃未应用的更改");
            cx.notify();
        }
    }

    fn edit_draft(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ConfigView)) {
        if !self.can_edit() {
            return;
        }
        if let Some(draft) = self.draft.as_mut() {
            f(draft);
            cx.notify();
        }
    }

    pub fn set_polling(&mut self, hz: u16, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| d.polling_rate_hz = hz);
    }

    pub fn set_lod(&mut self, lod: u8, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| d.lod = lod);
    }

    pub fn adjust_dpi(&mut self, index: usize, delta: i32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            if let Some(stage) = d.dpi_stages.get_mut(index) {
                let next = (stage.x as i32 + delta).clamp(MIN_DPI as i32, MAX_EDIT_DPI as i32) as u16;
                let next = (next / 50) * 50;
                let next = next.clamp(MIN_DPI, MAX_EDIT_DPI);
                stage.x = next;
                stage.y = next;
            }
        });
    }

    pub fn set_active_dpi(&mut self, index: usize, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            if index < d.dpi_count as usize {
                d.active_dpi = index as u8;
            }
        });
    }

    pub fn adjust_dpi_count(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            let next = (d.dpi_count as i32 + delta).clamp(1, DPI_SLOTS as i32) as u8;
            d.dpi_count = next;
            if d.active_dpi >= next {
                d.active_dpi = next - 1;
            }
        });
    }

    pub fn cycle_dpi_color(&mut self, index: usize, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            if let Some(stage) = d.dpi_stages.get_mut(index) {
                let pos = DPI_PALETTE
                    .iter()
                    .position(|c| *c == stage.color)
                    .map(|p| (p + 1) % DPI_PALETTE.len())
                    .unwrap_or(0);
                stage.color = DPI_PALETTE[pos];
            }
        });
    }

    pub fn adjust_debounce(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            d.debounce_ms = (d.debounce_ms as i32 + delta).clamp(1, 16) as u8;
        });
    }

    pub fn toggle_motion_sync(&mut self, value: bool, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| d.motion_sync = value);
    }

    pub fn toggle_angle_snap(&mut self, value: bool, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| d.angle_snap = value);
    }

    pub fn toggle_ripple(&mut self, value: bool, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| d.ripple_control = value);
    }

    pub fn toggle_led_off(&mut self, value: bool, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| d.led_off_on_moving = value);
    }

    // --- custom key mapping (verified direct actions only) -----------------

    /// Select which key is shown in the buttons editor. Selecting is a pure
    /// view operation and is allowed while read-only.
    pub fn select_key(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < WRITABLE_KEY_COUNT {
            self.selected_key = index;
            cx.notify();
        }
    }

    /// Replace the selected key's record with a verified direct action.
    pub fn set_key_action(&mut self, index: usize, code: [u8; 3], cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            if index < WRITABLE_KEY_COUNT {
                if let Some(slot) = d.keys.get_mut(index) {
                    *slot = key_record_from_code(code);
                }
            }
        });
    }

    /// Revert one key to the device baseline without discarding other edits.
    pub fn reset_key_action(&mut self, index: usize, cx: &mut Context<Self>) {
        let baseline = self
            .config
            .as_ref()
            .and_then(|c| c.keys.get(index).copied());
        if let Some(raw) = baseline {
            self.edit_draft(cx, |d| {
                if let Some(slot) = d.keys.get_mut(index) {
                    *slot = raw;
                }
            });
        }
    }

    // --- main LED editing (verified modes + original speed/brightness tables) ---

    pub fn set_main_led_mode(&mut self, raw_mode: u8, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            if let Some(next) = d.main_led.with_mode(raw_mode) {
                d.main_led = next;
            }
        });
    }

    pub fn set_main_led_color(&mut self, color: [u8; 3], cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            if matches!(main_led_mode(d.main_led.mode).state, MainLedState::OnSingle) {
                d.main_led.color = color;
            }
        });
    }

    pub fn adjust_main_led_channel(&mut self, channel: usize, delta: i32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            if channel >= 3
                || !matches!(main_led_mode(d.main_led.mode).state, MainLedState::OnSingle)
            {
                return;
            }
            let next = (d.main_led.color[channel] as i32 + delta).clamp(0, 255) as u8;
            d.main_led.color[channel] = next;
        });
    }

    pub fn adjust_main_led_brightness(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            let mode = d.main_led.mode;
            if !matches!(
                main_led_mode(mode).state,
                MainLedState::OnSingle | MainLedState::OnMulti
            ) {
                return;
            }
            let level = main_led_brightness_level(mode, d.main_led.brightness)
                .unwrap_or(MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL);
            let next = (level as i32 + delta).clamp(1, 10) as u8;
            d.main_led.brightness = main_led_brightness_raw(mode, next);
        });
    }

    pub fn adjust_main_led_speed(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            let mode = d.main_led.mode;
            if !main_led_mode_has_speed(mode) {
                return;
            }
            let level = main_led_speed_level(mode, d.main_led.speed)
                .unwrap_or(MAIN_LED_DEFAULT_SPEED_LEVEL);
            let next = (level as i32 + delta).clamp(1, 10) as u8;
            d.main_led.speed = main_led_speed_raw(mode, next);
        });
    }

    // --- sleep timer (verified 0xAD pair; 10-second steps) -------------------

    pub fn set_sleep_seconds(&mut self, seconds: u16, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            let clamped = seconds.min(2550);
            d.sleep_seconds = (clamped / 10) * 10;
        });
    }

    pub fn adjust_sleep_seconds(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.edit_draft(cx, |d| {
            let next = (d.sleep_seconds as i32 + delta).clamp(10, 2550) as u16;
            d.sleep_seconds = (next / 10) * 10;
        });
    }

    pub fn apply_changes(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() || self.applying {
            return;
        }
        let Some(base) = self.config.clone() else { return };
        let Some(draft) = self.draft.clone() else { return };
        let changed = draft.changed_count(&base);
        if changed == 0 {
            self.toast(ToastKind::Info, "没有待应用的更改", "调整几项设置后再试", cx);
            return;
        }
        if self.device.battery_percent < 20 {
            self.toast(ToastKind::Warning, "电量偏低", "建议保持鼠标供电后再写入", cx);
        }

        // Never write without a fresh baseline backup on disk.
        if !self.demo {
            match save_backup(&base.raw, &self.device, false) {
                Ok(info) => {
                    self.push_log(
                        LogLevel::Success,
                        format!("写入前自动备份 → {}（{} 字节）", info.path, info.bytes),
                    );
                    self.last_backup = Some(info);
                }
                Err(err) => {
                    self.push_log(LogLevel::Error, format!("自动备份失败，已取消写入：{err}"));
                    self.toast(ToastKind::Error, "自动备份失败", "为安全起见已取消写入，请检查磁盘权限。", cx);
                    return;
                }
            }
        }

        self.applying = true;
        self.push_log(LogLevel::Info, format!("准备应用 {changed} 项更改…"));
        cx.notify();

        let demo = self.demo;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { crate::bridge::apply_changes(demo, &base, &draft) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.applying = false;
                match result {
                    Ok(outcome) => {
                        // bridge::apply_changes re-reads the device after
                        // writing, so the UI shows hardware state, not an
                        // optimistic local copy.
                        this.device = outcome.snapshot.device;
                        this.config = Some(outcome.snapshot.config.clone());
                        this.draft = Some(outcome.snapshot.config);
                        for warning in outcome.snapshot.warnings {
                            this.push_log(LogLevel::Info, warning);
                        }
                        this.last_updated = Local::now().format("%H:%M:%S").to_string();
                        this.push_log(LogLevel::Success, outcome.message.clone());
                        this.toast(ToastKind::Success, "设置已应用", outcome.message, cx);
                    }
                    Err(message) => {
                        this.push_log(LogLevel::Error, format!("应用失败：{message}"));
                        this.toast(ToastKind::Error, "应用失败", message, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn backup_eeprom(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.draft.clone().or_else(|| self.config.clone()) else {
            self.toast(ToastKind::Error, "没有可备份的数据", "请先读取设备", cx);
            return;
        };
        match save_backup(&config.raw, &self.device, self.demo) {
            Ok(info) => {
                self.push_log(
                    LogLevel::Success,
                    format!("已保存 EEPROM 备份（{} 字节）→ {}", info.bytes, info.path),
                );
                self.last_backup = Some(info.clone());
                self.toast(ToastKind::Success, "备份已保存", info.path.clone(), cx);
            }
            Err(err) => {
                self.push_log(LogLevel::Error, format!("保存备份失败：{err}"));
                self.toast(ToastKind::Error, "保存备份失败", err, cx);
            }
        }
        cx.notify();
    }
}

pub fn data_dir() -> std::path::PathBuf {
    if let Ok(dir) = std::env::var("G920_STUDIO_DATA_DIR") {
        return std::path::PathBuf::from(dir);
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    base.join("G920Studio")
}

fn settings_path() -> std::path::PathBuf {
    data_dir().join("settings.json")
}

/// Load the host preferences. Missing or malformed files fall back to defaults
/// (20 s), so a bad settings.json can never prevent the app from starting.
fn load_poll_interval() -> u64 {
    let Ok(text) = std::fs::read_to_string(settings_path()) else {
        return DEFAULT_POLL_INTERVAL_SECS;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return DEFAULT_POLL_INTERVAL_SECS;
    };
    value
        .get("poll_interval_secs")
        .and_then(|v| v.as_u64())
        .map(|v| v.clamp(1, 60))
        .unwrap_or(DEFAULT_POLL_INTERVAL_SECS)
}

fn load_theme() -> ThemeMode {
    // `G920_THEME=light|dark` is a development / screenshot override.
    if let Ok(raw) = std::env::var("G920_THEME") {
        if let Some(mode) = ThemeMode::from_str(&raw) {
            return mode;
        }
    }
    let Ok(text) = std::fs::read_to_string(settings_path()) else {
        return ThemeMode::Dark;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return ThemeMode::Dark;
    };
    value
        .get("theme")
        .and_then(|v| v.as_str())
        .and_then(ThemeMode::from_str)
        .unwrap_or(ThemeMode::Dark)
}

fn save_settings(secs: u64, mode: ThemeMode) -> Result<(), String> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建设置目录失败：{e}"))?;
    let payload = serde_json::json!({
        "poll_interval_secs": secs,
        "theme": mode.as_str(),
        "note": "Local G920 Studio preferences: status polling cadence in seconds and UI theme (dark/light). Never changes the mouse report rate or EEPROM."
    });
    std::fs::write(
        settings_path(),
        serde_json::to_vec_pretty(&payload).map_err(|e| format!("序列化设置失败：{e}"))?,
    )
    .map_err(|e| format!("写入 settings.json 失败：{e}"))
}

fn save_backup(raw: &[u8], device: &DeviceView, demo: bool) -> Result<BackupInfo, String> {
    use std::io::Write as _;

    if raw.is_empty() {
        return Err("EEPROM 数据为空".into());
    }
    let dir = data_dir().join("backups");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建备份目录失败：{e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let prefix = if demo { "eeprom_demo" } else { "eeprom" };
    let path = dir.join(format!("{prefix}_{stamp}.bin"));
    let mut file = std::fs::File::create(&path).map_err(|e| format!("写入备份失败：{e}"))?;
    file.write_all(raw).map_err(|e| format!("写入备份失败：{e}"))?;
    let digest = Sha256::digest(raw);
    let sha256 = digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let meta = serde_json::json!({
        "created": Local::now().to_rfc3339(),
        "bytes": raw.len(),
        "sha256": sha256,
        "demo": demo,
        "product": device.product,
        "vid": "25A7",
        "pid": format!("{:04X}", device.pid),
        "sensor": "PMW3395",
        "controller": "JM03",
        "note": "Read-only backup created by G920 Studio; no firmware is included."
    });
    let meta_path = path.with_extension("json");
    let _ = std::fs::write(&meta_path, serde_json::to_vec_pretty(&meta).unwrap_or_default());
    Ok(BackupInfo {
        path: path.display().to_string(),
        sha256,
        bytes: raw.len(),
        created: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    })
}
