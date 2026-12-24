//! Hardware tests. They are **ignored** by default so `cargo test` never talks
//! to the mouse. Run them explicitly with `--ignored`.
//!
//! ```text
//! cargo test -p g920-studio --test hardware -- --ignored --nocapture --test-threads=1
//! ```
//!
//! * `live_readonly_snapshot` only sends read-only commands (0x03/0x04/0x08/0x0E).
//!   When both wired and 2.4G links are enumerated (cable attached while the
//!   receiver is still present) `DeviceSession::open` probes both with 0x03
//!   and selects the responsive link; this test prints which one it picked.
//! * `live_same_value_write_roundtrip` additionally sends `0x07` to write the
//!   **exact bytes that were just read** back to the same address (an
//!   idempotent no-op write) and reads the full 190 bytes again. It is double
//!   gated: it must be run with `--ignored` **and** `XST_ALLOW_WRITE_TEST=1`.
//!   It is never run as part of the normal test suite.

use g920_studio::core::{
    read_snapshot, sha256_hex, DeviceSession, MouseConfig, CONFIG_BASE, CONFIG_LEN,
    OFF_DEBOUNCE, PRODUCT_ID_WIRED, PRODUCT_ID_WIRELESS,
};

#[test]
#[ignore = "requires a connected XST G920PRO; read-only hardware test"]
fn live_readonly_snapshot() {
    let mut session = DeviceSession::open().expect("open XST G920PRO (is OemDrv closed?)");
    assert!(session.command_interface().is_command());
    assert!(session.notify_interface().is_notify());
    assert_eq!(session.command_interface().usage_page, 0xFF02);
    assert_eq!(session.command_interface().usage, 0x0002);
    assert_eq!(session.notify_interface().usage_page, 0xFF01);
    assert_eq!(session.notify_interface().usage, 0x0000);

    let connected = session.read_connect_status().expect("0x03 connect status");
    let battery = session.read_battery().expect("0x04 battery");
    let profile = session.read_current_profile().expect("0x0E profile");
    let eeprom = session.read_config().expect("0x08 EEPROM 0x0000..0x00BD");
    assert_eq!(eeprom.len(), CONFIG_LEN);
    let config = MouseConfig::parse(&eeprom).expect("decode config");
    assert_eq!(config.raw, eeprom);

    let snapshot = session.read_snapshot().expect("read_snapshot");
    assert_eq!(snapshot.eeprom.len(), CONFIG_LEN);
    assert_eq!(snapshot.eeprom_sha256, sha256_hex(&snapshot.eeprom));
    assert_eq!(snapshot.config.raw, snapshot.eeprom);
    assert!(
        matches!(snapshot.product_id, PRODUCT_ID_WIRELESS | PRODUCT_ID_WIRED),
        "expected a 25A7:FA7C or 25A7:FA7B link, got 0x{:04X}",
        snapshot.product_id
    );
    assert_eq!(snapshot.profile, profile);
    assert_eq!(snapshot.connected, connected);
    assert_eq!(snapshot.battery, battery);
    // Structural invariants only: the live values may legitimately change.
    assert_eq!(snapshot.config.dpi_stages.len(), 8);
    assert_eq!(snapshot.config.colors.len(), 8);
    assert_eq!(snapshot.config.key_slots.len(), 16);
    assert_eq!(snapshot.config.raw.len(), 0xBE);
    // Do not pin a hash here: users legitimately edit DPI colours / values via
    // the GUI. The immutable initial baseline is pinned by the offline fixture
    // and core_contract tests instead. The live SHA is printed below.

    println!(
        "live: pid=0x{:04X} connected={} battery={}% charging={} profile={} polling={:?} dpi_count={:?} active={:?} stages={:?} issues={} sha256={}",
        snapshot.product_id,
        snapshot.connected,
        snapshot.battery.percent,
        snapshot.battery.charging,
        snapshot.profile,
        snapshot.config.polling_rate_hz,
        snapshot.config.dpi_count,
        snapshot.config.active_dpi_index,
        snapshot.config.dpi_stages.iter().map(|s| s.x_dpi).collect::<Vec<_>>(),
        snapshot.config.issues.len(),
        snapshot.eeprom_sha256
    );

    // The free function opens and closes its own session.
    let again = read_snapshot().expect("read_snapshot() free function");
    assert_eq!(again.eeprom_sha256, snapshot.eeprom_sha256);
    session.close();
}

#[test]
#[ignore = "writes the same bytes back; requires --ignored AND XST_ALLOW_WRITE_TEST=1"]
fn live_same_value_write_roundtrip() {
    if std::env::var("XST_ALLOW_WRITE_TEST").as_deref() != Ok("1") {
        eprintln!("skipped: set XST_ALLOW_WRITE_TEST=1 to allow an idempotent same-value 0x07 write");
        return;
    }
    let mut session = DeviceSession::open().expect("open XST G920PRO");
    let before = session.read_config().expect("read config before");
    assert_eq!(before.len(), CONFIG_LEN);

    // Write back the exact debounce pair that was just read (no semantic change).
    let pair = &before[OFF_DEBOUNCE..OFF_DEBOUNCE + 2];
    println!("same-value write test: 0x{OFF_DEBOUNCE:04X} <- {:02x?}", pair);
    session.write_eeprom(OFF_DEBOUNCE as u16, pair).expect("same-value write_eeprom");

    let after = session.read_config().expect("read config after");
    assert_eq!(after, before, "a same-value write must not change any EEPROM byte");
    let config = MouseConfig::parse(&after).expect("decode after");
    assert_eq!(config.debounce_ms, MouseConfig::parse(&before).unwrap().debounce_ms);
    assert_eq!(config.raw.len(), CONFIG_LEN);
    println!("same-value write round-trip OK: sha256={}", sha256_hex(&after));
    let _ = CONFIG_BASE;
}
