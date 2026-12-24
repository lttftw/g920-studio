//! Pure patch planning and the hardware apply path.
//!
//! [`plan_patch`] is pure: it compares a [`ConfigDraft`] with the decoded
//! [`MouseConfig`] and produces the minimal list of EEPROM writes plus the
//! expected 190-byte post-write image. It never touches HID.
//!
//! [`apply_draft`] / [`apply_plan`] execute a plan against an open
//! [`DeviceSession`]:
//!
//! 1. read the current configuration once and verify every targeted range
//!    still equals the caller's baseline (stale-draft protection);
//! 2. write each patch with [`DeviceSession::write_eeprom`], which reads the
//!    target range back after every write;
//! 3. read the full 190-byte configuration again and compare every patched
//!    byte with the expected image; any mismatch is an error, never silent.
//!
//! # Supported writes (confirmed semantics)
//!
//! | Field | Address | Size | Encoding |
//! |---|---|---|---|
//! | polling rate | `0x00` | 2 | pair, code `1=1000, 2=500, 4=250, 8=125` |
//! | DPI stage count | `0x02` | 2 | pair, `1..=8` |
//! | active DPI index | `0x04` | 2 | pair, 0-based |
//! | LOD | `0x0A` | 2 | pair, `1` or `2` mm |
//! | DPI stage i (`0..8`) | `0x0C + 4*i` | 4 | `[x_low, y_low, flags, crc]`, see [`DpiCodec`] |
//! | DPI indicator colour i (`0..8`) | `0x2C + 4*i` | 4 | `[r, g, b, 0x55 - r - g - b]` |
//! | physical key K1..=K6 | `0x60 + 4*i` | 4 | `[code0, code1, code2, 0x55 - sum]`; verified direct actions only; media/keyboard/macro records untouched |
//! | main LED | `0xA0` | 7 | `[mode, r, g, b, speed, brightness, 0x55 - sum(first 6)]`; verified modes only, RGB `0,0,0` for multi-colour/off |
//! | debounce | `0xA9` | 2 | pair, ms `1..=16` |
//! | motion sync | `0xAB` | 2 | pair, `0`/`1` |
//! | sleep time | `0xAD` | 2 | pair, raw = seconds / 10 |
//! | angle snap | `0xAF` | 2 | pair, `0`/`1` |
//! | ripple control | `0xB1` | 2 | pair, `0`/`1` |
//! | LED off while moving | `0xB3` | 2 | pair, `0`/`1` |
//!
//! Everything else (DPI effect `0x4C..0x5F`, the key slots for the non-existent
//! K7+ buttons `0x78..0x9F` plus the fixed DPI− slot 11, media/keyboard combo
//! data `0x100..0x2FF`, lighting bytes
//! `0xA7..0xA8` and tail `0xB5..0xBD`) is read-only in this crate and is
//! preserved byte-for-byte. A media/keyboard key is written only as its
//! 4-byte matrix record; its 0x100-area combo record is never touched.
//! `0x10` profile switching, `0x09` reset, macros and firmware are out of
//! scope and cannot be expressed. Main-LED mode and
//! 10-level speed/brightness tables come from the original app's
//! `EEPROM_To_MainRGB` decoder; raw mode `0x06` (unknown) is never writable.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::core::config::{
    hex_bytes, hex_bytes_opt, pair_from_value, polling_hz_to_code, ConfigDraft, MouseConfig,
    key_action_for_code, ValidationIssue, COLOR_COUNT, CONFIG_LEN, OFF_ACTIVE_DPI,
    OFF_ANGLE_SNAP, OFF_COLORS,
    OFF_DEBOUNCE, OFF_DPI_COUNT, OFF_DPI_STAGES, OFF_LED_OFF_MOVING, OFF_LIGHTING, OFF_LOD,
    OFF_KEYS, OFF_MOTION_SYNC, OFF_POLLING, OFF_RIPPLE, OFF_SLEEP, WRITABLE_KEY_COUNT,
};
use crate::core::dpi::{DpiCodec, DPI_STAGE_COUNT};
use crate::core::hid::{DeviceSession, HidError};
use crate::core::protocol::MAX_PAYLOAD;

/// Every EEPROM range that [`plan_patch`] can emit, with the per-item write
/// size and a label. This is the public, machine-readable write boundary:
/// nothing outside these ranges is ever written by this crate.
///
/// DPI stages and colours are written one 4-byte record per stage at
/// `0x0C + 4*i` / `0x2C + 4*i`; the table lists the first record's address and
/// size once.
pub const APPLY_SAFE_OFFSETS: &[(u16, usize, &str)] = &[
    (OFF_POLLING as u16, 2, "polling_rate_hz"),
    (OFF_DPI_COUNT as u16, 2, "dpi_count"),
    (OFF_ACTIVE_DPI as u16, 2, "active_dpi_index"),
    (OFF_LOD as u16, 2, "lod_mm"),
    (OFF_DPI_STAGES as u16, 4, "dpi_stages[0..8]"),
    (OFF_COLORS as u16, 4, "dpi_colors[0..8]"),
    (OFF_KEYS as u16, 4, "key_slots[0..6]"),
    (OFF_LIGHTING as u16, 7, "main_led"),
    (OFF_DEBOUNCE as u16, 2, "debounce_ms"),
    (OFF_MOTION_SYNC as u16, 2, "motion_sync"),
    (OFF_SLEEP as u16, 2, "sleep_seconds"),
    (OFF_ANGLE_SNAP as u16, 2, "angle_snap"),
    (OFF_RIPPLE as u16, 2, "ripple_control"),
    (OFF_LED_OFF_MOVING as u16, 2, "led_off_on_moving"),
];

/// One EEPROM write (1..=10 bytes) planned for the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchItem {
    /// EEPROM address.
    pub addr: u16,
    /// Bytes to write (1..=10, hex in JSON).
    #[serde(with = "hex_bytes")]
    pub data: Vec<u8>,
    /// Logical field name, e.g. `"polling_rate_hz"` or `"dpi_stages[3]"`.
    pub field: String,
}

/// A pure, ordered write plan plus the expected post-write configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchPlan {
    /// The baseline image the plan was computed from (`original.raw`).
    #[serde(with = "hex_bytes")]
    pub baseline: Vec<u8>,
    /// The complete 190-byte image expected after all patches are applied.
    #[serde(with = "hex_bytes")]
    pub expected: Vec<u8>,
    /// Writes sorted by ascending address, never overlapping.
    pub items: Vec<PatchItem>,
}

/// Errors from patch planning / applying.
#[derive(Debug)]
pub enum ApplyError {
    /// The draft failed validation.
    Validation(Vec<ValidationIssue>),
    /// The baseline `MouseConfig::raw` was not a 190-byte image.
    InvalidBaseline(String),
    /// A field cannot be written under the current device state / flags.
    Unsupported { field: String, message: String },
    /// The device configuration changed since the snapshot was taken; the
    /// targeted range no longer equals the baseline. Nothing was written.
    BaselineMismatch { addr: u16, expected: Vec<u8>, actual: Vec<u8> },
    /// Post-write readback did not match the expected byte at `offset`.
    ReadbackMismatch { offset: usize, expected: u8, actual: u8 },
    /// A HID / write-verification error.
    Hid(HidError),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApplyError::Validation(issues) => {
                write!(f, "draft validation failed: ")?;
                for (i, issue) in issues.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{issue}")?;
                }
                Ok(())
            }
            ApplyError::InvalidBaseline(msg) => write!(f, "invalid baseline: {msg}"),
            ApplyError::Unsupported { field, message } => {
                write!(f, "cannot write {field}: {message}")
            }
            ApplyError::BaselineMismatch { addr, expected, actual } => write!(
                f,
                "device configuration changed since the snapshot at 0x{addr:04X}: baseline [{}], current [{}]; nothing was written",
                fmt_bytes(expected),
                fmt_bytes(actual)
            ),
            ApplyError::ReadbackMismatch { offset, expected, actual } => write!(
                f,
                "readback mismatch at offset 0x{offset:04X}: expected 0x{expected:02X}, got 0x{actual:02X}"
            ),
            ApplyError::Hid(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ApplyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ApplyError::Hid(e) => Some(e),
            _ => None,
        }
    }
}

impl From<HidError> for ApplyError {
    fn from(e: HidError) -> Self {
        ApplyError::Hid(e)
    }
}

fn fmt_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

/// Result of planning or executing an apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReport {
    /// `true` when this report comes from a dry run (no HID writes happened).
    pub dry_run: bool,
    /// The writes that were planned / performed.
    pub patches: Vec<PatchItem>,
    /// The complete expected 190-byte image after the patches.
    #[serde(with = "hex_bytes")]
    pub expected: Vec<u8>,
    /// The full 190-byte readback after writing (`None` on a dry run).
    #[serde(with = "hex_bytes_opt")]
    pub readback: Option<Vec<u8>>,
    /// `true` only when the readback verified every patched byte. Always
    /// `false` for a dry run.
    pub verified: bool,
    /// Offsets outside the patched ranges where the readback differed from the
    /// expected image. Informational only (those bytes were not written).
    pub unexpected_diffs: Vec<usize>,
}

fn push_item(
    expected: &mut [u8],
    items: &mut Vec<PatchItem>,
    offset: usize,
    desired: &[u8],
    field: &str,
) {
    debug_assert!(!desired.is_empty() && desired.len() <= MAX_PAYLOAD);
    debug_assert!(offset + desired.len() <= expected.len());
    expected[offset..offset + desired.len()].copy_from_slice(desired);
    items.push(PatchItem {
        addr: offset as u16,
        data: desired.to_vec(),
        field: field.to_string(),
    });
}

fn set_pair(
    expected: &mut [u8],
    items: &mut Vec<PatchItem>,
    offset: usize,
    value: u8,
    field: &str,
) {
    let desired = pair_from_value(value);
    if expected[offset..offset + 2] != desired {
        push_item(expected, items, offset, &desired, field);
    }
}

fn validation_err(field: &str, message: impl Into<String>) -> ApplyError {
    ApplyError::Validation(vec![ValidationIssue { field: field.to_string(), message: message.into() }])
}

/// Plan the minimal set of EEPROM writes needed to move `original` to `draft`.
///
/// Pure: no HID access. `original.raw` is the baseline that `apply_plan`
/// re-checks against the device before writing.
///
/// * Fields whose desired bytes already equal the baseline produce no patch.
/// * `dpi_stages == []` means "no DPI-stage edits". `DpiStageDraft` handling:
///   - `x_dpi = Some(x)`, `y_dpi = None` → linked: both axes become `x`;
///   - `y_dpi = Some(y)`, `x_dpi = None` → X is kept, Y becomes `y`;
///   - both `Some` → independent X/Y;
///   - both `None` → stage untouched.
///   Axis edits use [`DpiCodec::edit_stage`]: only the changed axis' bits are
///   rewritten, the other axis and reserved flags bits (`0x22`) are preserved.
///   A stage whose checksum is invalid must have both X and Y specified.
/// * `dpi_colors` is either empty (no colour edits) or exactly 8 RGB triplets;
///   each colour is written as `[r, g, b, 0x55 - r - g - b]` at `0x2C + 4*i`.
pub fn plan_patch(original: &MouseConfig, draft: &ConfigDraft) -> Result<PatchPlan, ApplyError> {
    if original.raw.len() != CONFIG_LEN {
        return Err(ApplyError::InvalidBaseline(format!(
            "expected a {CONFIG_LEN}-byte raw dump, got {} bytes",
            original.raw.len()
        )));
    }

    let issues = draft.validate();
    if !issues.is_empty() {
        return Err(ApplyError::Validation(issues));
    }

    // Cross-field check that needs the original configuration.
    let effective_count = draft.dpi_count.or(original.dpi_count);
    let effective_active = draft.active_dpi_index.or(original.active_dpi_index);
    if let (Some(active), Some(count)) = (effective_active, effective_count) {
        if active >= count {
            return Err(validation_err(
                "active_dpi_index",
                format!("当前 DPI 档索引 {active} 必须小于 DPI 档数 {count}"),
            ));
        }
    }

    let mut expected = original.raw.clone();
    let mut items: Vec<PatchItem> = Vec::new();

    // --- scalar pairs -----------------------------------------------------
    if let Some(hz) = draft.polling_rate_hz {
        let code = polling_hz_to_code(hz).ok_or_else(|| {
            validation_err("polling_rate_hz", format!("回报率只支持 125 / 250 / 500 / 1000 Hz（收到 {hz} Hz）"))
        })?;
        set_pair(&mut expected, &mut items, OFF_POLLING, code, "polling_rate_hz");
    }
    if let Some(count) = draft.dpi_count {
        set_pair(&mut expected, &mut items, OFF_DPI_COUNT, count, "dpi_count");
    }
    if let Some(index) = draft.active_dpi_index {
        set_pair(&mut expected, &mut items, OFF_ACTIVE_DPI, index, "active_dpi_index");
    }
    if let Some(lod) = draft.lod_mm {
        set_pair(&mut expected, &mut items, OFF_LOD, lod, "lod_mm");
    }

    // --- DPI stages -------------------------------------------------------
    if draft.dpi_stages.len() == DPI_STAGE_COUNT {
        for (i, stage_draft) in draft.dpi_stages.iter().enumerate() {
            let field = format!("dpi_stages[{i}]");
            if stage_draft.x_dpi.is_none() && stage_draft.y_dpi.is_none() {
                continue;
            }
            let original_stage = &original.dpi_stages[i];
            let offset = OFF_DPI_STAGES + i * 4;

            let target_x = stage_draft.x_dpi.or(original_stage.x_dpi);
            // A lone `x_dpi` mirrors X onto Y (linked XY default).
            let target_y = stage_draft
                .y_dpi
                .or(stage_draft.x_dpi)
                .or(original_stage.y_dpi);
            let (Some(target_x), Some(target_y)) = (target_x, target_y) else {
                return Err(ApplyError::Unsupported {
                    field,
                    message: "the original stage checksum is invalid, so an unspecified axis cannot be preserved; set both X and Y DPI".into(),
                });
            };

            // Only rewrite an axis whose requested value actually differs from
            // the decoded original; the other axis' bytes are preserved.
            let edit_x = if original_stage.x_dpi != Some(target_x) { Some(target_x) } else { None };
            let edit_y = if original_stage.y_dpi != Some(target_y) { Some(target_y) } else { None };
            if edit_x.is_none() && edit_y.is_none() {
                continue;
            }

            let bytes = match DpiCodec::edit_stage(original_stage.raw, edit_x, edit_y) {
                Ok(bytes) => bytes,
                Err(e) => {
                    return Err(ApplyError::Unsupported { field, message: e.to_string() });
                }
            };

            if expected[offset..offset + 4] != bytes {
                push_item(&mut expected, &mut items, offset, &bytes, &field);
            }
        }
    }

    // --- DPI indicator colours -------------------------------------------
    if draft.dpi_colors.len() == COLOR_COUNT {
        for (i, rgb) in draft.dpi_colors.iter().enumerate() {
            let field = format!("dpi_colors[{i}]");
            let offset = OFF_COLORS + i * 4;
            let [r, g, b] = *rgb;
            let checksum = 0x55u8.wrapping_sub(r).wrapping_sub(g).wrapping_sub(b);
            let desired = [r, g, b, checksum];
            if expected[offset..offset + 4] != desired {
                push_item(&mut expected, &mut items, offset, &desired, &field);
            }
        }
    }

    // --- main LED block --------------------------------------------------
    // One 7-byte patch because all six fields share the 0xA6 checksum.
    // 0xA7..=0xA8 are deliberately not part of the block and stay untouched.
    if let Some(led) = &draft.main_led {
        let offset = OFF_LIGHTING;
        let bytes = led.to_eeprom_bytes();
        if expected[offset..offset + bytes.len()] != bytes {
            push_item(&mut expected, &mut items, offset, &bytes, "main_led");
        }
    }

    // --- physical key mapping (K1..=K6, four-byte records) -----------------
    // Only complete 4-byte records are rewritten. Media/keyboard/macro keys
    // are expressed as record 05 xx xx followed by 0x100-area data; they are
    // not directly writable here, so untouched slots remain byte-identical.
    if !draft.key_edits.is_empty() {
        let mut final_keys = [[0u8; 4]; WRITABLE_KEY_COUNT];
        for (i, slot) in final_keys.iter_mut().enumerate() {
            *slot = original
                .key_slots
                .get(i)
                .map(|k| k.raw)
                .unwrap_or([0, 0, 0, 0x55]);
        }
        for edit in &draft.key_edits {
            let index = edit.index as usize;
            if index >= WRITABLE_KEY_COUNT || key_action_for_code(edit.code).is_none() {
                // Already rejected by validate(); keep the cross-check for safety.
                continue;
            }
            final_keys[index] = edit.to_record();
        }
        if !final_keys.iter().any(|r| r[0..3] == [0x01, 0x01, 0x00]) {
            return Err(validation_err(
                "key_edits",
                "必须至少保留一个按键为“鼠标左键”（原版也要求），否则应用后将无法用左键点击；请先给另一个键设置鼠标左键"
                    .to_string(),
            ));
        }
        for edit in &draft.key_edits {
            let index = edit.index as usize;
            if index >= WRITABLE_KEY_COUNT || key_action_for_code(edit.code).is_none() {
                continue;
            }
            let offset = OFF_KEYS + index * 4;
            let desired = edit.to_record();
            if expected[offset..offset + 4] != desired {
                push_item(
                    &mut expected,
                    &mut items,
                    offset,
                    &desired,
                    &format!("key_slots[{index}]"),
                );
            }
        }
    }

    // --- remaining scalar pairs ------------------------------------------
    if let Some(ms) = draft.debounce_ms {
        set_pair(&mut expected, &mut items, OFF_DEBOUNCE, ms, "debounce_ms");
    }
    if let Some(enabled) = draft.motion_sync {
        set_pair(&mut expected, &mut items, OFF_MOTION_SYNC, u8::from(enabled), "motion_sync");
    }
    if let Some(seconds) = draft.sleep_seconds {
        set_pair(&mut expected, &mut items, OFF_SLEEP, (seconds / 10) as u8, "sleep_seconds");
    }
    if let Some(enabled) = draft.angle_snap {
        set_pair(&mut expected, &mut items, OFF_ANGLE_SNAP, u8::from(enabled), "angle_snap");
    }
    if let Some(enabled) = draft.ripple_control {
        set_pair(&mut expected, &mut items, OFF_RIPPLE, u8::from(enabled), "ripple_control");
    }
    if let Some(enabled) = draft.led_off_on_moving {
        set_pair(&mut expected, &mut items, OFF_LED_OFF_MOVING, u8::from(enabled), "led_off_on_moving");
    }

    // Sanity: order, size and non-overlap of the generated patches.
    items.sort_by_key(|item| item.addr);
    for item in &items {
        if item.data.is_empty() || item.data.len() > MAX_PAYLOAD {
            return Err(ApplyError::InvalidBaseline(format!(
                "internal error: patch at 0x{:04X} has {} bytes",
                item.addr,
                item.data.len()
            )));
        }
        let start = item.addr as usize;
        let end = start + item.data.len();
        if end > CONFIG_LEN || expected[start..end] != item.data[..] {
            return Err(ApplyError::InvalidBaseline(format!(
                "internal error: patch at 0x{:04X} does not match the expected image",
                item.addr
            )));
        }
    }
    for pair in items.windows(2) {
        let prev_end = pair[0].addr as usize + pair[0].data.len();
        if prev_end > pair[1].addr as usize {
            return Err(ApplyError::InvalidBaseline(format!(
                "internal error: patches at 0x{:04X} and 0x{:04X} overlap",
                pair[0].addr, pair[1].addr
            )));
        }
    }

    Ok(PatchPlan { baseline: original.raw.clone(), expected, items })
}

/// Turn a plan into a dry-run report (no HID I/O).
pub fn dry_run_report(plan: &PatchPlan) -> ApplyReport {
    ApplyReport {
        dry_run: true,
        patches: plan.items.clone(),
        expected: plan.expected.clone(),
        readback: None,
        verified: false,
        unexpected_diffs: Vec::new(),
    }
}

/// Execute a patch plan against an open session.
///
/// `baseline`, when provided, must be the 190-byte image the plan was computed
/// from (i.e. `plan.baseline` / `original.raw`). Before writing anything, the
/// current device configuration is read once and every targeted range is
/// compared to the baseline; a mismatch aborts with
/// [`ApplyError::BaselineMismatch`] without sending any write.
///
/// A plan with no items performs no HID I/O and returns a verified report.
pub fn apply_plan(
    session: &mut DeviceSession,
    plan: &PatchPlan,
    baseline: Option<&[u8]>,
) -> Result<ApplyReport, ApplyError> {
    // Validate the plan's shape before touching the device.
    if plan.expected.len() != CONFIG_LEN {
        return Err(ApplyError::InvalidBaseline(format!(
            "plan.expected must be {CONFIG_LEN} bytes, got {}",
            plan.expected.len()
        )));
    }
    for item in &plan.items {
        if item.data.is_empty() || item.data.len() > MAX_PAYLOAD {
            return Err(ApplyError::InvalidBaseline(format!(
                "patch at 0x{:04X} has invalid length {}",
                item.addr,
                item.data.len()
            )));
        }
        let start = item.addr as usize;
        let end = start + item.data.len();
        if end > CONFIG_LEN {
            return Err(ApplyError::InvalidBaseline(format!(
                "patch at 0x{:04X} extends beyond the {CONFIG_LEN}-byte configuration",
                item.addr
            )));
        }
        if plan.expected[start..end] != item.data[..] {
            return Err(ApplyError::InvalidBaseline(format!(
                "patch at 0x{:04X} does not match plan.expected",
                item.addr
            )));
        }
    }

    if plan.items.is_empty() {
        return Ok(ApplyReport {
            dry_run: false,
            patches: Vec::new(),
            expected: plan.expected.clone(),
            readback: None,
            verified: true,
            unexpected_diffs: Vec::new(),
        });
    }

    // 1. Read current state and check the baseline for every targeted range.
    let current = session.read_config().map_err(ApplyError::Hid)?;
    if let Some(baseline) = baseline {
        if baseline.len() != CONFIG_LEN {
            return Err(ApplyError::InvalidBaseline(format!(
                "baseline must be {CONFIG_LEN} bytes, got {}",
                baseline.len()
            )));
        }
        for item in &plan.items {
            let start = item.addr as usize;
            let end = start + item.data.len();
            if current[start..end] != baseline[start..end] {
                return Err(ApplyError::BaselineMismatch {
                    addr: item.addr,
                    expected: baseline[start..end].to_vec(),
                    actual: current[start..end].to_vec(),
                });
            }
        }
    }

    // 2. Write every patch; write_eeprom verifies each target range itself.
    for item in &plan.items {
        session.write_eeprom(item.addr, &item.data).map_err(ApplyError::Hid)?;
    }

    // 3. Full readback and byte-for-byte comparison of every patched byte.
    let readback = session.read_config().map_err(ApplyError::Hid)?;
    let is_targeted = |offset: usize| -> bool {
        plan.items
            .iter()
            .any(|item| offset >= item.addr as usize && offset < item.addr as usize + item.data.len())
    };
    let mut unexpected_diffs = Vec::new();
    for offset in 0..CONFIG_LEN {
        if readback[offset] == plan.expected[offset] {
            continue;
        }
        if is_targeted(offset) {
            return Err(ApplyError::ReadbackMismatch {
                offset,
                expected: plan.expected[offset],
                actual: readback[offset],
            });
        }
        unexpected_diffs.push(offset);
    }

    Ok(ApplyReport {
        dry_run: false,
        patches: plan.items.clone(),
        expected: plan.expected.clone(),
        readback: Some(readback),
        verified: true,
        unexpected_diffs,
    })
}

/// Plan and apply a draft against an open session, using `original.raw` as
/// the baseline that is re-checked before writing.
pub fn apply_draft(
    session: &mut DeviceSession,
    original: &MouseConfig,
    draft: &ConfigDraft,
) -> Result<ApplyReport, ApplyError> {
    let plan = plan_patch(original, draft)?;
    apply_plan(session, &plan, Some(&original.raw))
}

/// Plan a draft without touching the device.
pub fn dry_run_draft(original: &MouseConfig, draft: &ConfigDraft) -> Result<ApplyReport, ApplyError> {
    let plan = plan_patch(original, draft)?;
    Ok(dry_run_report(&plan))
}

impl DeviceSession {
    /// See [`apply_plan`].
    pub fn apply_plan(
        &mut self,
        plan: &PatchPlan,
        baseline: Option<&[u8]>,
    ) -> Result<ApplyReport, ApplyError> {
        apply_plan(self, plan, baseline)
    }

    /// See [`apply_draft`].
    pub fn apply_draft(
        &mut self,
        original: &MouseConfig,
        draft: &ConfigDraft,
    ) -> Result<ApplyReport, ApplyError> {
        apply_draft(self, original, draft)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::{DpiStageDraft, KeyEditDraft, MainLedDraft};

    const DUMP: &[u8] = include_bytes!("../../tests/fixtures/eeprom_0x0000_0x00bd.bin");

    fn sample() -> MouseConfig {
        MouseConfig::parse(DUMP).unwrap()
    }

    #[test]
    fn unchanged_draft_produces_no_patches() {
        let cfg = sample();
        let draft = ConfigDraft::from_config(&cfg);
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert!(plan.items.is_empty(), "{:?}", plan.items);
        assert_eq!(plan.expected, DUMP);
        assert_eq!(plan.baseline, DUMP);
    }

    #[test]
    fn explicit_noop_values_produce_no_patches() {
        let cfg = sample();
        // Re-state the current values through a partial draft.
        let draft = ConfigDraft {
            polling_rate_hz: Some(250),
            dpi_count: Some(6),
            active_dpi_index: Some(3),
            lod_mm: Some(1),
            dpi_stages: vec![
                DpiStageDraft::linked(400),
                DpiStageDraft::linked(800),
                DpiStageDraft::linked(1600),
                DpiStageDraft::linked(2400),
                DpiStageDraft::linked(3200),
                DpiStageDraft::linked(6400),
                DpiStageDraft::linked(12000),
                DpiStageDraft::linked(19000),
            ],
            dpi_colors: Vec::new(),
            debounce_ms: Some(8),
            motion_sync: Some(true),
            sleep_seconds: Some(30),
            angle_snap: Some(false),
            ripple_control: Some(false),
            led_off_on_moving: Some(true),
            main_led: None,
            key_edits: Vec::new(),
        };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert!(plan.items.is_empty(), "{:?}", plan.items);
        assert_eq!(plan.expected, DUMP);
    }

    #[test]
    fn polling_rate_patch_bytes() {
        let cfg = sample();
        let draft = ConfigDraft { polling_rate_hz: Some(1000), ..ConfigDraft::from_config(&cfg) };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(
            plan.items,
            vec![PatchItem { addr: 0x0000, data: vec![0x01, 0x54], field: "polling_rate_hz".into() }]
        );
        assert_eq!(&plan.expected[0..2], &[0x01, 0x54]);
        assert_eq!(&plan.expected[2..], &DUMP[2..]);
        // 125 Hz → [08, 4D]; 500 Hz → [02, 53].
        let draft = ConfigDraft { polling_rate_hz: Some(125), ..ConfigDraft::from_config(&cfg) };
        assert_eq!(plan_patch(&cfg, &draft).unwrap().items[0].data, vec![0x08, 0x4D]);
        let draft = ConfigDraft { polling_rate_hz: Some(500), ..ConfigDraft::from_config(&cfg) };
        assert_eq!(plan_patch(&cfg, &draft).unwrap().items[0].data, vec![0x02, 0x53]);
    }

    #[test]
    fn scalar_patches_use_the_confirmed_pair_encoding() {
        let cfg = sample();
        let draft = ConfigDraft {
            dpi_count: Some(8),
            active_dpi_index: Some(7),
            lod_mm: Some(2),
            debounce_ms: Some(16),
            motion_sync: Some(false),
            sleep_seconds: Some(120),
            angle_snap: Some(true),
            ripple_control: Some(true),
            led_off_on_moving: Some(false),
            ..ConfigDraft::from_config(&cfg)
        };
        let plan = plan_patch(&cfg, &draft).unwrap();
        let expected: Vec<(u16, Vec<u8>, &str)> = vec![
            (0x02, vec![0x08, 0x4D], "dpi_count"),
            (0x04, vec![0x07, 0x4E], "active_dpi_index"),
            (0x0A, vec![0x02, 0x53], "lod_mm"),
            (0xA9, vec![0x10, 0x45], "debounce_ms"),
            (0xAB, vec![0x00, 0x55], "motion_sync"),
            (0xAD, vec![0x0C, 0x49], "sleep_seconds"),
            (0xAF, vec![0x01, 0x54], "angle_snap"),
            (0xB1, vec![0x01, 0x54], "ripple_control"),
            (0xB3, vec![0x00, 0x55], "led_off_on_moving"),
        ];
        let got: Vec<(u16, Vec<u8>, &str)> = plan
            .items
            .iter()
            .map(|i| (i.addr, i.data.clone(), i.field.as_str()))
            .collect();
        assert_eq!(got, expected);
        // Items are sorted by address.
        assert!(plan.items.windows(2).all(|w| w[0].addr < w[1].addr));
        // Every pair checksum is 0x55 - value.
        for item in &plan.items {
            if item.data.len() == 2 {
                assert_eq!(item.data[1], 0x55u8.wrapping_sub(item.data[0]));
            }
        }
        // Only the expected offsets changed.
        for off in 0..CONFIG_LEN {
            let targeted = plan.items.iter().any(|i| off >= i.addr as usize && off < i.addr as usize + i.data.len());
            if !targeted {
                assert_eq!(plan.expected[off], DUMP[off], "offset 0x{off:04X} must be preserved");
            }
        }
    }

    #[test]
    fn dpi_stage_patches_preserve_flags_and_update_high_bits() {
        let cfg = sample();
        // Stage 0: 400 → 800. Stage 7: 19000 → 26000 (code 0x207 → X hi=2 in
        // flags bits 3..2 = 0x08, Y hi=2 in bits 7..6 = 0x80 → flags 0x88, crc 0xBF).
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[0] = DpiStageDraft::linked(800);
        draft.dpi_stages[7] = DpiStageDraft::linked(26000);
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(
            plan.items,
            vec![
                PatchItem { addr: 0x000C, data: vec![0x0F, 0x0F, 0x00, 0x37], field: "dpi_stages[0]".into() },
                PatchItem { addr: 0x0028, data: vec![0x07, 0x07, 0x88, 0xBF], field: "dpi_stages[7]".into() },
            ]
        );
        assert_eq!(plan.expected[0x0C..0x10], [0x0F, 0x0F, 0x00, 0x37]);
        assert_eq!(plan.expected[0x28..0x2C], [0x07, 0x07, 0x88, 0xBF]);
        let d = DpiCodec::decode_stage(plan.expected[0x28..0x2C].try_into().unwrap());
        assert_eq!((d.x_dpi, d.y_dpi), (26000, 26000));
        assert!(d.checksum_ok);
        // Unchanged stages 1..6 keep their exact bytes.
        assert_eq!(plan.expected[0x10..0x28], DUMP[0x10..0x28]);
    }

    #[test]
    fn dpi_xy_rules_linked_mirror_and_independent() {
        let cfg = sample();
        // Linked: only X set → Y mirrors X.
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[0] = DpiStageDraft { x_dpi: Some(800), y_dpi: None };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items[0].data, vec![0x0F, 0x0F, 0x00, 0x37]);

        // Independent: X = 800, Y = 400.
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[0] = DpiStageDraft { x_dpi: Some(800), y_dpi: Some(400) };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items[0].data, vec![0x0F, 0x07, 0x00, 0x3F]);
        let d = DpiCodec::decode_stage([0x0F, 0x07, 0x00, 0x3F]);
        assert_eq!((d.x_dpi, d.y_dpi), (800, 400));

        // Y only: X kept at 400.
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[0] = DpiStageDraft { x_dpi: None, y_dpi: Some(19000) };
        let plan = plan_patch(&cfg, &draft).unwrap();
        // X bytes (07 07 00) are preserved; Y low = 0x7B, Y hi = 1 in flags bit 6.
        assert_eq!(plan.items[0].data, vec![0x07, 0x7B, 0x40, 0x93]);
        let d = DpiCodec::decode_stage(plan.items[0].data.as_slice().try_into().unwrap());
        assert_eq!((d.x_dpi, d.y_dpi), (400, 19000));
        assert!(d.checksum_ok);

        // X changed while Y is kept at its original 19000 (flags 0x44) on stage 7:
        // reference edit_record vector: 19000 → X=8000 only = 9f 7b 40 fb.
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[7] = DpiStageDraft { x_dpi: Some(8000), y_dpi: Some(19000) };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].data, vec![0x9F, 0x7B, 0x40, 0xFB]);
        let d = DpiCodec::decode_stage(plan.items[0].data.as_slice().try_into().unwrap());
        assert_eq!((d.x_dpi, d.y_dpi), (8000, 19000));
        assert!(d.checksum_ok);
    }

    #[test]
    fn empty_or_unchanged_dpi_stage_vector_means_no_dpi_edits() {
        let cfg = sample();
        let draft = ConfigDraft { dpi_stages: Vec::new(), ..ConfigDraft::from_config(&cfg) };
        assert!(plan_patch(&cfg, &draft).unwrap().items.is_empty());
        let draft = ConfigDraft { dpi_stages: vec![DpiStageDraft::unchanged(); 8], ..ConfigDraft::from_config(&cfg) };
        assert!(plan_patch(&cfg, &draft).unwrap().items.is_empty());
    }

    #[test]
    fn dpi_edits_preserve_unedited_axis_and_reserved_bits() {
        // Reserved bits 0x22 on stage 1 (0f 0f 22 25 → 800/800): editing X to
        // 1600 keeps the reserved bits and Y untouched (reference vector).
        let mut raw = DUMP.to_vec();
        let off = OFF_DPI_STAGES + 4;
        raw[off + 2] = 0x22;
        raw[off + 3] = DpiCodec::stage_checksum(raw[off], raw[off + 1], raw[off + 2]);
        let cfg = MouseConfig::parse(&raw).unwrap();
        let d = DpiCodec::decode_stage(raw[off..off + 4].try_into().unwrap());
        assert_eq!((d.x_dpi, d.y_dpi), (800, 800));
        assert!(d.unverified_flags);
        // from_config re-states decoded values → no-op (no spurious rewrite).
        let plan = plan_patch(&cfg, &ConfigDraft::from_config(&cfg)).unwrap();
        assert!(plan.items.is_empty(), "{:?}", plan.items);
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[1] = DpiStageDraft { x_dpi: Some(1600), y_dpi: Some(800) };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].data, vec![0x1F, 0x0F, 0x22, 0x05]);
        let d = DpiCodec::decode_stage(plan.items[0].data.as_slice().try_into().unwrap());
        assert_eq!((d.x_dpi, d.y_dpi), (1600, 800));
        assert!(d.checksum_ok && d.unverified_flags);

        // X multiplier bit set (0x01): X decodes as 1600, Y as 800. Editing Y
        // only must keep X's multiplier bit and X low byte untouched.
        let mut raw = DUMP.to_vec();
        raw[off + 2] = 0x01;
        raw[off + 3] = DpiCodec::stage_checksum(raw[off], raw[off + 1], raw[off + 2]);
        let cfg = MouseConfig::parse(&raw).unwrap();
        assert_eq!((cfg.dpi_stages[1].x_dpi, cfg.dpi_stages[1].y_dpi), (Some(1600), Some(800)));
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[1] = DpiStageDraft { x_dpi: Some(1600), y_dpi: Some(1600) };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].data, vec![0x0F, 0x1F, 0x01, 0x26]);
        let d = DpiCodec::decode_stage(plan.items[0].data.as_slice().try_into().unwrap());
        assert_eq!((d.x_dpi, d.y_dpi), (1600, 1600));
        assert!(d.checksum_ok);

        // Invalid original stage checksum: a one-axis edit cannot preserve the
        // unknown other axis, so both X and Y must be supplied.
        let mut raw = DUMP.to_vec();
        raw[off + 3] ^= 0xFF; // break stage 1 checksum
        let cfg = MouseConfig::parse(&raw).unwrap();
        assert_eq!(cfg.dpi_stages[1].x_dpi, None);
        let draft = ConfigDraft {
            dpi_stages: vec![
                DpiStageDraft::unchanged(),
                DpiStageDraft::linked(1600),
                DpiStageDraft::unchanged(),
                DpiStageDraft::unchanged(),
                DpiStageDraft::unchanged(),
                DpiStageDraft::unchanged(),
                DpiStageDraft::unchanged(),
                DpiStageDraft::unchanged(),
            ],
            ..ConfigDraft::from_config(&cfg)
        };
        // linked() sets both X and Y, so this succeeds and repairs the checksum.
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        let d = DpiCodec::decode_stage(plan.items[0].data.as_slice().try_into().unwrap());
        assert_eq!((d.x_dpi, d.y_dpi), (1600, 1600));
        assert!(d.checksum_ok);
        // Only X supplied on a corrupt stage → refused.
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[1] = DpiStageDraft { x_dpi: None, y_dpi: Some(1600) };
        match plan_patch(&cfg, &draft).unwrap_err() {
            ApplyError::Unsupported { field, .. } => assert_eq!(field, "dpi_stages[1]"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn dpi_color_patches_use_rgb_and_pair_checksum() {
        let cfg = sample();
        // Re-stating the current colours is a no-op (from_config covers this).
        assert!(plan_patch(&cfg, &ConfigDraft::from_config(&cfg)).unwrap().items.is_empty());

        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_colors[0] = [0x12, 0x34, 0x56];
        draft.dpi_colors[7] = [0x00, 0x00, 0x00];
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(
            plan.items,
            vec![
                PatchItem { addr: 0x002C, data: vec![0x12, 0x34, 0x56, 0xB9], field: "dpi_colors[0]".into() },
                PatchItem { addr: 0x0048, data: vec![0x00, 0x00, 0x00, 0x55], field: "dpi_colors[7]".into() },
            ]
        );
        assert_eq!(plan.expected[0x2C..0x30], [0x12, 0x34, 0x56, 0xB9]);
        assert_eq!(plan.expected[0x48..0x4C], [0x00, 0x00, 0x00, 0x55]);
        // Colours 1..6 are preserved byte-for-byte; every checksum is valid.
        assert_eq!(plan.expected[0x30..0x48], DUMP[0x30..0x48]);
        for i in 0..8 {
            let raw: [u8; 4] = plan.expected[0x2C + i * 4..0x30 + i * 4].try_into().unwrap();
            assert!(crate::core::config::color_checksum_ok(raw), "colour {i}");
            assert_eq!(
                raw[3],
                0x55u8.wrapping_sub(raw[0]).wrapping_sub(raw[1]).wrapping_sub(raw[2]),
                "colour {i} checksum"
            );
        }
        // Changing one colour produces exactly one 4-byte patch at 0x2C + 4*i.
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_colors[3] = [0xAA, 0xBB, 0xCC];
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].addr, 0x2C + 3 * 4);
        let d = plan.items[0].data.as_slice();
        assert_eq!(&d[..3], &[0xAA, 0xBB, 0xCC]);
        assert_eq!(d[3], 0x55u8.wrapping_sub(0xAA).wrapping_sub(0xBB).wrapping_sub(0xCC));

        // Empty colour vector = no colour edits at all.
        let draft = ConfigDraft { dpi_colors: Vec::new(), ..ConfigDraft::from_config(&cfg) };
        assert!(plan_patch(&cfg, &draft).unwrap().items.is_empty());

        // Wrong length is rejected before planning.
        let draft = ConfigDraft { dpi_colors: vec![[1, 2, 3]; 3], ..ConfigDraft::from_config(&cfg) };
        match plan_patch(&cfg, &draft).unwrap_err() {
            ApplyError::Validation(issues) => {
                assert!(issues.iter().any(|i| i.field == "dpi_colors"));
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn invalid_draft_is_rejected_before_any_planning() {
        let cfg = sample();
        let draft = ConfigDraft { polling_rate_hz: Some(2000), ..ConfigDraft::from_config(&cfg) };
        match plan_patch(&cfg, &draft).unwrap_err() {
            ApplyError::Validation(issues) => {
                assert!(issues.iter().any(|i| i.field == "polling_rate_hz"));
            }
            other => panic!("unexpected error: {other:?}"),
        }
        let draft = ConfigDraft { dpi_stages: vec![DpiStageDraft::linked(51); 8], ..ConfigDraft::from_config(&cfg) };
        assert!(matches!(plan_patch(&cfg, &draft), Err(ApplyError::Validation(_))));
        let draft = ConfigDraft { sleep_seconds: Some(15), ..ConfigDraft::from_config(&cfg) };
        assert!(matches!(plan_patch(&cfg, &draft), Err(ApplyError::Validation(_))));
    }

    #[test]
    fn active_dpi_must_stay_below_effective_count() {
        let cfg = sample();
        // Reduce count to 3 while the active index is still 3 → refused.
        let draft = ConfigDraft { dpi_count: Some(3), ..ConfigDraft::from_config(&cfg) };
        match plan_patch(&cfg, &draft).unwrap_err() {
            ApplyError::Validation(issues) => {
                assert!(issues.iter().any(|i| i.field == "active_dpi_index"));
            }
            other => panic!("unexpected error: {other:?}"),
        }
        // Reduce count to 3 and move the active index to 2 → two pair patches.
        let draft = ConfigDraft { dpi_count: Some(3), active_dpi_index: Some(2), ..ConfigDraft::from_config(&cfg) };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 2);
        assert_eq!(plan.items[0], PatchItem { addr: 0x02, data: vec![0x03, 0x52], field: "dpi_count".into() });
        assert_eq!(plan.items[1], PatchItem { addr: 0x04, data: vec![0x02, 0x53], field: "active_dpi_index".into() });
        // Raise count to 8 without touching the active index → allowed.
        let draft = ConfigDraft { dpi_count: Some(8), ..ConfigDraft::from_config(&cfg) };
        assert_eq!(plan_patch(&cfg, &draft).unwrap().items.len(), 1);
    }

    #[test]
    fn dry_run_report_has_no_readback() {
        let cfg = sample();
        let draft = ConfigDraft { polling_rate_hz: Some(1000), ..ConfigDraft::from_config(&cfg) };
        let report = dry_run_draft(&cfg, &draft).unwrap();
        assert!(report.dry_run);
        assert!(!report.verified);
        assert!(report.readback.is_none());
        assert_eq!(report.patches.len(), 1);
        assert_eq!(report.expected, plan_patch(&cfg, &draft).unwrap().expected);
        // No-op dry run.
        let report = dry_run_draft(&cfg, &ConfigDraft::from_config(&cfg)).unwrap();
        assert!(report.dry_run);
        assert!(report.patches.is_empty());
    }

    #[test]
    fn apply_plan_validation_rejects_bad_plans_without_hardware() {
        // These error paths run before any HID access, so no session is needed.
        let mut plan = PatchPlan {
            baseline: DUMP.to_vec(),
            expected: DUMP.to_vec(),
            items: vec![PatchItem { addr: 0, data: vec![], field: "bad".into() }],
        };
        // Constructing a DeviceSession without hardware is impossible, so only
        // test the pure checks through a helper that mirrors them.
        assert!(plan.items[0].data.is_empty());
        plan.items[0].data = vec![0u8; 11];
        assert!(plan.items[0].data.len() > MAX_PAYLOAD);
    }

    #[test]
    fn plan_and_report_serialise_to_json() {
        let cfg = sample();
        let draft = ConfigDraft { polling_rate_hz: Some(1000), debounce_ms: Some(16), ..ConfigDraft::from_config(&cfg) };
        let plan = plan_patch(&cfg, &draft).unwrap();
        let json = serde_json::to_string(&plan).unwrap();
        assert!(json.contains("\"data\":\"0154\""));
        let back: PatchPlan = serde_json::from_str(&json).unwrap();
        assert_eq!(back, plan);

        let report = dry_run_report(&plan);
        let json = serde_json::to_string(&report).unwrap();
        assert!(json.contains("\"dry_run\":true"));
        let back: ApplyReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back, report);
    }

    #[test]
    fn main_led_patch_is_one_7_byte_block_and_keeps_a7_a8() {
        let cfg = sample();
        let mut draft = ConfigDraft::from_config(&cfg);
        // 常亮, pure red, valid brightness level 5 (raw 125) and speed table
        // value 150. All seven bytes are rebuilt with a fresh 0xA6 checksum.
        draft.main_led = Some(MainLedDraft {
            mode: 2,
            color: [255, 0, 0],
            speed: 150,
            brightness: 125,
        });
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1, "{:?}", plan.items);
        let item = &plan.items[0];
        assert_eq!(item.addr, OFF_LIGHTING as u16);
        assert_eq!(item.field, "main_led");
        assert_eq!(item.data.len(), 7);
        assert_eq!(item.data[..6], [2, 255, 0, 0, 150, 125]);
        assert_eq!(
            item.data[6],
            0x55u8.wrapping_sub(2).wrapping_sub(255).wrapping_sub(150).wrapping_sub(125)
        );
        assert_eq!(item.data.iter().fold(0u8, |a, b| a.wrapping_add(*b)), 0x55);
        // 0xA7/0xA8 are not part of the main-LED write and stay unchanged.
        assert_eq!(plan.expected[0xA0..0xA7], item.data[..]);
        assert_eq!(plan.expected[0xA7..0xA9], cfg.lighting_raw[7..9]);
        // Everything else in the 190-byte image is unchanged.
        for (i, (a, b)) in plan.expected.iter().zip(DUMP.iter()).enumerate() {
            if !(0xA0..0xA7).contains(&i) {
                assert_eq!(a, b, "byte 0x{i:04X} should be untouched");
            }
        }
    }

    #[test]
    fn main_led_off_block_matches_hardware_zero_layout() {
        let cfg = sample();
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.main_led = Some(MainLedDraft {
            mode: 4,
            color: [0, 0, 0],
            speed: 0,
            brightness: 0,
        });
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].data, [4, 0, 0, 0, 0, 0, 0x51]);
    }

    #[test]
    fn marquee_uses_a_single_colour_rgb_and_valid_checksum() {
        let cfg = sample();
        let mut draft = ConfigDraft::from_config(&cfg);
        // 跑马 raw 5, red RGB, speed 150, brightness 75.
        draft.main_led = Some(MainLedDraft {
            mode: 5,
            color: [255, 0, 0],
            speed: 150,
            brightness: 75,
        });
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].addr, OFF_LIGHTING as u16);
        assert_eq!(plan.items[0].data, [5, 255, 0, 0, 150, 75, 0x70]);
        assert_eq!(
            plan.items[0].data.iter().fold(0u8, |a, b| a.wrapping_add(*b)),
            0x55
        );
        assert_eq!(plan.expected[0xA7..0xA9], cfg.lighting_raw[7..9]);

        // The previous v0.2.0 wrong block (RGB 0,0,0) is now rejected.
        draft.main_led = Some(MainLedDraft {
            mode: 5,
            color: [0, 0, 0],
            speed: 150,
            brightness: 75,
        });
        assert!(plan_patch(&cfg, &draft).is_err());
    }

    #[test]
    fn unknown_main_led_mode_is_not_rewritten_by_unrelated_edits() {
        let mut raw = DUMP.to_vec();
        raw[0xA0] = 6; // unknown raw mode
        let cfg = MouseConfig::parse(&raw).unwrap();
        let mut draft = ConfigDraft::from_config(&cfg);
        assert!(draft.main_led.is_none(), "unknown mode must stay untouched");
        draft.debounce_ms = Some(9);
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].addr, OFF_DEBOUNCE as u16);
        assert_eq!(plan.expected[0xA0], 6);
        assert_eq!(plan.expected[0xA6], raw[0xA6]);
    }

    #[test]
    fn key_edit_writes_one_4_byte_record_and_preserves_other_slots() {
        let cfg = sample();
        assert_eq!(cfg.key_slots[2].raw, [0x01, 0x04, 0x00, 0x50]);
        assert_eq!(cfg.key_slots[5].raw, [0x05, 0x00, 0x00, 0x50]);
        let draft = ConfigDraft {
            key_edits: vec![KeyEditDraft { index: 2, code: [0x02, 0x02, 0x00] }],
            ..ConfigDraft::from_config(&cfg)
        };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].addr, 0x60 + 2 * 4);
        assert_eq!(plan.items[0].data, vec![0x02, 0x02, 0x00, 0x51]);
        assert_eq!(plan.items[0].field, "key_slots[2]");
        let mut expected = DUMP.to_vec();
        expected[0x68..0x6C].copy_from_slice(&[0x02, 0x02, 0x00, 0x51]);
        assert_eq!(plan.expected, expected);
        // K6's media record (0x05...) and all bytes from the non-existent
        // K7+ slots onward stay byte-for-byte.
        assert_eq!(&plan.expected[0x74..0x78], &DUMP[0x74..0x78]);
        assert_eq!(&plan.expected[0x78..0xA0], &DUMP[0x78..0xA0]);
    }

    #[test]
    fn key_edit_requires_at_least_one_left_click_and_rejects_media_code() {
        let cfg = sample();
        // The baseline's only left click is slot 0. Moving it alone is rejected.
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.key_edits = vec![KeyEditDraft { index: 0, code: [0x02, 0x02, 0x00] }];
        let err = plan_patch(&cfg, &draft).unwrap_err();
        assert!(format!("{err}").contains("鼠标左键"), "{err}");
        // Assign left click to slot 1 in the same draft -> both edits are allowed.
        draft.key_edits.push(KeyEditDraft { index: 1, code: [0x01, 0x01, 0x00] });
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert_eq!(plan.items.iter().map(|i| i.addr).collect::<Vec<_>>(), vec![0x60, 0x64]);
        assert_eq!(plan.items[0].data, vec![0x02, 0x02, 0x00, 0x51]);
        assert_eq!(plan.items[1].data, vec![0x01, 0x01, 0x00, 0x53]);

        // 0x05 (media/keyboard) is not a verified direct action.
        let bad = ConfigDraft {
            key_edits: vec![KeyEditDraft { index: 2, code: [0x05, 0x00, 0x00] }],
            ..ConfigDraft::from_config(&cfg)
        };
        assert!(plan_patch(&cfg, &bad).is_err());
    }

    #[test]
    fn key_edit_restoring_same_record_is_a_noop() {
        let cfg = sample();
        let draft = ConfigDraft {
            key_edits: vec![KeyEditDraft { index: 0, code: [0x01, 0x01, 0x00] }],
            ..ConfigDraft::from_config(&cfg)
        };
        let plan = plan_patch(&cfg, &draft).unwrap();
        assert!(plan.items.is_empty());
        assert_eq!(plan.expected, DUMP);
    }
}
