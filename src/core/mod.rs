//! Core device and protocol modules for G920 Studio.
//!
//! Layout:
//!
//! * [`protocol`] – pure JM03 packet encoder / decoder and command enum.
//! * [`dpi`] – PMW3395 DPI stage codec (`DpiCodec`).
//! * [`config`] – `MouseConfig` decoder, `ConfigDraft` editor and validation.
//! * [`hid`] – `DeviceSession` HID transport, battery / profile / EEPROM reads
//!   and the verified `write_eeprom` primitive.
//! * [`apply`] – pure `plan_patch` and the guarded `apply_draft` / `apply_plan`
//!   write pipeline with baseline check and post-write readback.
//!
//! Most callers only need the re-exports below:
//!
//! ```no_run
//! use g920_studio::core::{DeviceSession, ConfigDraft, plan_patch};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut session = DeviceSession::open()?;
//! let snapshot = session.read_snapshot()?;      // read-only
//! let mut draft = ConfigDraft::from_config(&snapshot.config);
//! draft.polling_rate_hz = Some(1000);
//! let plan = plan_patch(&snapshot.config, &draft)?;   // pure, no HID
//! println!("{} patch(es) would be written", plan.items.len());
//! // `session.apply_draft(&snapshot.config, &draft)?;` performs the writes
//! // only after re-checking the baseline and verifying the readback.
//! # Ok(())
//! # }
//! ```

pub mod apply;
pub mod config;
pub mod dpi;
pub mod hid;
pub mod protocol;

// --- protocol -------------------------------------------------------------
pub use protocol::{
    checksum, hex_spaced, is_event, is_response, parse_response, Command, ProtocolError, Request,
    Response, CHECKSUM_BASE, COMMAND_USAGE, COMMAND_USAGE_PAGE, EEPROM_CONFIG_BASE,
    EEPROM_CONFIG_LEN, MAX_PAYLOAD, NOTIFY_USAGE, NOTIFY_USAGE_PAGE, PACKET_SIZE, PID_WIRED,
    PID_WIRELESS, PRODUCT_ID_WIRED, PRODUCT_ID_WIRELESS, REPORT_ID_COMMAND, REPORT_ID_EVENT,
    REPORT_ID_RESPONSE, VENDOR_ID,
};

// --- dpi ------------------------------------------------------------------
pub use dpi::{
    DecodedDpiStage, DpiCode, DpiCodec, DpiError, DPI_MAX, DPI_MIN, DPI_STAGE_COUNT, DPI_STEP,
    FLAG_CODEC_MASK, FLAG_UNVERIFIED_MASK, FLAG_X_HIGH_MASK, FLAG_X_MULTIPLIER,
    FLAG_Y_HIGH_MASK, FLAG_Y_MULTIPLIER,
};

// --- config ---------------------------------------------------------------
pub use config::{
    color_checksum_ok, hex_bytes, hex_bytes_opt, hex_decode, hex_encode, key_action_for_code,
    key_checksum_ok, key_record_from_code, KEY_ACTIONS, KeyActionInfo, KeyEditDraft,
    main_led_brightness_level, main_led_brightness_raw, main_led_brightness_table,
    main_led_mode_has_speed, main_led_mode_is_multi, main_led_mode_is_on, main_led_mode_known,
    main_led_speed_level, main_led_speed_raw, main_led_speed_table, pair_from_value, pair_value,
    polling_code_to_hz, polling_hz_to_code, ConfigDraft, ConfigError, ConfigIssue, DpiColor,
    DpiStage, DpiStageDraft, KeySlot, MainLedDraft, MouseConfig, ValidationIssue,
    ALLOWED_LOD_MM, ALLOWED_POLLING_RATES, COLOR_COUNT, CONFIG_BASE, CONFIG_LEN, DPI_COUNT_MAX,
    DPI_EFFECT_LEN, KEY_COUNT, LIGHTING_LEN, MAIN_LED_BLOCK_LEN, MAIN_LED_BRIGHTNESS_FLOW,
    MAIN_LED_BRIGHTNESS_OTHER, MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL, MAIN_LED_DEFAULT_SINGLE_COLOR,
    MAIN_LED_DEFAULT_SPEED_LEVEL, MAIN_LED_MODE_OPTIONS, MAIN_LED_SPEED_FLOW, MAIN_LED_SPEED_OTHER,
    MAX_DEBOUNCE_MS, MAX_DPI_COUNT, MAX_SLEEP_SECONDS, MIN_DEBOUNCE_MS, OFF_ACTIVE_DPI,
    OFF_ANGLE_SNAP, OFF_COLORS, OFF_DEBOUNCE, OFF_DPI_COUNT, OFF_DPI_EFFECT, OFF_DPI_STAGES,
    OFF_KEYS, OFF_LED_OFF_MOVING, OFF_LIGHTING, OFF_LOD, OFF_MOTION_SYNC, OFF_POLLING, OFF_RIPPLE,
    OFF_SLEEP, OFF_TAIL, TAIL_LEN, WRITABLE_KEY_COUNT,
};

// --- hid ------------------------------------------------------------------
pub use hid::{
    frame_checksum, list_devices, read_snapshot, sha256_hex, BatteryInfo, DeviceSession,
    DeviceSnapshot, HidError, InterfaceInfo, DEFAULT_TIMEOUT_MS, DEFAULT_WRITE_TIMEOUT_MS,
    READ_SLICE_MS, WRITE_MAX_ATTEMPTS,
};

// --- apply ----------------------------------------------------------------
pub use apply::{
    apply_draft, apply_plan, dry_run_draft, dry_run_report, plan_patch, ApplyError, ApplyReport,
    PatchItem, PatchPlan, APPLY_SAFE_OFFSETS,
};
