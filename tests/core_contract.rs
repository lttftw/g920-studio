//! Public-API contract tests for `g920_studio::core`.
//!
//! These tests are hardware-free: they use the fixed 190-byte dump captured
//! from the device under test (`fixtures/eeprom_0x0000_0x00bd.bin`) and pure
//! planning functions. No HID call is made except in the `#[ignore]`d test in
//! `readonly_hardware.rs`.

use g920_studio::core::{
    dry_run_draft, hex_spaced, is_event, is_response, pair_from_value, parse_response, plan_patch,
    polling_hz_to_code, sha256_hex, ApplyError, Command, ConfigDraft, DpiCodec, DpiStageDraft,
    MouseConfig, ProtocolError, Request, Response, APPLY_SAFE_OFFSETS, DPI_MAX, DPI_MIN,
};

const DUMP: &[u8] = include_bytes!("fixtures/eeprom_0x0000_0x00bd.bin");

fn sample() -> MouseConfig {
    MouseConfig::parse(DUMP).expect("the captured dump must parse")
}

fn response(cmd: u8, status: u8, addr: u16, len: u8, data: &[u8]) -> [u8; 17] {
    let mut raw = [0u8; 17];
    raw[0] = 0x09;
    raw[1] = cmd;
    raw[2] = status;
    raw[3] = (addr >> 8) as u8;
    raw[4] = addr as u8;
    raw[5] = len;
    raw[6..6 + data.len()].copy_from_slice(data);
    raw[16] = g920_studio::core::checksum(&raw[..16]);
    raw
}

#[test]
fn fixture_hash_matches_the_documented_dump() {
    assert_eq!(DUMP.len(), 0x00BE);
    assert_eq!(
        sha256_hex(DUMP),
        "f981456884771d05b7ec2e4e3f0a09310694f1a583a19f50f212f6626da91c65"
    );
}

#[test]
fn captured_requests_have_the_expected_bytes() {
    // Byte-for-byte against `_analysis/logs/frida_startup.jsonl` seq 2, 6, 7, 76.
    assert_eq!(
        Request::connect_status().to_bytes(),
        [
            0x08, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x4A
        ]
    );
    assert_eq!(
        Request::current_profile().to_bytes(),
        [
            0x08, 0x0E, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x3F
        ]
    );
    assert_eq!(
        Request::battery().to_bytes(),
        [
            0x08, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49
        ]
    );
    assert_eq!(
        Request::read_eeprom(0x0000, 10).unwrap().to_bytes(),
        [
            0x08, 0x08, 0, 0, 0, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x3B
        ]
    );
}

#[test]
fn battery_fixture_matches_the_live_capture() {
    // Capture: 04 00 00 00 02 5f 00 ... (report id 0x09 in front).
    let raw = response(0x04, 0x00, 0x0000, 2, &[0x5F, 0x00]);
    let resp = parse_response(&raw, Command::Battery).unwrap();
    assert_eq!(resp.payload(), &[0x5F, 0x00]);
    let percent = resp.payload()[0];
    let charging = resp.payload()[1] != 0;
    assert_eq!(percent, 95);
    assert!(!charging);
    assert!(is_response(&raw));
    assert!(!is_event(&raw));
}

#[test]
fn profile_and_connect_fixtures() {
    // Capture: 0e 00 00 00 01 00 ... → profile 0.
    let raw = response(0x0E, 0, 0, 1, &[0]);
    assert_eq!(parse_response(&raw, Command::CurrentProfile).unwrap().payload(), &[0]);
    // Connect: data[0] == 1 means online.
    let raw = response(0x03, 0, 0, 1, &[1]);
    assert_eq!(parse_response(&raw, Command::ConnectStatus).unwrap().payload(), &[1]);
}

#[test]
fn protocol_strictness() {
    let raw = response(0x04, 0, 0, 2, &[0x5F, 0]);
    // Wrong command.
    assert_eq!(
        Response::parse(&raw, Command::ReadEeprom),
        Err(ProtocolError::UnexpectedCommand { expected: 0x08, actual: 0x04 })
    );
    // Non-zero status.
    let bad_status = response(0x08, 0x05, 0, 2, &[0, 0]);
    assert_eq!(Response::parse(&bad_status, Command::ReadEeprom), Err(ProtocolError::DeviceStatus(5)));
    // Corrupt CRC.
    let mut bad_crc = raw;
    bad_crc[16] = bad_crc[16].wrapping_add(1);
    assert!(matches!(
        Response::parse(&bad_crc, Command::Battery),
        Err(ProtocolError::ChecksumMismatch { .. })
    ));
    // Wrong report id (an event report is never a response).
    let mut event = raw;
    event[0] = 0x0A;
    assert!(matches!(
        Response::parse(&event, Command::Battery),
        Err(ProtocolError::InvalidReportId { expected: 0x09, actual: 0x0A })
    ));
    // Wrong size.
    assert!(matches!(
        Response::parse(&raw[..16], Command::Battery),
        Err(ProtocolError::InvalidLength { .. })
    ));
    // Unknown / dangerous commands cannot be represented.
    for code in [0x01u8, 0x02, 0x09, 0x0F, 0x10] {
        assert!(Command::from_code(code).is_none());
    }
}

#[test]
fn config_decodes_the_captured_dump() {
    let cfg = sample();
    assert!(cfg.issues.is_empty(), "unexpected issues: {:?}", cfg.issues);
    assert_eq!(cfg.raw, DUMP);
    assert_eq!(cfg.polling_rate_hz, Some(250));
    assert_eq!(cfg.polling_rate_code, 4);
    assert_eq!(cfg.dpi_count, Some(6));
    assert_eq!(cfg.active_dpi_index, Some(3));
    assert_eq!(cfg.lod_mm, Some(1));
    assert_eq!(cfg.active_dpi_values(), vec![400, 800, 1600, 2400, 3200, 6400]);
    assert_eq!(
        cfg.dpi_stages.iter().map(|s| s.x_dpi.unwrap()).collect::<Vec<_>>(),
        vec![400, 800, 1600, 2400, 3200, 6400, 12000, 19000]
    );
    // Slot 7 uses flags 0x44 (X hi=1 in bits 3..2, Y hi=1 in bits 7..6) → 19000, not 6200.
    assert_eq!(cfg.dpi_stages[7].raw, [0x7B, 0x7B, 0x44, 0x1B]);
    assert_eq!((cfg.dpi_stages[7].x_dpi, cfg.dpi_stages[7].y_dpi), (Some(19000), Some(19000)));
    assert_eq!(cfg.debounce_ms, Some(8));
    assert_eq!(cfg.motion_sync, Some(true));
    assert_eq!(cfg.sleep_seconds, Some(30));
    assert_eq!(cfg.angle_snap, Some(false));
    assert_eq!(cfg.ripple_control, Some(false));
    assert_eq!(cfg.led_off_on_moving, Some(true));
    assert_eq!(cfg.colors.len(), 8);
    assert_eq!((cfg.colors[0].r, cfg.colors[0].g, cfg.colors[0].b), (0xFF, 0, 0));
    assert!(cfg.colors.iter().all(|c| c.checksum_ok));
    assert_eq!(cfg.key_slots.len(), 16);
    assert_eq!(cfg.key_slots[0].raw, [0x01, 0x01, 0x00, 0x53]);
    assert_eq!(cfg.lighting_raw.len(), 9);
    assert_eq!(cfg.dpi_effect_raw.len(), 20);
    assert_eq!(cfg.tail_raw.len(), 9);
    // Serializable snapshot config round-trips through JSON (raw as hex).
    let json = serde_json::to_string(&cfg).unwrap();
    assert!(json.contains("\"raw\":\"0451064f0352"));
    assert_eq!(serde_json::from_str::<MouseConfig>(&json).unwrap(), cfg);
}

#[test]
fn corrupt_checksums_are_reported_not_silently_dropped() {
    let mut raw = DUMP.to_vec();
    raw[1] = 0; // polling pair check byte
    raw[0x0C + 3] ^= 0xFF; // stage 0 checksum
    raw[0x2C + 3] ^= 0xFF; // colour 0 checksum
    raw[0x60 + 3] ^= 0xFF; // key 0 checksum
    let cfg = MouseConfig::parse(&raw).unwrap();
    assert_eq!(cfg.raw, raw);
    assert_eq!(cfg.polling_rate_hz, None);
    assert_eq!(cfg.dpi_stages[0].x_dpi, None);
    assert!(!cfg.dpi_stages[0].checksum_ok);
    assert!(!cfg.colors[0].checksum_ok);
    assert!(!cfg.key_slots[0].checksum_ok);
    // Other fields still decode.
    assert_eq!(cfg.dpi_count, Some(6));
    assert_eq!(cfg.dpi_stages[1].x_dpi, Some(800));
    assert!(cfg.issues.iter().any(|i| i.field == "polling_rate"));
    assert!(cfg.issues.iter().any(|i| i.field == "dpi_stage[0]"));
    assert!(cfg.issues.iter().any(|i| i.field == "color[0]"));
    assert!(cfg.issues.iter().any(|i| i.field == "key_slot[0]"));
}

#[test]
fn dpi_codec_vectors_from_the_pmw3395_analysis() {
    // 26000 → 07 07 88 bf; 19000 → 7b 7b 44 1b; 12000 → ef ef 00 77.
    assert_eq!(DpiCodec::encode_stage(26000, 26000, 0).unwrap(), [0x07, 0x07, 0x88, 0xBF]);
    assert_eq!(DpiCodec::encode_stage(19000, 19000, 0).unwrap(), [0x7B, 0x7B, 0x44, 0x1B]);
    assert_eq!(DpiCodec::encode_stage(12000, 12000, 0).unwrap(), [0xEF, 0xEF, 0x00, 0x77]);
    // 12800 / 12850 high-bit boundary, linked XY.
    assert_eq!(DpiCodec::encode_stage(12800, 12800, 0).unwrap(), [0xFF, 0xFF, 0x00, 0x57]);
    assert_eq!(DpiCodec::encode_stage(12850, 12850, 0).unwrap(), [0x00, 0x00, 0x44, 0x11]);
    // XY asymmetric vectors from reference.py.
    assert_eq!(DpiCodec::encode_stage(16000, 8000, 0).unwrap(), [0x3F, 0x9F, 0x04, 0x73]);
    assert_eq!(DpiCodec::encode_stage(26000, 6400, 0).unwrap(), [0x07, 0x7F, 0x08, 0xC7]);
    // 19000 is not 6200.
    assert_ne!(DpiCodec::encode_stage(6200, 6200, 0).unwrap(), [0x7B, 0x7B, 0x44, 0x1B]);
    assert_eq!(DpiCodec::encode_stage(6200, 6200, 0).unwrap(), [0x7B, 0x7B, 0x00, 0x5F]);

    // edit_record vectors: preserve the unedited axis and reserved bits.
    assert_eq!(DpiCodec::edit_stage([0x7B, 0x7B, 0x44, 0x1B], Some(8000), None).unwrap(), [0x9F, 0x7B, 0x40, 0xFB]);
    assert_eq!(DpiCodec::edit_stage([0x7B, 0x7B, 0x44, 0x1B], None, Some(8000)).unwrap(), [0x7B, 0x9F, 0x04, 0x37]);
    assert_eq!(DpiCodec::edit_stage([0x07, 0x07, 0x22, 0x25], Some(800), None).unwrap(), [0x0F, 0x07, 0x22, 0x1D]);

    // Full supported range round-trips with the correct flags layout.
    let mut count = 0;
    let mut dpi = DPI_MIN;
    while dpi <= DPI_MAX {
        let raw = DpiCodec::encode_stage(dpi, dpi, 0).unwrap();
        let d = DpiCodec::decode_stage(raw);
        assert!(d.checksum_ok);
        assert_eq!((d.x_dpi, d.y_dpi), (dpi, dpi));
        count += 1;
        dpi += 50;
    }
    assert_eq!(count, 520);
}

#[test]
fn draft_from_config_is_clean_and_noop() {
    let cfg = sample();
    let draft = ConfigDraft::from_config(&cfg);
    assert!(draft.validate().is_empty(), "{:?}", draft.validate());
    assert_eq!(draft.dpi_colors.len(), 8);
    assert_eq!(draft.dpi_colors[0], [0xFF, 0, 0]);
    assert_eq!(draft.dpi_stages[7], DpiStageDraft::linked(19000));
    let plan = plan_patch(&cfg, &draft).unwrap();
    assert!(plan.items.is_empty());
    assert_eq!(plan.expected, DUMP);
    let report = dry_run_draft(&cfg, &draft).unwrap();
    assert!(report.dry_run && report.patches.is_empty() && !report.verified && report.readback.is_none());
}

#[test]
fn plan_only_changes_requested_fields() {
    let cfg = sample();
    let mut draft = ConfigDraft::from_config(&cfg);
    draft.polling_rate_hz = Some(1000);
    draft.debounce_ms = Some(4);
    draft.motion_sync = Some(false);
    draft.sleep_seconds = Some(600);
    draft.angle_snap = Some(true);
    draft.ripple_control = Some(true);
    draft.led_off_on_moving = Some(false);
    draft.lod_mm = Some(2);
    let plan = plan_patch(&cfg, &draft).unwrap();
    let summary: Vec<(u16, Vec<u8>)> = plan.items.iter().map(|i| (i.addr, i.data.clone())).collect();
    assert_eq!(
        summary,
        vec![
            (0x0000, vec![0x01, 0x54]), // 1000 Hz
            (0x000A, vec![0x02, 0x53]), // LOD 2 mm
            (0x00A9, vec![0x04, 0x51]), // debounce 4 ms
            (0x00AB, vec![0x00, 0x55]), // motion sync off
            (0x00AD, vec![0x3C, 0x19]), // 600 s → raw 60
            (0x00AF, vec![0x01, 0x54]), // angle snap on
            (0x00B1, vec![0x01, 0x54]), // ripple on
            (0x00B3, vec![0x00, 0x55]), // LED off while moving off
        ]
    );
    // Every other byte is preserved.
    for off in 0..190 {
        let targeted = plan.items.iter().any(|i| off >= i.addr as usize && off < i.addr as usize + i.data.len());
        if !targeted {
            assert_eq!(plan.expected[off], DUMP[off], "offset 0x{off:04X}");
        }
    }
    assert_eq!(polling_hz_to_code(1000), Some(1));
    assert_eq!(pair_from_value(0x04), [0x04, 0x51]);
}

#[test]
fn dpi_and_color_edits_produce_the_correct_bytes() {
    let cfg = sample();
    let mut draft = ConfigDraft::from_config(&cfg);
    draft.dpi_stages[0] = DpiStageDraft::linked(800);
    draft.dpi_stages[7] = DpiStageDraft::linked(26000); // 19000 → 26000
    draft.dpi_colors[0] = [0x12, 0x34, 0x56];
    draft.dpi_colors[7] = [0, 0, 0];
    let plan = plan_patch(&cfg, &draft).unwrap();
    assert_eq!(
        plan.items.iter().map(|i| (i.addr, i.data.as_slice(), i.field.as_str())).collect::<Vec<_>>(),
        vec![
            (0x000C, [0x0F, 0x0F, 0x00, 0x37].as_slice(), "dpi_stages[0]"),
            (0x0028, [0x07, 0x07, 0x88, 0xBF].as_slice(), "dpi_stages[7]"),
            (0x002C, [0x12, 0x34, 0x56, 0xB9].as_slice(), "dpi_colors[0]"),
            (0x0048, [0x00, 0x00, 0x00, 0x55].as_slice(), "dpi_colors[7]"),
        ]
    );
    // The expected image decodes back to the requested values.
    let new_cfg = MouseConfig::parse(&plan.expected).unwrap();
    assert!(new_cfg.issues.is_empty(), "{:?}", new_cfg.issues);
    assert_eq!(new_cfg.dpi_stages[0].x_dpi, Some(800));
    assert_eq!(new_cfg.dpi_stages[7].x_dpi, Some(26000));
    assert_eq!(new_cfg.dpi_stages[7].y_dpi, Some(26000));
    assert_eq!((new_cfg.colors[0].r, new_cfg.colors[0].g, new_cfg.colors[0].b), (0x12, 0x34, 0x56));
    assert_eq!((new_cfg.colors[7].r, new_cfg.colors[7].g, new_cfg.colors[7].b), (0, 0, 0));
    assert!(new_cfg.colors.iter().all(|c| c.checksum_ok));
    assert_eq!(new_cfg.dpi_stages[1].raw, cfg.dpi_stages[1].raw);
    assert_eq!(new_cfg.colors[3].raw, cfg.colors[3].raw);
}

#[test]
fn dpi_xy_and_preservation_semantics() {
    let cfg = sample();
    // Linked X-only mirrors Y.
    let mut draft = ConfigDraft::from_config(&cfg);
    draft.dpi_stages[0] = DpiStageDraft { x_dpi: Some(800), y_dpi: None };
    assert_eq!(plan_patch(&cfg, &draft).unwrap().items[0].data, vec![0x0F, 0x0F, 0x00, 0x37]);
    // X-only while Y is unchanged from the original (stage 7, 19000): only X bytes move.
    draft.dpi_stages[7] = DpiStageDraft { x_dpi: Some(8000), y_dpi: Some(19000) };
    let plan = plan_patch(&cfg, &draft).unwrap();
    let stage7 = plan.items.iter().find(|i| i.addr == 0x28).unwrap();
    assert_eq!(stage7.data, vec![0x9F, 0x7B, 0x40, 0xFB]);
    // Y-only keeps X.
    let mut draft = ConfigDraft::from_config(&cfg);
    draft.dpi_stages[0] = DpiStageDraft { x_dpi: None, y_dpi: Some(19000) };
    let plan = plan_patch(&cfg, &draft).unwrap();
    assert_eq!(plan.items[0].data, vec![0x07, 0x7B, 0x40, 0x93]);
    let d = DpiCodec::decode_stage(plan.items[0].data.as_slice().try_into().unwrap());
    assert_eq!((d.x_dpi, d.y_dpi), (400, 19000));
    assert!(d.checksum_ok);
    // Unedited axes and reserved bits survive an edit.
    let mut raw = DUMP.to_vec();
    raw[0x10 + 2] = 0x22;
    raw[0x10 + 3] = DpiCodec::stage_checksum(raw[0x10], raw[0x11], raw[0x12]);
    let cfg2 = MouseConfig::parse(&raw).unwrap();
    let mut draft = ConfigDraft::from_config(&cfg2);
    draft.dpi_stages[1] = DpiStageDraft { x_dpi: Some(1600), y_dpi: Some(800) };
    let plan = plan_patch(&cfg2, &draft).unwrap();
    assert_eq!(plan.items[0].data, vec![0x1F, 0x0F, 0x22, 0x05]);
}

#[test]
fn validation_rejects_unsupported_edits_before_planning() {
    let cfg = sample();
    // 2000 Hz is decoded but not writable; 26050/49/51/26100 DPI are invalid;
    // non-multiple-of-10 sleep and out-of-range debounce/LOD/count are invalid.
    let cases: Vec<(ConfigDraft, &str)> = vec![
        (ConfigDraft { polling_rate_hz: Some(2000), ..ConfigDraft::from_config(&cfg) }, "polling_rate_hz"),
        (ConfigDraft { dpi_count: Some(9), ..ConfigDraft::from_config(&cfg) }, "dpi_count"),
        (ConfigDraft { active_dpi_index: Some(7), dpi_count: Some(6), ..ConfigDraft::from_config(&cfg) }, "active_dpi_index"),
        (ConfigDraft { lod_mm: Some(3), ..ConfigDraft::from_config(&cfg) }, "lod_mm"),
        (ConfigDraft { debounce_ms: Some(17), ..ConfigDraft::from_config(&cfg) }, "debounce_ms"),
        (ConfigDraft { sleep_seconds: Some(15), ..ConfigDraft::from_config(&cfg) }, "sleep_seconds"),
        (ConfigDraft { dpi_colors: vec![[1, 2, 3]; 7], ..ConfigDraft::from_config(&cfg) }, "dpi_colors"),
    ];
    for (draft, field) in cases {
        match plan_patch(&cfg, &draft).unwrap_err() {
            ApplyError::Validation(issues) => {
                assert!(issues.iter().any(|i| i.field == field), "missing {field}: {issues:?}");
            }
            other => panic!("expected validation error for {field}, got {other:?}"),
        }
    }
    for bad in [0u16, 49, 51, 26050, 26100] {
        let mut draft = ConfigDraft::from_config(&cfg);
        draft.dpi_stages[0] = DpiStageDraft::linked(bad);
        assert!(matches!(plan_patch(&cfg, &draft), Err(ApplyError::Validation(_))), "{bad}");
    }
    // Lowering the DPI count below the existing active index is refused unless
    // the active index is moved too.
    let draft = ConfigDraft { dpi_count: Some(2), ..ConfigDraft::from_config(&cfg) };
    assert!(matches!(plan_patch(&cfg, &draft), Err(ApplyError::Validation(_))));
    let draft = ConfigDraft { dpi_count: Some(2), active_dpi_index: Some(1), ..ConfigDraft::from_config(&cfg) };
    let plan = plan_patch(&cfg, &draft).unwrap();
    assert_eq!(plan.items.iter().map(|i| i.addr).collect::<Vec<_>>(), vec![0x02, 0x04]);
}

#[test]
fn apply_safe_offsets_are_inside_the_decoded_window_and_labelled() {
    // The exported constant table documents every offset plan_patch may emit.
    assert!(!APPLY_SAFE_OFFSETS.is_empty());
    for (addr, len, field) in APPLY_SAFE_OFFSETS {
        assert!(*addr as usize + *len <= 0xBE, "{field} out of window");
        assert!((1..=10).contains(len), "{field} invalid length {len}");
    }
    // Sanity: no read-only block is listed.
    for (addr, len, _) in APPLY_SAFE_OFFSETS {
        let start = *addr as usize;
        let end = start + *len;
        for (ro_start, ro_end, name) in [
            (0x4Cusize, 0x60usize, "dpi effect"),
            (0x78, 0xA0, "non-existent K7+ / fixed key slots"),
            (0xB5, 0xBE, "tail"),
        ] {
            assert!(end <= ro_start || start >= ro_end, "read-only {name} overlaps {start:#x}..{end:#x}");
        }
    }
    // HEX helper used by the CLI renders as expected.
    assert_eq!(hex_spaced(&[0x04, 0x51]), "04 51");
    // The read-only blocks are preserved by every plan built in this suite.
    let cfg = sample();
    let mut draft = ConfigDraft::from_config(&cfg);
    draft.polling_rate_hz = Some(500);
    let plan = plan_patch(&cfg, &draft).unwrap();
    assert_eq!(&plan.expected[0x4C..0xA0], &DUMP[0x4C..0xA0]);
    assert_eq!(&plan.expected[0xB5..0xBE], &DUMP[0xB5..0xBE]);
}
