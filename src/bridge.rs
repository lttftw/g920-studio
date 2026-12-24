//! Adapter between the GPUI view model and the hardware core.
//!
//! All UI types stay in `crate::model`; all protocol/HID work lives in the
//! `g920_studio::core` library. Keeping this conversion in one file makes it
//! hard for the GUI to accidentally send an unvalidated command.

use g920_studio::core::{
    self, ConfigDraft, DeviceSession, DpiStageDraft, HidError, KeyEditDraft, MainLedDraft,
    MouseConfig, WRITABLE_KEY_COUNT,
};

use crate::model::{
    ConfigView, DPI_SLOTS, DeviceView, DpiView, KEY_SLOTS, MainLedView,
};

pub struct Snapshot {
    pub device: DeviceView,
    pub config: ConfigView,
    pub warnings: Vec<String>,
}

pub struct ApplyOutcome {
    pub message: String,
    pub snapshot: Snapshot,
}

/// Result of one background status poll.
///
/// The link can be "not connected" while the mouse is merely asleep: battery
/// and profile still answer `0x04`/`0x0E`, but EEPROM reads (`0x08`) time out.
/// In that case we return `Sleeping` and the UI keeps the last known config
/// instead of flashing a false disconnect. As soon as the mouse wakes, the
/// next poll returns a full `Snapshot` and refreshes lighting/DPI/keys.
pub enum PollOutcome {
    Snapshot(Snapshot),
    Sleeping {
        battery_percent: u8,
        charging: bool,
        profile: u8,
    },
}

/// Read the battery/profile while the mouse is asleep (0x03 says not
/// connected, so 0x08 is not attempted).
fn sleeping_from(session: &mut DeviceSession) -> Result<PollOutcome, String> {
    let battery = session.read_battery().map_err(|e| format!("{e}"))?;
    let profile = session
        .read_current_profile()
        .map_err(|e| format!("{e}"))?;
    Ok(PollOutcome::Sleeping {
        battery_percent: battery.percent,
        charging: battery.charging,
        profile,
    })
}

/// One polling cycle used by the GUI monitor. Read-only: 0x03/0x04/0x0E (and
/// 0x08 when the link is online); never sends 0x07.
///
/// The mouse can fall asleep *between* the 0x03 status check and the 0x08
/// EEPROM read. v0.1.4 treated that race as a hard error (log: "连接已断开"),
/// then the next poll saw 0x03=false and logged "鼠标进入休眠" — producing the
/// alternating sleep/disconnect log pairs. The read timeout is now 4 s and,
/// on failure, we re-check the link: if it went down, return Sleeping rather
/// than an error. If the link still claims online, retry the snapshot once
/// for a transient slow/timeout response before reporting a real failure.
pub fn poll() -> Result<PollOutcome, String> {
    let mut session = DeviceSession::open().map_err(format_hid_error)?;
    let connected = session
        .read_connect_status()
        .map_err(|e| format!("{}", e))?;
    if !connected {
        // Asleep / link down: do not attempt the EEPROM timeout.
        return sleeping_from(&mut session);
    }
    let mut last_err = match session.read_snapshot() {
        Ok(snapshot) => return Ok(PollOutcome::Snapshot(snapshot_from_core(snapshot))),
        Err(err) => err,
    };
    // Did the mouse go to sleep while the snapshot was being read?
    if !session.read_connect_status().unwrap_or(false) {
        return sleeping_from(&mut session);
    }
    // Link still says online: allow one retry for a transient slow response.
    if matches!(
        last_err,
        HidError::Timeout { .. } | HidError::Transport { .. } | HidError::UnexpectedReport { .. }
    ) {
        match session.read_snapshot() {
            Ok(snapshot) => return Ok(PollOutcome::Snapshot(snapshot_from_core(snapshot))),
            Err(err) => last_err = err,
        }
    }
    // It may have gone to sleep during the retry too.
    if !session.read_connect_status().unwrap_or(false) {
        return sleeping_from(&mut session);
    }
    Err(format!("{last_err}"))
}

fn snapshot_from_core(snap: core::DeviceSnapshot) -> Snapshot {
    let cfg = &snap.config;
    let mut warnings = snap.warnings.clone();
    for issue in &cfg.issues {
        warnings.push(format!("{} @0x{:04X}: {}", issue.field, issue.offset, issue.message));
    }

    let mut stages = Vec::with_capacity(DPI_SLOTS);
    for i in 0..DPI_SLOTS {
        let st = cfg.dpi_stages.get(i);
        let color = cfg
            .colors
            .get(i)
            .map(|c| [c.r, c.g, c.b])
            .unwrap_or([255, 255, 255]);
        let x = st.and_then(|s| s.x_dpi).unwrap_or(0);
        let y = st.and_then(|s| s.y_dpi).unwrap_or(x);
        stages.push(DpiView {
            x,
            y,
            color,
            raw_flags: st.map(|s| s.flags).unwrap_or(0),
        });
    }

    let mut keys = Vec::with_capacity(KEY_SLOTS);
    for i in 0..KEY_SLOTS {
        keys.push(cfg.key_slots.get(i).map(|k| k.raw).unwrap_or([0; 4]));
    }

    let main_led = parse_lighting(&cfg.lighting_raw);
    let dpi_count = cfg.dpi_count.unwrap_or(0).clamp(1, DPI_SLOTS as u8);
    let active_dpi = cfg.active_dpi_index.unwrap_or(0).min(dpi_count - 1);
    let config = ConfigView {
        polling_rate_hz: cfg.polling_rate_hz.unwrap_or(250),
        dpi_count,
        active_dpi,
        lod: cfg.lod_mm.unwrap_or(1),
        dpi_stages: stages,
        debounce_ms: cfg.debounce_ms.unwrap_or(8),
        motion_sync: cfg.motion_sync.unwrap_or(true),
        sleep_seconds: cfg.sleep_seconds.unwrap_or(30),
        angle_snap: cfg.angle_snap.unwrap_or(false),
        ripple_control: cfg.ripple_control.unwrap_or(false),
        led_off_on_moving: cfg.led_off_on_moving.unwrap_or(true),
        keys,
        main_led,
        raw: cfg.raw.clone(),
    };

    let product = snap
        .product_string
        .clone()
        .unwrap_or_else(|| "2.4G Wireless Receiver".into());
    let manufacturer = snap
        .manufacturer_string
        .clone()
        .unwrap_or_else(|| "Compx".into());
    let device = DeviceView {
        online: snap.connected,
        wired: snap.product_id == core::PID_WIRED,
        product,
        manufacturer,
        pid: snap.product_id,
        profile: snap.profile,
        battery_percent: snap.battery.percent,
        charging: snap.battery.charging,
        connected: snap.connected,
        command_path: snap.command_interface.path.clone(),
        notify_path: snap.notify_interface.path.clone(),
    };
    Snapshot {
        device,
        config,
        warnings,
    }
}

fn parse_lighting(raw: &[u8]) -> MainLedView {
    // Mirrors FUN_00410050 (EEPROM_To_MainRGB):
    //   [0] mode, [1..4] RGB, [4] speed, [5] brightness, [6..9] trailing bytes.
    MainLedView {
        mode: raw.first().copied().unwrap_or(0),
        speed: raw.get(4).copied().unwrap_or(0),
        brightness: raw.get(5).copied().unwrap_or(0),
        color: [
            raw.get(1).copied().unwrap_or(0),
            raw.get(2).copied().unwrap_or(0),
            raw.get(3).copied().unwrap_or(0),
        ],
    }
}

fn empty_snapshot() -> Snapshot {
    Snapshot {
        device: DeviceView::disconnected(),
        config: ConfigView::demo(),
        warnings: Vec::new(),
    }
}

pub fn read_snapshot(demo: bool) -> Result<Snapshot, String> {
    if demo {
        return Ok(Snapshot {
            device: DeviceView::demo(),
            config: ConfigView::demo(),
            warnings: vec!["演示模式：使用保存的 EEPROM 快照，不访问硬件".into()],
        });
    }
    match core::read_snapshot() {
        Ok(snap) => Ok(snapshot_from_core(snap)),
        Err(err) => Err(format_hid_error(err)),
    }
}

fn format_hid_error(err: core::HidError) -> String {
    let text = err.to_string();
    let lower = text.to_ascii_lowercase();
    if lower.contains("did not answer")
        || lower.contains("did not answer the read-only 0x03 probe")
        || lower.contains("no response")
        || lower.contains("timed out")
    {
        "检测到 G920PRO 接口，但鼠标暂时没有响应。请唤醒鼠标，或重新插拔数据线/接收器后再刷新。".into()
    } else if lower.contains("no device")
        || lower.contains("no usable")
        || lower.contains("not present")
        || text.contains("未找到")
    {
        "未检测到 XST G920PRO。请插入接收器、关闭原版 OemDrv，然后点击刷新。".into()
    } else {
        text
    }
}

pub fn read_battery() -> Result<(u8, bool, u8), String> {
    let mut session = DeviceSession::open().map_err(format_hid_error)?;
    let battery = session.read_battery().map_err(|e| e.to_string())?;
    let profile = session.read_current_profile().map_err(|e| e.to_string())?;
    Ok((battery.percent, battery.charging, profile))
}

fn build_core_draft(base: &ConfigView, draft: &ConfigView) -> Result<ConfigDraft, String> {
    let base_core = MouseConfig::parse(&base.raw).map_err(|e| e.to_string())?;
    let mut core_draft = ConfigDraft::from_config(&base_core);
    core_draft.polling_rate_hz = Some(draft.polling_rate_hz);
    core_draft.dpi_count = Some(draft.dpi_count);
    core_draft.active_dpi_index = Some(draft.active_dpi);
    core_draft.lod_mm = Some(draft.lod);
    core_draft.debounce_ms = Some(draft.debounce_ms);
    core_draft.motion_sync = Some(draft.motion_sync);
    core_draft.sleep_seconds = Some(draft.sleep_seconds);
    core_draft.angle_snap = Some(draft.angle_snap);
    core_draft.ripple_control = Some(draft.ripple_control);
    core_draft.led_off_on_moving = Some(draft.led_off_on_moving);
    core_draft.dpi_stages = draft
        .dpi_stages
        .iter()
        .map(|s| DpiStageDraft {
            x_dpi: Some(s.x),
            y_dpi: Some(s.y),
        })
        .collect();
    // DPI LED colour write support is added by the color extension if present.
    apply_color_draft(&mut core_draft, draft);
    // Only touch the 7-byte main-LED block when the user actually edited it.
    // `from_config` already carries a canonical block when one is writable, so
    // an untouched unverified/invalid block stays `None` and is never rewritten.
    if draft.main_led != base.main_led {
        core_draft.main_led = Some(MainLedDraft {
            mode: draft.main_led.mode,
            color: draft.main_led.color,
            speed: draft.main_led.speed,
            brightness: draft.main_led.brightness,
        });
    }
    // Key edits are sent only for the first 10 custom slots that actually
    // differ from the baseline. Untouched media/keyboard/macro records and the
    // six non-custom slots therefore stay byte-for-byte identical.
    for i in 0..WRITABLE_KEY_COUNT.min(draft.keys.len()).min(base.keys.len()) {
        if draft.keys[i] != base.keys[i] {
            let raw = draft.keys[i];
            core_draft.key_edits.push(KeyEditDraft {
                index: i as u8,
                code: [raw[0], raw[1], raw[2]],
            });
        }
    }
    let issues = core_draft.validate();
    if !issues.is_empty() {
        return Err(issues
            .iter()
            .map(|i| i.message.clone())
            .collect::<Vec<_>>()
            .join("；"));
    }
    Ok(core_draft)
}

fn apply_color_draft(core: &mut ConfigDraft, draft: &ConfigView) {
    core.dpi_colors = draft.dpi_stages.iter().map(|s| s.color).collect();
}

pub fn apply_changes(
    demo: bool,
    base: &ConfigView,
    draft: &ConfigView,
) -> Result<ApplyOutcome, String> {
    if demo {
        let mut config = draft.clone();
        config.raw = base.raw.clone();
        return Ok(ApplyOutcome {
            message: format!(
                "演示模式：{} 项更改已在本地预览（未写入硬件）",
                draft.changed_count(base)
            ),
            snapshot: Snapshot {
                device: DeviceView::demo(),
                config,
                warnings: Vec::new(),
            },
        });
    }

    let base_core = MouseConfig::parse(&base.raw).map_err(|e| e.to_string())?;
    let core_draft = build_core_draft(base, draft)?;
    let mut session = DeviceSession::open().map_err(format_hid_error)?;
    let report = session
        .apply_draft(&base_core, &core_draft)
        .map_err(|e| format!("{e}"))?;
    if !report.verified {
        return Err(format!(
            "回读校验失败：{} 个差异位置 {:?}",
            report.unexpected_diffs.len(),
            report.unexpected_diffs
        ));
    }
    let snap = session.read_snapshot().map_err(|e| e.to_string())?;
    let message = format!(
        "已写入 {} 个字段块并回读验证通过（{} 字节 EEPROM）",
        report.patches.len(),
        snap.eeprom.len()
    );
    Ok(ApplyOutcome {
        message,
        snapshot: snapshot_from_core(snap),
    })
}

/// Read-only dry-run description for diagnostics (does not touch hardware).
pub fn describe_plan(base: &ConfigView, draft: &ConfigView) -> Result<String, String> {
    let base_core = MouseConfig::parse(&base.raw).map_err(|e| e.to_string())?;
    let core_draft = build_core_draft(base, draft)?;
    let report = core::dry_run_draft(&base_core, &core_draft).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for p in &report.patches {
        out.push_str(&format!(
            "0x{:04X} ({}): {}\n",
            p.addr,
            p.data.len(),
            p.data.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
        ));
    }
    Ok(out)
}
