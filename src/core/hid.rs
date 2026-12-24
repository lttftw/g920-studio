//! Hardware transport for the JM03 controller over HID.
//!
//! The original application uses two different HID collections:
//!
//! * command: `usage_page 0xFF02`, `usage 2` (`COL07`), 17-byte **feature**
//!   report id `0x08` – every request is sent with `HidD_SetFeature`;
//! * notification: `usage_page 0xFF01`, `usage 0` (`COL05`), 17-byte **input**
//!   report id `0x09` – all responses arrive here; `0x0A` input reports are
//!   unsolicited events and are ignored while waiting for a response.
//!
//! [`DeviceSession::open`] enumerates the interfaces with `hidapi`, selects the
//! command and notification collections by usage page **and** usage, and opens
//! both handles. The handles are closed again by `Drop` (the underlying
//! `HidDevice` calls `hid_close`).
//!
//! Only read-only commands are sent automatically. The sole write command is
//! `0x07` via [`DeviceSession::write_eeprom`], which always reads the target
//! range back and compares it byte-for-byte.

use std::fmt;
use std::time::{Duration, Instant};

use chrono::Local;
use hidapi::{DeviceInfo, HidApi, HidDevice};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::core::config::{
    hex_bytes, ConfigError, MouseConfig, CONFIG_BASE, CONFIG_LEN,
};
use crate::core::protocol::{
    checksum, Command, ProtocolError, Request, Response, MAX_PAYLOAD, PACKET_SIZE,
    COMMAND_USAGE, COMMAND_USAGE_PAGE, NOTIFY_USAGE, NOTIFY_USAGE_PAGE, PRODUCT_ID_WIRED,
    PRODUCT_ID_WIRELESS, REPORT_ID_EVENT, REPORT_ID_RESPONSE, VENDOR_ID,
};

/// Default per-command response timeout. Raised from 2000 ms in v0.1.5:
/// full-snapshot polling can catch the mouse while it is waking up / entering
/// sleep, and a single slow EEPROM chunk used to surface as a false
/// "disconnected" log. 4 s gives the device room to answer while the GUI's
/// poll classifier still turns sleep races into a sleeping state.
pub const DEFAULT_TIMEOUT_MS: u64 = 4000;
/// Response timeout for the write acknowledgement (EEPROM commit can be slow).
pub const DEFAULT_WRITE_TIMEOUT_MS: u64 = 2500;
/// Maximum length of one `read_timeout` slice while waiting for a response.
pub const READ_SLICE_MS: i32 = 200;
/// A write is attempted at most this many times; the second attempt only
/// happens when a readback proves the first one did not change the target.
pub const WRITE_MAX_ATTEMPTS: u8 = 2;
/// Maximum number of queued reports drained before sending a request.
const DRAIN_MAX_REPORTS: usize = 64;
/// Short read-only probe timeout used only to pick the active link when both
/// the wired (0xFA7B) and 2.4G receiver (0xFA7C) interface pairs are present.
const ACTIVE_LINK_PROBE_MS: u64 = 750;

/// Errors from the HID session, configuration parsing and write verification.
#[derive(Debug)]
pub enum HidError {
    /// Raw `hidapi` error.
    Hid(hidapi::HidError),
    /// `hidapi` error during a named operation.
    Transport { operation: &'static str, source: hidapi::HidError },
    /// No matching command / notification interface pair was found.
    NoDevice { detail: String },
    /// Opening one of the two collections failed.
    InterfaceOpen { interface: &'static str, source: hidapi::HidError },
    /// Protocol-level validation failure.
    Protocol(ProtocolError),
    /// Configuration parsing failure.
    Config(ConfigError),
    /// No response with the expected command (and address/length for EEPROM
    /// reads) arrived before the timeout.
    Timeout { cmd: Command, addr: u16, timeout_ms: u64 },
    /// A report with an unexpected size / report id arrived.
    UnexpectedReport { raw: Vec<u8> },
    /// A response was well-formed but did not carry enough data.
    MalformedData { what: &'static str, raw: Vec<u8> },
    /// The device answered with a non-zero status byte.
    DeviceStatus { cmd: Command, status: u8, raw: [u8; PACKET_SIZE] },
    /// A write was acknowledged (or timed out) but the readback differed.
    ReadbackMismatch { addr: u16, expected: Vec<u8>, actual: Vec<u8> },
    /// A caller supplied an invalid length / range.
    InvalidArgument(String),
}

impl fmt::Display for HidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HidError::Hid(e) => write!(f, "hidapi error: {e}"),
            HidError::Transport { operation, source } => {
                write!(f, "HID {operation} failed: {source}")
            }
            HidError::NoDevice { detail } => write!(
                f,
                "no usable XST G920PRO / JM03 interface pair found (VID 0x{VENDOR_ID:04X}, PID 0x{PRODUCT_ID_WIRELESS:04X}/0x{PRODUCT_ID_WIRED:04X}): {detail}"
            ),
            HidError::InterfaceOpen { interface, source } => {
                write!(f, "failed to open {interface}: {source}")
            }
            HidError::Protocol(e) => write!(f, "protocol error: {e}"),
            HidError::Config(e) => write!(f, "configuration error: {e}"),
            HidError::Timeout { cmd, addr, timeout_ms } => write!(
                f,
                "no response to {cmd} at 0x{addr:04X} within {timeout_ms} ms"
            ),
            HidError::UnexpectedReport { raw } => {
                write!(f, "unexpected HID report ({} bytes): {:02x?}", raw.len(), raw)
            }
            HidError::MalformedData { what, raw } => write!(
                f,
                "malformed response for {what}: {}",
                raw.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
            ),
            HidError::DeviceStatus { cmd, status, raw } => write!(
                f,
                "device rejected {cmd} with status 0x{status:02X} (frame {:02x?})",
                raw
            ),
            HidError::ReadbackMismatch { addr, expected, actual } => write!(
                f,
                "EEPROM write verification failed at 0x{addr:04X}: wrote [{}], read back [{}]",
                expected.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
                actual.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
            ),
            HidError::InvalidArgument(msg) => write!(f, "invalid argument: {msg}"),
        }
    }
}

impl std::error::Error for HidError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            HidError::Hid(e) | HidError::Transport { source: e, .. } | HidError::InterfaceOpen { source: e, .. } => {
                Some(e)
            }
            HidError::Protocol(e) => Some(e),
            HidError::Config(e) => Some(e),
            _ => None,
        }
    }
}

impl From<hidapi::HidError> for HidError {
    fn from(e: hidapi::HidError) -> Self {
        HidError::Hid(e)
    }
}

impl From<ProtocolError> for HidError {
    fn from(e: ProtocolError) -> Self {
        HidError::Protocol(e)
    }
}

impl From<ConfigError> for HidError {
    fn from(e: ConfigError) -> Self {
        HidError::Config(e)
    }
}

/// Metadata for one HID interface exposed by the receiver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceInfo {
    /// USB vendor id.
    pub vendor_id: u16,
    /// USB product id.
    pub product_id: u16,
    /// HID usage page.
    pub usage_page: u16,
    /// HID usage.
    pub usage: u16,
    /// HID interface number.
    pub interface_number: i32,
    /// Device interface path (for display / diagnostics).
    pub path: String,
    /// Product string, if available.
    pub product_string: Option<String>,
    /// Manufacturer string, if available.
    pub manufacturer_string: Option<String>,
    /// Serial number, if available.
    pub serial_number: Option<String>,
    /// Device release number.
    pub release_number: u16,
}

impl InterfaceInfo {
    fn from_device_info(info: &DeviceInfo) -> Self {
        InterfaceInfo {
            vendor_id: info.vendor_id(),
            product_id: info.product_id(),
            usage_page: info.usage_page(),
            usage: info.usage(),
            interface_number: info.interface_number(),
            path: info.path().to_string_lossy().into_owned(),
            product_string: info.product_string().map(str::to_string),
            manufacturer_string: info.manufacturer_string().map(str::to_string),
            serial_number: info.serial_number().map(str::to_string),
            release_number: info.release_number(),
        }
    }

    /// Whether this is the JM03 command (feature report) collection.
    pub fn is_command(&self) -> bool {
        self.vendor_id == VENDOR_ID
            && matches!(self.product_id, PRODUCT_ID_WIRELESS | PRODUCT_ID_WIRED)
            && self.usage_page == COMMAND_USAGE_PAGE
            && self.usage == COMMAND_USAGE
    }

    /// Whether this is the JM03 notification (input report) collection.
    pub fn is_notify(&self) -> bool {
        self.vendor_id == VENDOR_ID
            && matches!(self.product_id, PRODUCT_ID_WIRELESS | PRODUCT_ID_WIRED)
            && self.usage_page == NOTIFY_USAGE_PAGE
            && self.usage == NOTIFY_USAGE
    }

    /// Role label for CLI / diagnostics.
    pub fn role(&self) -> &'static str {
        if self.is_command() {
            "command"
        } else if self.is_notify() {
            "notify"
        } else {
            "other"
        }
    }
}

/// Enumerate all HID interfaces of the receiver family (`25A7:FA7C` /
/// `25A7:FA7B`), regardless of usage page.
///
/// Read-only: this only asks hidapi for the device list.
pub fn list_devices() -> Result<Vec<InterfaceInfo>, HidError> {
    let api = HidApi::new().map_err(HidError::Hid)?;
    Ok(api
        .device_list()
        .filter(|d| d.vendor_id() == VENDOR_ID && matches!(d.product_id(), PRODUCT_ID_WIRELESS | PRODUCT_ID_WIRED))
        .map(InterfaceInfo::from_device_info)
        .collect())
}

/// Battery reading from command `0x04`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryInfo {
    /// Battery percentage (`data[0]`), as reported by the device.
    pub percent: u8,
    /// Charging flag (`data[1] != 0`).
    pub charging: bool,
}

/// A complete read-only snapshot of the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSnapshot {
    /// Local capture timestamp (RFC 3339).
    pub captured_at: String,
    /// USB vendor id (`0x25A7`).
    pub vendor_id: u16,
    /// USB product id (`0xFA7C` wireless or `0xFA7B` wired).
    pub product_id: u16,
    /// Product string, if the HID stack exposes one.
    pub product_string: Option<String>,
    /// Manufacturer string, if the HID stack exposes one.
    pub manufacturer_string: Option<String>,
    /// The command collection that was opened.
    pub command_interface: InterfaceInfo,
    /// The notification collection that was opened.
    pub notify_interface: InterfaceInfo,
    /// `true` when command `0x03` reported online (`data[0] == 1`).
    pub connected: bool,
    /// Battery reading.
    pub battery: BatteryInfo,
    /// Current profile index (`0x0E`, 0-based).
    pub profile: u8,
    /// The exact 190-byte EEPROM dump (`0x0000..=0x00BD`), hex in JSON.
    #[serde(with = "hex_bytes")]
    pub eeprom: Vec<u8>,
    /// SHA-256 of [`DeviceSnapshot::eeprom`] (lower-case hex).
    pub eeprom_sha256: String,
    /// Decoded configuration.
    pub config: MouseConfig,
    /// Non-fatal warnings (e.g. disconnected link, config issues).
    pub warnings: Vec<String>,
}

/// An open command + notification handle pair.
///
/// The struct is `Send`: handles can be moved to a worker thread, but are not
/// `Sync` and should be used from one thread at a time. Dropping the session
/// closes both HID handles.
pub struct DeviceSession {
    cmd: HidDevice,
    notify: HidDevice,
    command_interface: InterfaceInfo,
    notify_interface: InterfaceInfo,
    timeout_ms: u64,
    write_timeout_ms: u64,
}

impl fmt::Debug for DeviceSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceSession")
            .field("product_id", &self.command_interface.product_id)
            .field("command_interface", &self.command_interface.path)
            .field("notify_interface", &self.notify_interface.path)
            .field("timeout_ms", &self.timeout_ms)
            .field("write_timeout_ms", &self.write_timeout_ms)
            .finish()
    }
}

impl DeviceSession {
    /// Enumerate HID interfaces and open the command (`0xFF02 / usage 2`) and
    /// notification (`0xFF01 / usage 0`) collections of the same receiver.
    ///
    /// A mouse plugged in with a data cable enumerates as the wired PID
    /// (`0xFA7B`) **while the 2.4G receiver remains present as `0xFA7C`**. An
    /// idle receiver answers no commands, so blindly preferring `0xFA7C`
    /// makes the app flap between "connected" and "no response" after the
    /// cable is attached.
    ///
    /// Therefore, when both PIDs expose a complete command+notify pair, both
    /// are opened and each gets one short read-only `0x03` probe (750 ms);
    /// the wired link is tried first and the first link reporting
    /// `connected == true` wins. A responsive `connected == false` link is
    /// kept as fallback. When only one pair is present, no probe is sent.
    /// Interfaces are chosen by usage page **and** usage, never by VID/PID
    /// alone.
    pub fn open() -> Result<Self, HidError> {
        let api = HidApi::new().map_err(HidError::Hid)?;
        let mut detail = String::new();
        let mut opened: Vec<(u16, DeviceSession)> = Vec::new();

        // Wired first: when a data cable is attached it is the live link.
        for pid in [PRODUCT_ID_WIRED, PRODUCT_ID_WIRELESS] {
            if let Some(session) = Self::open_pair(&api, pid, &mut detail) {
                opened.push((pid, session));
            }
        }

        match opened.len() {
            0 => {
                if detail.is_empty() {
                    detail.push_str("no 25A7:FA7C or 25A7:FA7B HID interface is present");
                }
                Err(HidError::NoDevice { detail })
            }
            1 => Ok(opened.remove(0).1),
            _ => {
                // Both links are enumerated. Pick the one that actually
                // answers a read-only 0x03 probe. This is the plug-in case:
                // the cable makes FA7B live while the idle FA7C receiver is
                // still listed and would otherwise time out.
                let mut fallback: Option<DeviceSession> = None;
                let mut probe_errors: Vec<String> = Vec::new();
                for (pid, mut session) in opened {
                    session.set_timeout_ms(ACTIVE_LINK_PROBE_MS);
                    match session.read_connect_status() {
                        Ok(true) => {
                            session.set_timeout_ms(DEFAULT_TIMEOUT_MS);
                            return Ok(session);
                        }
                        Ok(false) => {
                            session.set_timeout_ms(DEFAULT_TIMEOUT_MS);
                            if fallback.is_none() {
                                fallback = Some(session);
                            }
                        }
                        Err(err) => probe_errors.push(format!("PID 0x{pid:04X}: {err}")),
                    }
                }
                if let Some(session) = fallback {
                    return Ok(session);
                }
                if !detail.is_empty() {
                    detail.push(' ');
                }
                detail.push_str(&format!(
                    "both wired (0xFA7B) and 2.4G (0xFA7C) interface pairs are present, but none answered the read-only 0x03 probe: {}",
                    probe_errors.join("; ")
                ));
                Err(HidError::NoDevice { detail })
            }
        }
    }

    /// Build a session for one PID if it exposes both required collections.
    fn open_pair(api: &HidApi, pid: u16, detail: &mut String) -> Option<Self> {
        let candidates: Vec<&DeviceInfo> = api
            .device_list()
            .filter(|d| d.vendor_id() == VENDOR_ID && d.product_id() == pid)
            .collect();
        if candidates.is_empty() {
            detail.push_str(&format!("PID 0x{pid:04X}: not present; "));
            return None;
        }
        let command = candidates.iter().find(|d| {
            d.usage_page() == COMMAND_USAGE_PAGE && d.usage() == COMMAND_USAGE
        });
        let notify = candidates
            .iter()
            .find(|d| d.usage_page() == NOTIFY_USAGE_PAGE && d.usage() == NOTIFY_USAGE);
        let (command, notify) = match (command, notify) {
            (Some(c), Some(n)) => (c, n),
            _ => {
                detail.push_str(&format!(
                    "PID 0x{pid:04X}: {} interface(s), command(0xFF02/2)={}, notify(0xFF01/0)={}; ",
                    candidates.len(),
                    command.is_some(),
                    notify.is_some()
                ));
                return None;
            }
        };
        let command_interface = InterfaceInfo::from_device_info(command);
        let notify_interface = InterfaceInfo::from_device_info(notify);
        let cmd = match api.open_path(command.path()) {
            Ok(handle) => handle,
            Err(source) => {
                detail.push_str(&format!(
                    "PID 0x{pid:04X}: failed to open command collection: {source}; "
                ));
                return None;
            }
        };
        let notify_handle = match api.open_path(notify.path()) {
            Ok(handle) => handle,
            Err(source) => {
                detail.push_str(&format!(
                    "PID 0x{pid:04X}: failed to open notification collection: {source}; "
                ));
                return None;
            }
        };
        Some(DeviceSession {
            cmd,
            notify: notify_handle,
            command_interface,
            notify_interface,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            write_timeout_ms: DEFAULT_WRITE_TIMEOUT_MS,
        })
    }

    /// The command collection that was opened.
    pub fn command_interface(&self) -> &InterfaceInfo {
        &self.command_interface
    }

    /// The notification collection that was opened.
    pub fn notify_interface(&self) -> &InterfaceInfo {
        &self.notify_interface
    }

    /// Response timeout for normal requests, in milliseconds.
    pub fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    /// Set the response timeout for normal requests (minimum 50 ms).
    pub fn set_timeout_ms(&mut self, timeout_ms: u64) {
        self.timeout_ms = timeout_ms.max(50);
    }

    /// Response timeout for the write acknowledgement, in milliseconds.
    pub fn write_timeout_ms(&self) -> u64 {
        self.write_timeout_ms
    }

    /// Set the write-acknowledgement timeout (minimum 50 ms).
    pub fn set_write_timeout_ms(&mut self, timeout_ms: u64) {
        self.write_timeout_ms = timeout_ms.max(50);
    }

    /// Explicitly close both handles. Equivalent to dropping the session.
    pub fn close(self) {
        drop(self);
    }

    /// Drain queued notification reports so stale responses are less likely to
    /// be mistaken for the answer to the next request. Uses short positive
    /// timeouts (never a zero timeout: hidapi's Windows backend treats zero
    /// inconsistently).
    fn drain_input(&self) {
        let mut buf = [0u8; 64];
        for _ in 0..DRAIN_MAX_REPORTS {
            match self.notify.read_timeout(&mut buf, 1) {
                Ok(0) => break,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    }

    /// Send one request and wait for the matching response.
    ///
    /// * `0x0A` event reports are ignored.
    /// * Responses with a different command are ignored (stale answers).
    /// * For EEPROM reads, responses whose echoed address/length differ are
    ///   ignored as stale.
    /// * For EEPROM writes only the echoed command and `status == 0` are
    ///   required; the echoed address/length of a write acknowledgement have
    ///   not been observed on hardware. Actual success is decided by the
    ///   readback in [`DeviceSession::write_eeprom`].
    /// * A valid response with a non-zero status is returned as
    ///   [`HidError::DeviceStatus`].
    fn send_request(&self, request: &Request, timeout_ms: u64) -> Result<Response, HidError> {
        let packet = request.to_bytes();
        self.drain_input();
        self.cmd.send_feature_report(&packet).map_err(|source| HidError::Transport {
            operation: "send_feature_report",
            source,
        })?;

        let started = Instant::now();
        let deadline = started + Duration::from_millis(timeout_ms);
        let mut buf = [0u8; 64];

        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let remaining = deadline.saturating_duration_since(now);
            let slice = remaining.as_millis().clamp(1, READ_SLICE_MS as u128) as i32;
            let n = self.notify.read_timeout(&mut buf, slice).map_err(|source| {
                HidError::Transport { operation: "read_timeout", source }
            })?;
            if n == 0 {
                continue;
            }
            let frame = &buf[..n];

            // The notification collection also carries 17-byte 0x0A events.
            if frame.first() == Some(&REPORT_ID_EVENT) {
                if n != PACKET_SIZE {
                    return Err(HidError::UnexpectedReport { raw: frame.to_vec() });
                }
                continue;
            }
            if frame.first() != Some(&REPORT_ID_RESPONSE) {
                // Not a response at all (e.g. a report from another report id).
                continue;
            }
            if n != PACKET_SIZE {
                return Err(HidError::UnexpectedReport { raw: frame.to_vec() });
            }
            if frame[1] != request.cmd.code() {
                // Stale or unrelated response.
                continue;
            }
            let response = Response::decode(frame)?;

            if request.cmd == Command::ReadEeprom
                && (response.addr != request.addr || response.length != request.length)
            {
                // Stale response to a different read; keep waiting.
                continue;
            }
            if response.status != 0 {
                return Err(HidError::DeviceStatus {
                    cmd: response.cmd,
                    status: response.status,
                    raw: response.raw,
                });
            }
            return Ok(response);
        }

        Err(HidError::Timeout {
            cmd: request.cmd,
            addr: request.addr,
            timeout_ms,
        })
    }

    /// `0x03` connection status. Returns `true` only for `data[0] == 1`.
    pub fn read_connect_status(&mut self) -> Result<bool, HidError> {
        let response = self.send_request(&Request::connect_status(), self.timeout_ms)?;
        let data = response.payload();
        let online = *data.first().ok_or_else(|| HidError::MalformedData {
            what: "connect status",
            raw: response.raw.to_vec(),
        })?;
        Ok(online == 1)
    }

    /// `0x04` battery percentage and charging flag.
    pub fn read_battery(&mut self) -> Result<BatteryInfo, HidError> {
        let response = self.send_request(&Request::battery(), self.timeout_ms)?;
        let data = response.payload();
        if data.len() < 2 {
            return Err(HidError::MalformedData {
                what: "battery (expected at least 2 data bytes)",
                raw: response.raw.to_vec(),
            });
        }
        Ok(BatteryInfo { percent: data[0], charging: data[1] != 0 })
    }

    /// `0x0E` current profile index (0-based).
    pub fn read_current_profile(&mut self) -> Result<u8, HidError> {
        let response = self.send_request(&Request::current_profile(), self.timeout_ms)?;
        let data = response.payload();
        let profile = *data.first().ok_or_else(|| HidError::MalformedData {
            what: "current profile",
            raw: response.raw.to_vec(),
        })?;
        Ok(profile)
    }

    /// `0x08` read `len` EEPROM bytes starting at `addr`, in <=10-byte chunks.
    ///
    /// Read-only. Each chunk response is checked for status 0, echoed address,
    /// echoed length and checksum.
    pub fn read_eeprom(&mut self, addr: u16, len: usize) -> Result<Vec<u8>, HidError> {
        if len == 0 {
            return Err(HidError::InvalidArgument("EEPROM read length must be >= 1".into()));
        }
        if addr as usize + len > 0x1_0000 {
            return Err(HidError::InvalidArgument(format!(
                "EEPROM range 0x{addr:04X} + {len} bytes exceeds 0xFFFF"
            )));
        }
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let chunk_len = (len - out.len()).min(MAX_PAYLOAD);
            let chunk_addr = addr + out.len() as u16;
            let request = Request::read_eeprom(chunk_addr, chunk_len as u8)?;
            let response = self.send_request(&request, self.timeout_ms)?;
            if response.addr != chunk_addr || response.length as usize != chunk_len {
                return Err(HidError::Protocol(ProtocolError::FieldMismatch {
                    field: "addr/len",
                    expected: ((chunk_addr as u32) << 8) | chunk_len as u32,
                    actual: ((response.addr as u32) << 8) | response.length as u32,
                }));
            }
            let data = response.payload();
            if data.len() != chunk_len {
                return Err(HidError::MalformedData {
                    what: "EEPROM read",
                    raw: response.raw.to_vec(),
                });
            }
            out.extend_from_slice(data);
        }
        Ok(out)
    }

    /// Read the decoded 190-byte configuration window (`0x0000..=0x00BD`).
    pub fn read_config(&mut self) -> Result<Vec<u8>, HidError> {
        self.read_eeprom(CONFIG_BASE, CONFIG_LEN)
    }

    /// `0x07` write `data` to `addr`, then read the same range back and compare
    /// it byte-for-byte with what was written.
    ///
    /// Safety properties:
    ///
    /// * `data` must be 1..=10 bytes and the range must fit the 16-bit EEPROM.
    /// * A write is sent at most [`WRITE_MAX_ATTEMPTS`] (2) times, and only
    ///   when the readback showed the target still does **not** contain the
    ///   requested bytes — so a delayed-but-successful write is never repeated.
    /// * A non-zero device status is returned immediately
    ///   ([`HidError::DeviceStatus`]) and never retried.
    /// * A timeout / transport error is resolved by reading the target range:
    ///   if the bytes landed the write counts as successful, otherwise it is
    ///   reported as an error.
    /// * If after the final attempt the target does not contain `data`, the
    ///   error is [`HidError::ReadbackMismatch`] (or the last transport error).
    pub fn write_eeprom(&mut self, addr: u16, data: &[u8]) -> Result<(), HidError> {
        if data.is_empty() || data.len() > MAX_PAYLOAD {
            return Err(HidError::InvalidArgument(format!(
                "EEPROM write length must be 1..={MAX_PAYLOAD}, got {}",
                data.len()
            )));
        }
        if addr as usize + data.len() > 0x1_0000 {
            return Err(HidError::InvalidArgument(format!(
                "EEPROM range 0x{addr:04X} + {} bytes exceeds 0xFFFF",
                data.len()
            )));
        }
        let request = Request::write_eeprom(addr, data)?;
        let mut last_error: Option<HidError> = None;

        for _attempt in 0..WRITE_MAX_ATTEMPTS {
            let ack_error = match self.send_request(&request, self.write_timeout_ms) {
                Ok(_) => None,
                Err(e @ HidError::DeviceStatus { .. }) => return Err(e),
                Err(e) => Some(e),
            };

            // Whether or not the acknowledgement arrived, the EEPROM is the
            // source of truth.
            match self.read_eeprom(addr, data.len()) {
                Ok(actual) => {
                    if actual.as_slice() == data {
                        return Ok(());
                    }
                    last_error = Some(HidError::ReadbackMismatch {
                        addr,
                        expected: data.to_vec(),
                        actual,
                    });
                }
                Err(read_error) => {
                    last_error = Some(ack_error.unwrap_or(read_error));
                }
            }
        }

        Err(last_error.unwrap_or_else(|| {
            HidError::InvalidArgument("EEPROM write verification failed".into())
        }))
    }

    /// Read connection, battery, profile and the full configuration EEPROM in
    /// one open session. Read-only.
    pub fn read_snapshot(&mut self) -> Result<DeviceSnapshot, HidError> {
        let connected = self.read_connect_status()?;
        let battery = self.read_battery()?;
        let profile = self.read_current_profile()?;
        let eeprom = self.read_config()?;
        let config = MouseConfig::parse(&eeprom)?;
        let eeprom_sha256 = sha256_hex(&eeprom);

        let mut warnings = Vec::new();
        if !connected {
            warnings.push("device reports link status != online (cmd 0x03 data[0] != 1)".to_string());
        }
        if battery.percent > 100 {
            warnings.push(format!(
                "battery percentage {} is outside 0..=100; value kept as reported",
                battery.percent
            ));
        }
        if !config.issues.is_empty() {
            warnings.push(format!(
                "configuration decoded with {} issue(s); raw dump preserved",
                config.issues.len()
            ));
        }

        Ok(DeviceSnapshot {
            captured_at: Local::now().to_rfc3339(),
            vendor_id: self.command_interface.vendor_id,
            product_id: self.command_interface.product_id,
            product_string: self.command_interface.product_string.clone(),
            manufacturer_string: self.command_interface.manufacturer_string.clone(),
            command_interface: self.command_interface.clone(),
            notify_interface: self.notify_interface.clone(),
            connected,
            battery,
            profile,
            eeprom,
            eeprom_sha256,
            config,
            warnings,
        })
    }
}

/// Open a session, read a full snapshot, and close the handles again.
pub fn read_snapshot() -> Result<DeviceSnapshot, HidError> {
    let mut session = DeviceSession::open()?;
    session.read_snapshot()
}

/// Lower-case SHA-256 hex digest.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// A response-frame sanity check used by diagnostics: computes the checksum
/// byte a 17-byte frame would need.
pub fn frame_checksum(frame: &[u8; PACKET_SIZE]) -> u8 {
    checksum(&frame[..16])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn _assert_send<T: Send>() {}

    #[test]
    fn session_and_snapshot_types_are_send() {
        _assert_send::<DeviceSession>();
        _assert_send::<DeviceSnapshot>();
        _assert_send::<HidError>();
    }

    #[test]
    fn sha256_of_the_fixture_matches_the_report() {
        const DUMP: &[u8] = include_bytes!("../../tests/fixtures/eeprom_0x0000_0x00bd.bin");
        assert_eq!(
            sha256_hex(DUMP),
            "f981456884771d05b7ec2e4e3f0a09310694f1a583a19f50f212f6626da91c65"
        );
    }

    #[test]
    fn interface_role_matching_uses_usage_page_and_usage() {
        let base = InterfaceInfo {
            vendor_id: VENDOR_ID,
            product_id: PRODUCT_ID_WIRELESS,
            usage_page: COMMAND_USAGE_PAGE,
            usage: COMMAND_USAGE,
            interface_number: 1,
            path: "x".into(),
            product_string: None,
            manufacturer_string: None,
            serial_number: None,
            release_number: 0,
        };
        assert!(base.is_command());
        assert!(!base.is_notify());
        assert_eq!(base.role(), "command");
        let mut notify = base.clone();
        notify.usage_page = NOTIFY_USAGE_PAGE;
        notify.usage = NOTIFY_USAGE;
        assert!(notify.is_notify());
        assert!(!notify.is_command());
        assert_eq!(notify.role(), "notify");
        // Same VID/PID but wrong usage page must not be accepted.
        let mut wrong = base.clone();
        wrong.usage_page = 0xFF04;
        assert!(!wrong.is_command());
        assert!(!wrong.is_notify());
        assert_eq!(wrong.role(), "other");
        // Wrong usage on the right page must not be accepted either.
        let mut wrong_usage = base.clone();
        wrong_usage.usage = 0;
        assert!(!wrong_usage.is_command());
        // Wired PID is accepted.
        let mut wired = base.clone();
        wired.product_id = PRODUCT_ID_WIRED;
        assert!(wired.is_command());
    }

    #[test]
    fn write_eeprom_rejects_bad_arguments_before_touching_hid() {
        // These checks happen before any hidapi call, so a session cannot be
        // constructed here without hardware. Exercise the shared validation
        // through Request instead (same limits).
        assert!(Request::write_eeprom(0, &[]).is_err());
        assert!(Request::write_eeprom(0, &[0u8; 11]).is_err());
        assert!(Request::write_eeprom(0xFFF8, &[0u8; 9]).is_err());
    }
}
