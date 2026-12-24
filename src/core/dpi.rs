//! PMW3395 DPI stage codec used by the JM03 controller.
//!
//! # Evidence
//!
//! The layout of one 4-byte DPI stage is `[x_low8, y_low8, flags, checksum]`
//! with `checksum = 0x55 - x_low8 - y_low8 - flags (mod 256)`.
//!
//! The encoding below was recovered from the original host application
//! (`OemDrv.exe`, `FUN_0040f660` read path, `FUN_004513b0` single-stage write
//! path, `FUN_0040ca40` DPI → hardware code, `FUN_0040ce10` hardware code →
//! DPI) and cross-checked against the 190-byte device dump and the independent
//! analysis in `_analysis/pmw3395/reference.py`:
//!
//! * `FUN_0040ca40(sensor=0x3395, dpi)` for `dpi < 26100`:
//!   `code = dpi / 50 - 1`, multiplier flag `0`.
//! * `FUN_0040ce10(sensor=0x3395, code, mul)`:
//!   `dpi = (code + 1) * (100 if mul & 1 else 50)`.
//! * The 10-bit hardware code is split across the flags byte as:
//!   * `x_low8 = code & 0xFF`; `x_high2 = code >> 8` in flags bits 2..3;
//!   * `y_low8 = code & 0xFF`; `y_high2 = code >> 8` in flags bits 6..7;
//!   * flags bit 0 = X multiplier, bit 4 = Y multiplier;
//!   * flags bits 1 and 5 are reserved (never set by the OEM encoder; ignored
//!     by the decoder).
//! * Read path: `x_code = x_low8 | ((flags & 0x0C) << 6)`,
//!   `y_code = y_low8 | ((flags & 0xC0) << 2)`, then apply the per-axis
//!   multiplier.
//!
//! For PMW3395 with the XST configuration (`Sensor3395Max=26000`) every legal
//! DPI is a multiple of 50 in `50..=26000`: `code = dpi/50 - 1` (`0..=519`),
//! which needs at most two high bits per axis and never a multiplier. So
//! values above 12800 are encoded purely with the flags high bits; e.g.
//! 19000 is `0x17B` → `[0x7B, 0x7B, 0x44, 0x1B]` (the 8th stage on the device
//! under test), 26000 is `0x207` → `[0x07, 0x07, 0x88, 0xBF]` and 12850 is
//! `0x100` → `[0x00, 0x00, 0x44, 0x11]` for a linked XY stage.
//!
//! ## OEM bulk-write bug (do **not** reproduce)
//!
//! `FUN_004513b0`'s "write all stages" branch (called with `0xFF`) has a bug:
//! it puts the X high bits in flags bits 0..1 instead of bits 2..3, and uses
//! X's multiplier for the Y axis. Any stage with `DPI > 12800` written through
//! that path comes out wrong. The single-stage path and the factory EEPROM
//! (0x7B 7B 44 1B = 19000/19000) use the correct layout implemented here.
//! This crate follows the correct single-stage / factory layout on every
//! write; see `_analysis/pmw3395/dpi_codec.md` and `reference.py`.
//!
//! ## Editing an existing stage
//!
//! [`DpiCodec::edit_stage`] mirrors the reference `edit_record`: only the
//! edited axis' low byte, high bits and multiplier are rewritten; the other
//! axis' bits and the reserved flags bits (`0x22`) are preserved verbatim and
//! the checksum is recomputed. Editing a single axis never disturbs the other
//! axis' representation. [`DpiCodec::encode_stage`] is the from-scratch /
//! both-axes encoder (multiplier bits cleared because the supported range only
//! needs ×50).
//!
//! This crate intentionally limits editable DPI to `50..=26000` in steps of
//! 50 (the XST `Cfg.ini` maximum). The OEM's `>= 26100` ×100 branch (only
//! reachable with a raised `Sensor3395Max`) is decoded correctly when present
//! in an existing record, but this crate never encodes it.

use std::fmt;

/// Minimum editable / decodable DPI value.
pub const DPI_MIN: u16 = 50;
/// Maximum editable / decodable DPI value (PMW3395 / `Sensor3395Max=26000`).
pub const DPI_MAX: u16 = 26000;
/// DPI values must be multiples of this step.
pub const DPI_STEP: u16 = 50;
/// Flag bit 0: X axis multiplier (`1` → ×100 instead of ×50).
pub const FLAG_X_MULTIPLIER: u8 = 0x01;
/// Flags bits 2..3: high two bits of the X hardware code.
pub const FLAG_X_HIGH_MASK: u8 = 0x0C;
/// Flag bit 4: Y axis multiplier (`1` → ×100 instead of ×50).
pub const FLAG_Y_MULTIPLIER: u8 = 0x10;
/// Flags bits 6..7: high two bits of the Y hardware code.
pub const FLAG_Y_HIGH_MASK: u8 = 0xC0;
/// Flags bits 1 and 5: reserved, never set by the OEM encoder, ignored by the
/// decoder, preserved when editing.
pub const FLAG_RESERVED_MASK: u8 = 0x22;
/// Bits that [`DpiCodec::encode_stage`] recomputes from the requested DPI.
pub const FLAG_CODEC_MASK: u8 = FLAG_X_HIGH_MASK | FLAG_Y_HIGH_MASK; // 0xCC
/// Backwards-compatible alias for the non-codec / reserved flag bits.
pub const FLAG_UNVERIFIED_MASK: u8 = FLAG_RESERVED_MASK;
/// Number of DPI stages stored in EEPROM (`0x0C..0x2B`).
pub const DPI_STAGE_COUNT: usize = 8;

/// Errors from the DPI codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DpiError {
    /// A requested DPI is below [`DPI_MIN`] or above [`DPI_MAX`].
    OutOfRange(u16),
    /// A requested DPI is not a multiple of [`DPI_STEP`].
    NotMultipleOfStep(u16),
}

impl fmt::Display for DpiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DpiError::OutOfRange(dpi) => write!(
                f,
                "DPI {dpi} is outside the supported PMW3395 range {DPI_MIN}..={DPI_MAX}"
            ),
            DpiError::NotMultipleOfStep(dpi) => {
                write!(f, "DPI {dpi} is not a multiple of {DPI_STEP}")
            }
        }
    }
}

impl std::error::Error for DpiError {}

/// A DPI value split into the hardware code bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiCode {
    /// Low 8 bits of `dpi / 50 - 1`.
    pub low: u8,
    /// High 2 bits of `dpi / 50 - 1` (stored in the flags byte).
    pub high: u8,
}

/// Decoded fields of a 4-byte DPI stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedDpiStage {
    /// Decoded X DPI (multiplier-aware).
    pub x_dpi: u16,
    /// Decoded Y DPI (multiplier-aware).
    pub y_dpi: u16,
    /// Raw flags byte.
    pub flags: u8,
    /// Whether `raw[3]` equals `0x55 - raw[0] - raw[1] - raw[2]`.
    pub checksum_ok: bool,
    /// Whether reserved flag bits (`0x22`) are set.
    pub unverified_flags: bool,
    /// Whether the X multiplier bit (×100) is set.
    pub x_multiplier: bool,
    /// Whether the Y multiplier bit (×100) is set.
    pub y_multiplier: bool,
}

/// Stateless PMW3395 / JM03 DPI codec.
///
/// The struct exists so callers can depend on a named codec implementation
/// and so a future replacement (e.g. a different sensor) can be swapped in
/// without touching [`crate::core::config`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DpiCodec;

impl DpiCodec {
    /// Whether `dpi` is editable / encodable by this codec.
    pub const fn is_valid_dpi(dpi: u16) -> bool {
        dpi >= DPI_MIN && dpi <= DPI_MAX && dpi % DPI_STEP == 0
    }

    /// Encode a DPI value into `(low, high2)` (×50 branch; multiplier 0).
    ///
    /// `dpi` must be a multiple of 50 in `50..=26000`.
    pub fn encode(dpi: u16) -> Result<DpiCode, DpiError> {
        if dpi < DPI_MIN || dpi > DPI_MAX {
            return Err(DpiError::OutOfRange(dpi));
        }
        if dpi % DPI_STEP != 0 {
            return Err(DpiError::NotMultipleOfStep(dpi));
        }
        let code = dpi / DPI_STEP - 1;
        Ok(DpiCode { low: (code & 0xFF) as u8, high: ((code >> 8) & 0x03) as u8 })
    }

    /// Decode `(low8, high2)` with the ×50 multiplier: `(code + 1) * 50`.
    pub const fn decode(low: u8, high: u8) -> u16 {
        let code = (((high & 0x03) as u16) << 8) | low as u16;
        code.saturating_add(1) * DPI_STEP
    }

    /// Decode `(low8, high2)` with an explicit multiplier flag:
    /// `(code + 1) * (100 if double else 50)`.
    pub const fn decode_with_multiplier(low: u8, high: u8, double: bool) -> u16 {
        let code = (((high & 0x03) as u16) << 8) | low as u16;
        let step = if double { DPI_STEP * 2 } else { DPI_STEP };
        code.saturating_add(1).saturating_mul(step)
    }

    /// Decode the X value stored in a stage's `x_low8` and flags.
    pub const fn decode_x(x_low: u8, flags: u8) -> u16 {
        let high = (flags & FLAG_X_HIGH_MASK) >> 2;
        Self::decode_with_multiplier(x_low, high, flags & FLAG_X_MULTIPLIER != 0)
    }

    /// Decode the Y value stored in a stage's `y_low8` and flags.
    pub const fn decode_y(y_low: u8, flags: u8) -> u16 {
        let high = (flags & FLAG_Y_HIGH_MASK) >> 6;
        Self::decode_with_multiplier(y_low, high, flags & FLAG_Y_MULTIPLIER != 0)
    }

    /// `0x55 - x_low - y_low - flags` (wrapping `u8`).
    pub const fn stage_checksum(x_low: u8, y_low: u8, flags: u8) -> u8 {
        0x55u8.wrapping_sub(x_low).wrapping_sub(y_low).wrapping_sub(flags)
    }

    /// Decode a raw 4-byte stage without validating it first.
    ///
    /// Invalid checksums are reported via [`DecodedDpiStage::checksum_ok`];
    /// callers decide whether to reject or to preserve the raw bytes.
    pub fn decode_stage(raw: [u8; 4]) -> DecodedDpiStage {
        let flags = raw[2];
        DecodedDpiStage {
            x_dpi: Self::decode_x(raw[0], flags),
            y_dpi: Self::decode_y(raw[1], flags),
            flags,
            checksum_ok: raw[3] == Self::stage_checksum(raw[0], raw[1], flags),
            unverified_flags: flags & FLAG_RESERVED_MASK != 0,
            x_multiplier: flags & FLAG_X_MULTIPLIER != 0,
            y_multiplier: flags & FLAG_Y_MULTIPLIER != 0,
        }
    }

    /// Encode a complete stage from scratch (both axes), preserving only the
    /// reserved flag bits (`0x22`) of `original_flags`.
    ///
    /// * Both axes use the ×50 branch (multiplier bits cleared) — valid for
    ///   the XST range `50..=26000`.
    /// * X and Y are encoded independently; pass the same value for a linked
    ///   X/Y stage.
    /// * High bits go to flags bits 2..3 (X) and 6..7 (Y); the CRC is
    ///   recomputed.
    ///
    /// This is the correct single-stage / factory layout; it does **not**
    /// reproduce the OEM bulk-write bug (see the module docs).
    pub fn encode_stage(x_dpi: u16, y_dpi: u16, original_flags: u8) -> Result<[u8; 4], DpiError> {
        let x = Self::encode(x_dpi)?;
        let y = Self::encode(y_dpi)?;
        let flags = (original_flags & FLAG_RESERVED_MASK)
            | (x.high << 2)
            | (y.high << 6);
        let checksum = Self::stage_checksum(x.low, y.low, flags);
        Ok([x.low, y.low, flags, checksum])
    }

    /// Edit one or both axes of an existing stage, preserving every bit of the
    /// axis (or axes) that are not being edited.
    ///
    /// * `dpi_x = None` keeps the existing `x_low8`, X high bits, X multiplier.
    /// * `dpi_y = None` keeps the existing `y_low8`, Y high bits, Y multiplier.
    /// * Reserved flag bits (`0x22`) are preserved verbatim.
    /// * Both `None` returns the raw bytes unchanged.
    /// * Edited axes are written with the ×50 branch (`mul = 0`, since the
    ///   supported range is `50..=26000`).
    ///
    /// This is equivalent to `edit_record` in `_analysis/pmw3395/reference.py`
    /// and to the OEM single-stage write path for the range where the OEM is
    /// not affected by its write-all bug.
    pub fn edit_stage(
        raw: [u8; 4],
        dpi_x: Option<u16>,
        dpi_y: Option<u16>,
    ) -> Result<[u8; 4], DpiError> {
        if dpi_x.is_none() && dpi_y.is_none() {
            return Ok(raw);
        }
        let old_flags = raw[2];
        let reserved = old_flags & FLAG_RESERVED_MASK;
        let mut flags = old_flags & !FLAG_RESERVED_MASK;
        let mut x_low = raw[0];
        let mut y_low = raw[1];

        if let Some(x) = dpi_x {
            let code = Self::encode(x)?;
            flags &= !(FLAG_X_MULTIPLIER | FLAG_X_HIGH_MASK);
            flags |= code.high << 2;
            x_low = code.low;
        }
        if let Some(y) = dpi_y {
            let code = Self::encode(y)?;
            flags &= !(FLAG_Y_MULTIPLIER | FLAG_Y_HIGH_MASK);
            flags |= code.high << 6;
            y_low = code.low;
        }
        flags |= reserved;
        let checksum = Self::stage_checksum(x_low, y_low, flags);
        Ok([x_low, y_low, flags, checksum])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_stages_decode_to_the_expected_values() {
        // 0x0C..0x2B of the device dump, decoded with the recovered formula.
        let stages: [[u8; 4]; 8] = [
            [0x07, 0x07, 0x00, 0x47],
            [0x0F, 0x0F, 0x00, 0x37],
            [0x1F, 0x1F, 0x00, 0x17],
            [0x2F, 0x2F, 0x00, 0xF7],
            [0x3F, 0x3F, 0x00, 0xD7],
            [0x7F, 0x7F, 0x00, 0x57],
            [0xEF, 0xEF, 0x00, 0x77],
            [0x7B, 0x7B, 0x44, 0x1B],
        ];
        let expected = [400u16, 800, 1600, 2400, 3200, 6400, 12000, 19000];
        for (i, (raw, want)) in stages.iter().zip(expected).enumerate() {
            let d = DpiCodec::decode_stage(*raw);
            assert!(d.checksum_ok, "stage {i} checksum");
            assert!(!d.unverified_flags, "stage {i} flags");
            assert!(!d.x_multiplier && !d.y_multiplier, "stage {i} multiplier");
            assert_eq!(d.x_dpi, want, "stage {i} x");
            assert_eq!(d.y_dpi, want, "stage {i} y");
        }
    }

    #[test]
    fn re_encoding_dump_stages_is_byte_identical() {
        let stages: [[u8; 4]; 8] = [
            [0x07, 0x07, 0x00, 0x47],
            [0x0F, 0x0F, 0x00, 0x37],
            [0x1F, 0x1F, 0x00, 0x17],
            [0x2F, 0x2F, 0x00, 0xF7],
            [0x3F, 0x3F, 0x00, 0xD7],
            [0x7F, 0x7F, 0x00, 0x57],
            [0xEF, 0xEF, 0x00, 0x77],
            [0x7B, 0x7B, 0x44, 0x1B],
        ];
        for raw in stages {
            let d = DpiCodec::decode_stage(raw);
            assert_eq!(DpiCodec::encode_stage(d.x_dpi, d.y_dpi, d.flags).unwrap(), raw);
        }
    }

    #[test]
    fn boundary_values_encode_to_the_confirmed_bytes() {
        assert_eq!(DpiCodec::encode_stage(50, 50, 0).unwrap(), [0x00, 0x00, 0x00, 0x55]);
        assert_eq!(DpiCodec::encode_stage(400, 400, 0).unwrap(), [0x07, 0x07, 0x00, 0x47]);
        assert_eq!(DpiCodec::encode_stage(6400, 6400, 0).unwrap(), [0x7F, 0x7F, 0x00, 0x57]);
        assert_eq!(DpiCodec::encode_stage(12000, 12000, 0).unwrap(), [0xEF, 0xEF, 0x00, 0x77]);
        assert_eq!(DpiCodec::encode_stage(19000, 19000, 0).unwrap(), [0x7B, 0x7B, 0x44, 0x1B]);
        // 12800: code 255 (0xFF, high 0); 12850: code 256 (0x100) → flags 0x44 (X hi=1, Y hi=1).
        assert_eq!(DpiCodec::encode_stage(12800, 12800, 0).unwrap(), [0xFF, 0xFF, 0x00, 0x57]);
        assert_eq!(DpiCodec::encode_stage(12850, 12850, 0).unwrap(), [0x00, 0x00, 0x44, 0x11]);
        // 26000: code 519 = 0x207 → low 0x07, X hi=2 (0x08), Y hi=2 (0x80) → flags 0x88, crc 0xBF.
        assert_eq!(DpiCodec::encode_stage(26000, 26000, 0).unwrap(), [0x07, 0x07, 0x88, 0xBF]);
        let d = DpiCodec::decode_stage([0x07, 0x07, 0x88, 0xBF]);
        assert_eq!((d.x_dpi, d.y_dpi), (26000, 26000));
        assert!(d.checksum_ok);
    }

    #[test]
    fn independent_x_and_y_are_supported() {
        // X = 400 (hi 0); Y = 19000 → 0x7B + high bit in flags bit 6 (0x40).
        let raw = DpiCodec::encode_stage(400, 19000, 0).unwrap();
        assert_eq!(raw, [0x07, 0x7B, 0x40, 0x93]);
        let d = DpiCodec::decode_stage(raw);
        assert_eq!((d.x_dpi, d.y_dpi), (400, 19000));
        // Reverse: X = 19000 → 0x7B + high bit in flags bit 2 (0x04); Y = 400 → 0x07.
        let raw = DpiCodec::encode_stage(19000, 400, 0).unwrap();
        assert_eq!(raw[..3], [0x7B, 0x07, 0x04]);
        assert!(DpiCodec::decode_stage(raw).checksum_ok);
        let d = DpiCodec::decode_stage(raw);
        assert_eq!((d.x_dpi, d.y_dpi), (19000, 400));
    }

    #[test]
    fn invalid_values_are_rejected() {
        assert_eq!(DpiCodec::encode(0), Err(DpiError::OutOfRange(0)));
        assert_eq!(DpiCodec::encode(49), Err(DpiError::OutOfRange(49)));
        assert_eq!(DpiCodec::encode(51), Err(DpiError::NotMultipleOfStep(51)));
        assert_eq!(DpiCodec::encode(26050), Err(DpiError::OutOfRange(26050)));
        assert_eq!(DpiCodec::encode(26100), Err(DpiError::OutOfRange(26100)));
        assert!(DpiCodec::encode(50).is_ok());
        assert!(DpiCodec::encode(26000).is_ok());
        assert!(DpiCodec::encode(13050).is_ok());
        assert!(!DpiCodec::is_valid_dpi(51));
        assert!(DpiCodec::is_valid_dpi(26000));
    }

    #[test]
    fn multiplier_bits_are_decoded_as_x100() {
        // X multiplier bit set: X = (15+1)*100 = 1600, Y = (15+1)*50 = 800.
        let raw = [0x0F, 0x0F, 0x01, DpiCodec::stage_checksum(0x0F, 0x0F, 0x01)];
        let d = DpiCodec::decode_stage(raw);
        assert_eq!((d.x_dpi, d.y_dpi), (1600, 800));
        assert!(d.checksum_ok && d.x_multiplier && !d.y_multiplier);
        // Y multiplier bit set: X = 800, Y = 1600.
        let raw = [0x0F, 0x0F, 0x10, DpiCodec::stage_checksum(0x0F, 0x0F, 0x10)];
        let d = DpiCodec::decode_stage(raw);
        assert_eq!((d.x_dpi, d.y_dpi), (800, 1600));
        assert!(d.y_multiplier && !d.x_multiplier);
        // 26100 from the analyst's reference: [04 04 55 f8] → x_mul/y_mul, hi=1.
        let d = DpiCodec::decode_stage([0x04, 0x04, 0x55, 0xF8]);
        assert_eq!((d.x_dpi, d.y_dpi), (26100, 26100));
        assert!(d.checksum_ok && d.x_multiplier && d.y_multiplier);
    }

    #[test]
    fn edit_only_rewrites_the_edited_axis_and_preserves_the_rest() {
        // Reference vector: raw 7b 7b 44 1b (19000/19000), edit X → 8000 only.
        let e = DpiCodec::edit_stage([0x7B, 0x7B, 0x44, 0x1B], Some(8000), None).unwrap();
        assert_eq!(e, [0x9F, 0x7B, 0x40, 0xFB]);
        let d = DpiCodec::decode_stage(e);
        assert_eq!((d.x_dpi, d.y_dpi), (8000, 19000));
        assert!(d.checksum_ok);
        // Edit Y → 8000 only: X stays 19000.
        let e = DpiCodec::edit_stage([0x7B, 0x7B, 0x44, 0x1B], None, Some(8000)).unwrap();
        assert_eq!(e, [0x7B, 0x9F, 0x04, 0x37]);
        let d = DpiCodec::decode_stage(e);
        assert_eq!((d.x_dpi, d.y_dpi), (19000, 8000));
        // Both axes: 19000 → 26000.
        let e = DpiCodec::edit_stage([0x7B, 0x7B, 0x44, 0x1B], Some(26000), Some(26000)).unwrap();
        assert_eq!(e, [0x07, 0x07, 0x88, 0xBF]);
        // Reserved bits 0x22 are preserved: reference vector 07 07 22 25, X → 800.
        let e = DpiCodec::edit_stage([0x07, 0x07, 0x22, 0x25], Some(800), None).unwrap();
        assert_eq!(e, [0x0F, 0x07, 0x22, 0x1D]);
        let d = DpiCodec::decode_stage(e);
        assert_eq!((d.x_dpi, d.y_dpi), (800, 400));
        assert!(d.unverified_flags);
        // No-op edit returns the raw bytes unchanged (even if checksum is bad).
        assert_eq!(DpiCodec::edit_stage([0x07, 0x07, 0x00, 0x00], None, None).unwrap(), [0x07, 0x07, 0x00, 0x00]);
    }

    #[test]
    fn editing_a_stage_with_multiplier_bits_is_semantically_correct() {
        // raw: X=1600 (mul), Y=800. Editing X to 800 → mul bit cleared, X low = 15.
        let raw = [0x0F, 0x0F, 0x01, DpiCodec::stage_checksum(0x0F, 0x0F, 0x01)];
        let e = DpiCodec::edit_stage(raw, Some(800), None).unwrap();
        assert_eq!(e, [0x0F, 0x0F, 0x00, 0x37]);
        let d = DpiCodec::decode_stage(e);
        assert_eq!((d.x_dpi, d.y_dpi), (800, 800));
        // Reference bulk-bug output 7b 7b 41 1e decodes as 12400/19000; editing
        // Y only keeps X at 12400 and rewrites only Y bits.
        let raw = [0x7B, 0x7B, 0x41, 0x1E];
        let d = DpiCodec::decode_stage(raw);
        assert_eq!((d.x_dpi, d.y_dpi), (12400, 19000));
        let e = DpiCodec::edit_stage(raw, None, Some(8000)).unwrap();
        let d = DpiCodec::decode_stage(e);
        assert_eq!((d.x_dpi, d.y_dpi), (12400, 8000));
    }

    #[test]
    fn checksum_detects_corruption() {
        let mut raw = [0x07, 0x07, 0x00, 0x47];
        assert!(DpiCodec::decode_stage(raw).checksum_ok);
        raw[3] ^= 0xFF;
        assert!(!DpiCodec::decode_stage(raw).checksum_ok);
        assert_eq!(DpiCodec::stage_checksum(0xEF, 0xEF, 0x00), 0x77);
    }

    #[test]
    fn decode_is_the_inverse_of_encode_for_every_supported_value() {
        for dpi in (DPI_MIN..=DPI_MAX).step_by(DPI_STEP as usize) {
            let code = DpiCodec::encode(dpi).unwrap();
            assert_eq!(DpiCodec::decode(code.low, code.high), dpi);
            let raw = DpiCodec::encode_stage(dpi, dpi, 0).unwrap();
            let d = DpiCodec::decode_stage(raw);
            assert!(d.checksum_ok);
            assert_eq!((d.x_dpi, d.y_dpi), (dpi, dpi));
            // Same value for the independent axes in a mismatched pair.
            let other = 26000 - dpi + 50;
            let mixed = DpiCodec::encode_stage(dpi, other, 0).unwrap();
            let d = DpiCodec::decode_stage(mixed);
            assert!(d.checksum_ok);
            assert_eq!((d.x_dpi, d.y_dpi), (dpi, other));
        }
    }
}
