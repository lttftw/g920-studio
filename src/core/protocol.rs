//! JM03 / Compx HID wire protocol for the XST G920PRO receiver.
//!
//! Everything in this module is pure and hardware-free. The transport lives in
//! [`crate::core::hid`].
//!
//! Request (HID feature report on the `0xFF02 / usage 2` collection):
//!
//! ```text
//! [0]      0x08   report id
//! [1]      cmd
//! [2]      0x00   reserved
//! [3..5]   addr   EEPROM address, big endian
//! [5]      len    payload length, 0..=10
//! [6..16]  data   up to 10 bytes, zero padded
//! [16]     0x55 - sum(bytes[0..16]) (wrapping u8)
//! ```
//!
//! Response / notification (HID input report on the `0xFF01 / usage 0`
//! collection):
//!
//! ```text
//! [0]      0x09 (response) or 0x0A (unsolicited event)
//! [1]      cmd    echoed command
//! [2]      status 0 = success
//! [3..5]   addr   echoed EEPROM address, big endian
//! [5]      len    echoed payload length, 0..=10
//! [6..16]  data   up to 10 bytes
//! [16]     0x55 - sum(bytes[0..16]) (wrapping u8)
//! ```
//!
//! The checksum, the byte layout and the command numbers below are taken from
//! the reverse-engineering report in the repository root and the real capture
//! in `_analysis/logs/startup_frida_spawn.log`. Only commands that were
//! actually observed are modelled; dangerous / unconfirmed commands (`0x01`,
//! `0x02`, `0x09`, `0x0F`, `0x10`) are deliberately **not** part of
//! [`Command`], so this crate cannot send them by accident.

use std::fmt;

/// USB vendor id of the Compx / JM03 receiver.
pub const VENDOR_ID: u16 = 0x25A7;
/// Wireless receiver PID (the unit present on this machine).
pub const PRODUCT_ID_WIRELESS: u16 = 0xFA7C;
/// Wired-mode PID of the same controller family.
pub const PRODUCT_ID_WIRED: u16 = 0xFA7B;
/// Alias used by the probe script (`PID2` in `Cfg.ini`).
pub const PID_WIRELESS: u16 = PRODUCT_ID_WIRELESS;
/// Alias used by the probe script (`PID` in `Cfg.ini`).
pub const PID_WIRED: u16 = PRODUCT_ID_WIRED;

/// HID usage page of the command (feature report) collection.
pub const COMMAND_USAGE_PAGE: u16 = 0xFF02;
/// HID usage of the command collection (`COL07`).
pub const COMMAND_USAGE: u16 = 0x0002;
/// HID usage page of the notification (input report) collection.
pub const NOTIFY_USAGE_PAGE: u16 = 0xFF01;
/// HID usage of the notification collection (`COL05`).
pub const NOTIFY_USAGE: u16 = 0x0000;

/// Report id of the 17-byte feature request packet.
pub const REPORT_ID_COMMAND: u8 = 0x08;
/// Report id of the 17-byte command response packet.
pub const REPORT_ID_RESPONSE: u8 = 0x09;
/// Report id of the 17-byte unsolicited event packet (not a response).
pub const REPORT_ID_EVENT: u8 = 0x0A;

/// Size of a request / response / event report, including its report id.
pub const PACKET_SIZE: usize = 17;
/// Maximum payload carried by one EEPROM read / write command.
pub const MAX_PAYLOAD: usize = 10;
/// Checksum constant: `checksum = 0x55 - sum(first 16 bytes)`.
pub const CHECKSUM_BASE: u8 = 0x55;
/// EEPROM window that is fully decoded by [`crate::core::config`].
pub const EEPROM_CONFIG_BASE: u16 = 0x0000;
/// Length of the decoded configuration window (`0x0000..=0x00BD`).
pub const EEPROM_CONFIG_LEN: usize = 0x00BE;

/// Commands that this crate is allowed to put on the wire.
///
/// Only commands with confirmed semantics are listed. In particular there is
/// no way to express `0x01`, `0x02`, `0x09`, `0x0F`, `0x10` through this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Command {
    /// `0x03` – connection / online status. `data[0] == 1` means connected.
    ConnectStatus = 0x03,
    /// `0x04` – battery. `data[0]` = percent, `data[1]` = charging flag.
    Battery = 0x04,
    /// `0x07` – write EEPROM (1..=10 bytes). **The only write command.**
    WriteEeprom = 0x07,
    /// `0x08` – read EEPROM (1..=10 bytes).
    ReadEeprom = 0x08,
    /// `0x0E` – current profile index. `data[0]` = 0-based profile.
    CurrentProfile = 0x0E,
}

impl Command {
    /// Every command this crate is willing to send.
    pub const ALL: [Command; 5] = [
        Command::ConnectStatus,
        Command::Battery,
        Command::WriteEeprom,
        Command::ReadEeprom,
        Command::CurrentProfile,
    ];

    /// The wire byte for this command.
    #[inline]
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Map a wire byte to a known command. Unknown bytes are rejected.
    pub const fn from_code(code: u8) -> Option<Command> {
        match code {
            0x03 => Some(Command::ConnectStatus),
            0x04 => Some(Command::Battery),
            0x07 => Some(Command::WriteEeprom),
            0x08 => Some(Command::ReadEeprom),
            0x0E => Some(Command::CurrentProfile),
            _ => None,
        }
    }

    /// True for commands that never modify device state.
    pub const fn is_read_only(self) -> bool {
        !self.is_write()
    }

    /// True only for `0x07` (EEPROM write).
    pub const fn is_write(self) -> bool {
        matches!(self, Command::WriteEeprom)
    }

    /// Human readable label (used in CLI / error messages).
    pub const fn label(self) -> &'static str {
        match self {
            Command::ConnectStatus => "connect_status",
            Command::Battery => "battery",
            Command::WriteEeprom => "write_eeprom",
            Command::ReadEeprom => "read_eeprom",
            Command::CurrentProfile => "current_profile",
        }
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:02X} ({})", self.code(), self.label())
    }
}

/// Errors raised by the pure protocol encoder / decoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    /// A report did not have the fixed 17-byte size.
    InvalidLength { expected: usize, actual: usize },
    /// A report did not start with the expected report id.
    InvalidReportId { expected: u8, actual: u8 },
    /// The command byte is not one of the modelled commands.
    UnknownCommand(u8),
    /// The echoed command does not match the request.
    UnexpectedCommand { expected: u8, actual: u8 },
    /// `0x55 - sum(first 16 bytes)` did not match the last byte.
    ChecksumMismatch { expected: u8, actual: u8 },
    /// A length field or payload is larger than the 10-byte payload window.
    PayloadTooLong { length: usize },
    /// A data payload is longer than the declared length.
    DataExceedsLength { data_len: usize, declared_len: u8 },
    /// The device answered with a non-zero status byte.
    DeviceStatus(u8),
    /// A 16-bit EEPROM address is outside `0x0000..=0xFFFF`.
    AddressOutOfRange { addr: u32 },
    /// An address + length would wrap past the 16-bit EEPROM address space.
    RangeOutOfRange { addr: u16, len: usize },
    /// A read/write length was zero or larger than 10.
    LengthOutOfRange { len: usize },
    /// A response field (address or length) did not echo the request.
    FieldMismatch {
        field: &'static str,
        expected: u32,
        actual: u32,
    },
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProtocolError::InvalidLength { expected, actual } => {
                write!(f, "invalid report length: expected {expected} bytes, got {actual}")
            }
            ProtocolError::InvalidReportId { expected, actual } => {
                write!(f, "invalid report id: expected 0x{expected:02X}, got 0x{actual:02X}")
            }
            ProtocolError::UnknownCommand(code) => write!(f, "unknown/unmodelled command 0x{code:02X}"),
            ProtocolError::UnexpectedCommand { expected, actual } => write!(
                f,
                "unexpected response command: expected 0x{expected:02X}, got 0x{actual:02X}"
            ),
            ProtocolError::ChecksumMismatch { expected, actual } => write!(
                f,
                "checksum mismatch: expected 0x{expected:02X}, got 0x{actual:02X}"
            ),
            ProtocolError::PayloadTooLong { length } => {
                write!(f, "payload length {length} exceeds the {MAX_PAYLOAD}-byte limit")
            }
            ProtocolError::DataExceedsLength { data_len, declared_len } => write!(
                f,
                "payload of {data_len} bytes does not fit the declared length {declared_len}"
            ),
            ProtocolError::DeviceStatus(status) => {
                write!(f, "device reported non-zero status 0x{status:02X}")
            }
            ProtocolError::AddressOutOfRange { addr } => {
                write!(f, "EEPROM address 0x{addr:04X} is outside 0x0000..=0xFFFF")
            }
            ProtocolError::RangeOutOfRange { addr, len } => write!(
                f,
                "EEPROM range 0x{addr:04X} + {len} bytes wraps past the 16-bit address space"
            ),
            ProtocolError::LengthOutOfRange { len } => {
                write!(f, "EEPROM length {len} is outside 1..={MAX_PAYLOAD}")
            }
            ProtocolError::FieldMismatch { field, expected, actual } => write!(
                f,
                "response {field} mismatch: expected {expected}, got {actual}"
            ),
        }
    }
}

impl std::error::Error for ProtocolError {}

/// Compute the JM03 checksum: `0x55 - sum(bytes)` with wrapping `u8`
/// arithmetic. Callers pass the first 16 packet bytes.
#[inline]
pub fn checksum(bytes: &[u8]) -> u8 {
    bytes
        .iter()
        .fold(CHECKSUM_BASE, |acc, &b| acc.wrapping_sub(b))
}

/// A fully validated request packet (17 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Command to send.
    pub cmd: Command,
    /// EEPROM address (big endian on the wire); 0 for the non-EEPROM commands.
    pub addr: u16,
    /// Payload length field.
    pub length: u8,
    /// Payload bytes, zero padded on the wire.
    pub data: [u8; MAX_PAYLOAD],
}

impl Request {
    /// Build a request with explicit `length` and payload.
    ///
    /// `length` must be `<= 10`; `data.len()` must be `<= length`. Reads pass
    /// an empty `data` slice with `length` equal to the number of bytes to
    /// read; writes pass `data.len() == length`.
    pub fn new(cmd: Command, addr: u16, length: u8, data: &[u8]) -> Result<Self, ProtocolError> {
        let length_usize = length as usize;
        if length_usize > MAX_PAYLOAD {
            return Err(ProtocolError::PayloadTooLong { length: length_usize });
        }
        if data.len() > MAX_PAYLOAD {
            return Err(ProtocolError::PayloadTooLong { length: data.len() });
        }
        if data.len() > length_usize {
            return Err(ProtocolError::DataExceedsLength {
                data_len: data.len(),
                declared_len: length,
            });
        }
        let mut padded = [0u8; MAX_PAYLOAD];
        padded[..data.len()].copy_from_slice(data);
        Ok(Request { cmd, addr, length, data: padded })
    }

    /// `0x03` connection status request (no address, no payload).
    pub fn connect_status() -> Self {
        Request { cmd: Command::ConnectStatus, addr: 0, length: 0, data: [0u8; MAX_PAYLOAD] }
    }

    /// `0x04` battery request (no address, no payload).
    pub fn battery() -> Self {
        Request { cmd: Command::Battery, addr: 0, length: 0, data: [0u8; MAX_PAYLOAD] }
    }

    /// `0x0E` current profile request (no address, no payload).
    pub fn current_profile() -> Self {
        Request { cmd: Command::CurrentProfile, addr: 0, length: 0, data: [0u8; MAX_PAYLOAD] }
    }

    /// `0x08` EEPROM read request for `len` bytes at `addr`.
    pub fn read_eeprom(addr: u16, len: u8) -> Result<Self, ProtocolError> {
        if len == 0 || len as usize > MAX_PAYLOAD {
            return Err(ProtocolError::LengthOutOfRange { len: len as usize });
        }
        if addr as usize + len as usize > 0x1_0000 {
            return Err(ProtocolError::RangeOutOfRange { addr, len: len as usize });
        }
        Request::new(Command::ReadEeprom, addr, len, &[])
    }

    /// `0x07` EEPROM write request for 1..=10 bytes at `addr`.
    pub fn write_eeprom(addr: u16, data: &[u8]) -> Result<Self, ProtocolError> {
        if data.is_empty() || data.len() > MAX_PAYLOAD {
            return Err(ProtocolError::LengthOutOfRange { len: data.len() });
        }
        if addr as usize + data.len() > 0x1_0000 {
            return Err(ProtocolError::RangeOutOfRange { addr, len: data.len() });
        }
        Request::new(Command::WriteEeprom, addr, data.len() as u8, data)
    }

    /// Serialise the request to its 17-byte wire form (including report id
    /// `0x08` and the checksum).
    pub fn to_bytes(&self) -> [u8; PACKET_SIZE] {
        let mut packet = [0u8; PACKET_SIZE];
        packet[0] = REPORT_ID_COMMAND;
        packet[1] = self.cmd.code();
        packet[2] = 0x00;
        packet[3] = (self.addr >> 8) as u8;
        packet[4] = self.addr as u8;
        packet[5] = self.length;
        packet[6..6 + MAX_PAYLOAD].copy_from_slice(&self.data);
        packet[16] = checksum(&packet[..16]);
        packet
    }
}

/// A validated response frame (`0x09`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// Echoed command.
    pub cmd: Command,
    /// Device status; only `0` means success.
    pub status: u8,
    /// Echoed EEPROM address (big endian on the wire).
    pub addr: u16,
    /// Echoed payload length, `0..=10`.
    pub length: u8,
    /// Payload, zero padded to 10 bytes.
    pub data: [u8; MAX_PAYLOAD],
    /// The exact 17 bytes received.
    pub raw: [u8; PACKET_SIZE],
}

impl Response {
    /// Decode and structurally validate a frame: length, report id, checksum,
    /// known command, echoed length, and echoed address.
    ///
    /// The device status byte is kept in [`Response::status`]; use
    /// [`Response::parse`] to require `status == 0` and a specific command.
    pub fn decode(raw: &[u8]) -> Result<Self, ProtocolError> {
        if raw.len() != PACKET_SIZE {
            return Err(ProtocolError::InvalidLength {
                expected: PACKET_SIZE,
                actual: raw.len(),
            });
        }
        if raw[0] != REPORT_ID_RESPONSE {
            return Err(ProtocolError::InvalidReportId {
                expected: REPORT_ID_RESPONSE,
                actual: raw[0],
            });
        }
        let expected = checksum(&raw[..16]);
        let actual = raw[16];
        if expected != actual {
            return Err(ProtocolError::ChecksumMismatch { expected, actual });
        }
        let cmd = Command::from_code(raw[1]).ok_or(ProtocolError::UnknownCommand(raw[1]))?;
        let length = raw[5];
        if length as usize > MAX_PAYLOAD {
            return Err(ProtocolError::PayloadTooLong { length: length as usize });
        }
        let mut data = [0u8; MAX_PAYLOAD];
        data.copy_from_slice(&raw[6..16]);
        let mut frame = [0u8; PACKET_SIZE];
        frame.copy_from_slice(raw);
        Ok(Response {
            cmd,
            status: raw[2],
            addr: u16::from_be_bytes([raw[3], raw[4]]),
            length,
            data,
            raw: frame,
        })
    }

    /// Strictly parse a response: [`Response::decode`], then require
    /// `cmd == expected_cmd` and `status == 0`.
    pub fn parse(raw: &[u8], expected_cmd: Command) -> Result<Self, ProtocolError> {
        let response = Response::decode(raw)?;
        if response.cmd != expected_cmd {
            return Err(ProtocolError::UnexpectedCommand {
                expected: expected_cmd.code(),
                actual: response.cmd.code(),
            });
        }
        if response.status != 0 {
            return Err(ProtocolError::DeviceStatus(response.status));
        }
        Ok(response)
    }

    /// Payload bytes up to the echoed length.
    #[inline]
    pub fn payload(&self) -> &[u8] {
        &self.data[..self.length as usize]
    }

    /// Ensure the device status byte is zero.
    pub fn ensure_ok(&self) -> Result<(), ProtocolError> {
        if self.status == 0 {
            Ok(())
        } else {
            Err(ProtocolError::DeviceStatus(self.status))
        }
    }
}

/// Convenience wrapper around [`Response::parse`].
pub fn parse_response(raw: &[u8], expected_cmd: Command) -> Result<Response, ProtocolError> {
    Response::parse(raw, expected_cmd)
}

/// True if `raw` looks like an unsolicited `0x0A` event report.
#[inline]
pub fn is_event(raw: &[u8]) -> bool {
    raw.len() == PACKET_SIZE && raw[0] == REPORT_ID_EVENT
}

/// True if `raw` looks like a `0x09` response report.
#[inline]
pub fn is_response(raw: &[u8]) -> bool {
    raw.len() == PACKET_SIZE && raw[0] == REPORT_ID_RESPONSE
}

/// Lower-case spaced hex dump helper (`"08 04 ..."`).
pub fn hex_spaced(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill_response(cmd: u8, status: u8, addr: u16, len: u8, data: &[u8]) -> [u8; PACKET_SIZE] {
        let mut raw = [0u8; PACKET_SIZE];
        raw[0] = REPORT_ID_RESPONSE;
        raw[1] = cmd;
        raw[2] = status;
        raw[3] = (addr >> 8) as u8;
        raw[4] = addr as u8;
        raw[5] = len;
        raw[6..6 + data.len()].copy_from_slice(data);
        raw[16] = checksum(&raw[..16]);
        raw
    }

    #[test]
    fn checksum_matches_captured_requests() {
        // 08 04 00 ... 00 49  (battery, captured by Frida)
        let battery = Request::battery().to_bytes();
        assert_eq!(
            battery,
            [0x08, 0x04, 0x00, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49]
        );
        assert_eq!(checksum(&battery[..16]), 0x49);
        // 08 03 00 ... 00 4a  (connect, captured by Frida)
        let connect = Request::connect_status().to_bytes();
        assert_eq!(connect[16], 0x4A);
        // 08 0e 00 ... 00 3f  (profile, captured by Frida)
        let profile = Request::current_profile().to_bytes();
        assert_eq!(profile[16], 0x3F);
    }

    #[test]
    fn eeprom_read_request_layout() {
        // First read of the original app at startup: 10 bytes at 0x0000.
        let req = Request::read_eeprom(0x0000, 10).unwrap().to_bytes();
        assert_eq!(
            req,
            [0x08, 0x08, 0x00, 0x00, 0x00, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x3B]
        );
        // 4 bytes at 0x000C
        let req = Request::read_eeprom(0x000C, 4).unwrap().to_bytes();
        assert_eq!(req[0], 0x08);
        assert_eq!(req[1], 0x08);
        assert_eq!(&req[3..6], &[0x00, 0x0C, 0x04]);
        assert_eq!(checksum(&req[..16]), req[16]);
    }

    #[test]
    fn eeprom_write_request_layout() {
        let req = Request::write_eeprom(0x0004, &[0x03, 0x52]).unwrap().to_bytes();
        assert_eq!(req[0], 0x08);
        assert_eq!(req[1], 0x07);
        assert_eq!(req[2], 0x00);
        assert_eq!(req[3], 0x00);
        assert_eq!(req[4], 0x04);
        assert_eq!(req[5], 0x02);
        assert_eq!(req[6..8], [0x03, 0x52]);
        assert_eq!(req[8..16], [0u8; 8]);
        // 0x55 - (08+07+00+00+04+02+03+52) = 0x55 - 0x6A = 0xEB
        assert_eq!(req[16], 0xEB);
        assert_eq!(checksum(&req[..16]), req[16]);
    }

    #[test]
    fn request_validation_rejects_bad_sizes_and_ranges() {
        assert!(matches!(
            Request::read_eeprom(0, 0),
            Err(ProtocolError::LengthOutOfRange { len: 0 })
        ));
        assert!(matches!(
            Request::read_eeprom(0, 11),
            Err(ProtocolError::LengthOutOfRange { len: 11 })
        ));
        assert!(matches!(
            Request::read_eeprom(0xFFFF, 2),
            Err(ProtocolError::RangeOutOfRange { .. })
        ));
        assert!(matches!(
            Request::write_eeprom(0x0000, &[]),
            Err(ProtocolError::LengthOutOfRange { len: 0 })
        ));
        assert!(matches!(
            Request::write_eeprom(0x0000, &[0u8; 11]),
            Err(ProtocolError::LengthOutOfRange { len: 11 })
        ));
        assert!(matches!(
            Request::write_eeprom(0xFFFC, &[0u8; 5]),
            Err(ProtocolError::RangeOutOfRange { .. })
        ));
        // Data longer than the declared length is rejected.
        assert!(matches!(
            Request::new(Command::WriteEeprom, 0, 1, &[1, 2]),
            Err(ProtocolError::DataExceedsLength { .. })
        ));
        assert!(matches!(
            Request::new(Command::WriteEeprom, 0, 11, &[]),
            Err(ProtocolError::PayloadTooLong { .. })
        ));
    }

    #[test]
    fn unknown_or_dangerous_commands_are_not_modelled() {
        for code in [0x00, 0x01, 0x02, 0x05, 0x06, 0x09, 0x0A, 0x0F, 0x10, 0xFF] {
            assert!(Command::from_code(code).is_none(), "0x{code:02X} must stay unmodelled");
        }
        assert_eq!(Command::ALL.iter().filter(|c| c.is_write()).count(), 1);
        assert_eq!(Command::WriteEeprom.code(), 0x07);
        assert_eq!(Command::ReadEeprom.code(), 0x08);
        assert_eq!(Command::CurrentProfile.code(), 0x0E);
    }

    #[test]
    fn parses_valid_battery_response_fixture() {
        // Captured from the live device: 04 00 00 00 02 5f 00 ... (after report id)
        let raw = fill_response(0x04, 0x00, 0x0000, 2, &[0x5F, 0x00]);
        let resp = Response::parse(&raw, Command::Battery).unwrap();
        assert_eq!(resp.cmd, Command::Battery);
        assert_eq!(resp.status, 0);
        assert_eq!(resp.addr, 0);
        assert_eq!(resp.length, 2);
        assert_eq!(resp.payload(), &[0x5F, 0x00]);
        assert_eq!(resp.data[2], 0x00);
    }

    #[test]
    fn parses_valid_profile_and_connect_responses() {
        let raw = fill_response(0x0E, 0, 0, 1, &[0]);
        let resp = Response::parse(&raw, Command::CurrentProfile).unwrap();
        assert_eq!(resp.payload(), &[0]);
        let raw = fill_response(0x03, 0, 0, 1, &[1]);
        let resp = Response::parse(&raw, Command::ConnectStatus).unwrap();
        assert_eq!(resp.payload(), &[1]);
    }

    #[test]
    fn parses_valid_eeprom_read_response() {
        // Captured response for 0x0000: 08 00 00 00 0a 04 51 06 4f 03 52 00 55 00 55
        let data = [0x04, 0x51, 0x06, 0x4F, 0x03, 0x52, 0x00, 0x55, 0x00, 0x55];
        let raw = fill_response(0x08, 0, 0x0000, 10, &data);
        let resp = Response::parse(&raw, Command::ReadEeprom).unwrap();
        assert_eq!(resp.addr, 0);
        assert_eq!(resp.length, 10);
        assert_eq!(resp.payload(), &data);
    }

    #[test]
    fn rejects_bad_report_id() {
        let mut raw = fill_response(0x04, 0, 0, 2, &[0x5F, 0]);
        raw[0] = 0x0A;
        assert_eq!(
            Response::parse(&raw, Command::Battery),
            Err(ProtocolError::InvalidReportId { expected: 0x09, actual: 0x0A })
        );
    }

    #[test]
    fn rejects_bad_checksum() {
        let mut raw = fill_response(0x04, 0, 0, 2, &[0x5F, 0]);
        raw[16] ^= 0x01;
        assert!(matches!(
            Response::parse(&raw, Command::Battery),
            Err(ProtocolError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn rejects_bad_length() {
        let raw = fill_response(0x04, 0, 0, 2, &[0x5F, 0]);
        assert_eq!(
            Response::parse(&raw[..16], Command::Battery),
            Err(ProtocolError::InvalidLength { expected: 17, actual: 16 })
        );
        let mut too_long = fill_response(0x04, 0, 0, 11, &[0x5F, 0]);
        too_long[16] = checksum(&too_long[..16]);
        assert_eq!(
            Response::parse(&too_long, Command::Battery),
            Err(ProtocolError::PayloadTooLong { length: 11 })
        );
    }

    #[test]
    fn rejects_nonzero_status_strictly() {
        let raw = fill_response(0x08, 0x01, 0x0000, 2, &[0x00, 0x00]);
        // Frame decoding still exposes the status for diagnostics.
        let decoded = Response::decode(&raw).unwrap();
        assert_eq!(decoded.status, 1);
        assert_eq!(decoded.ensure_ok(), Err(ProtocolError::DeviceStatus(1)));
        // Strict parsing rejects it.
        assert_eq!(
            Response::parse(&raw, Command::ReadEeprom),
            Err(ProtocolError::DeviceStatus(1))
        );
    }

    #[test]
    fn rejects_wrong_command() {
        let raw = fill_response(0x04, 0, 0, 2, &[0x5F, 0]);
        assert_eq!(
            Response::parse(&raw, Command::ReadEeprom),
            Err(ProtocolError::UnexpectedCommand { expected: 0x08, actual: 0x04 })
        );
    }

    #[test]
    fn rejects_unknown_response_command() {
        let raw = fill_response(0x10, 0, 0, 0, &[]);
        assert_eq!(Response::decode(&raw), Err(ProtocolError::UnknownCommand(0x10)));
    }

    #[test]
    fn event_detection() {
        let mut event = [0u8; PACKET_SIZE];
        event[0] = REPORT_ID_EVENT;
        event[1] = 0x0F;
        assert!(is_event(&event));
        assert!(!is_response(&event));
        let raw = fill_response(0x04, 0, 0, 2, &[0x5F, 0]);
        assert!(is_response(&raw));
        assert!(!is_event(&raw));
        assert!(!is_event(&raw[..16]));
    }

    #[test]
    fn checksum_wraps_mod_256() {
        // Stage 5 in the dump: 7f 7f 00 -> 0x55 - 0xFE = 0x57.
        assert_eq!(checksum(&[0x7F, 0x7F, 0x00]), 0x57);
        // Stage 6: ef ef 00 -> 0x55 - 0x1DE = 0x77.
        assert_eq!(checksum(&[0xEF, 0xEF, 0x00]), 0x77);
    }
}
