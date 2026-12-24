//! `xstctl` – read-mostly command line tool for the XST G920PRO (JM03 + PMW3395).
//!
//! All commands are read-only except `apply --draft FILE --yes`, which is the
//! only way this binary can send an EEPROM write (`0x07`). `apply` without
//! `--yes` is either a dry run (`--dry-run`) or refuses to run.

use std::collections::HashMap;
use std::process::ExitCode;

use g920_studio::core::{
    apply_draft, dry_run_draft, hex_encode, hex_spaced, list_devices, sha256_hex, ConfigDraft,
    DeviceSession, DeviceSnapshot, HidError, InterfaceInfo, MouseConfig, PatchPlan,
    OFF_ACTIVE_DPI, OFF_ANGLE_SNAP, OFF_COLORS, OFF_DEBOUNCE, OFF_DPI_COUNT, OFF_DPI_EFFECT,
    OFF_DPI_STAGES, OFF_KEYS, OFF_LED_OFF_MOVING, OFF_LIGHTING, OFF_LOD, OFF_MOTION_SYNC,
    OFF_POLLING, OFF_RIPPLE, OFF_SLEEP, OFF_TAIL, PRODUCT_ID_WIRED, PRODUCT_ID_WIRELESS,
    VENDOR_ID,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = r#"xstctl - XST G920PRO / JM03 configuration tool

USAGE:
  xstctl list [--json]
      Enumerate the receiver's HID interfaces (25a7:fa7c / 25a7:fa7b).

  xstctl probe [--json] [--timeout-ms N]
      Open the device and print link, battery, profile and decoded config.

  xstctl read [--json] [--timeout-ms N]
      Print the complete DeviceSnapshot as JSON (machine readable).

  xstctl status [--json] [--timeout-ms N]
      Print only link, battery and current profile.

  xstctl dump [--start ADDR] [--length N] [--out PATH] [--json] [--timeout-ms N]
      Read an EEPROM range (default 0x0000, 0xbe = 190 bytes), print a hex dump
      and optionally write the raw bytes to PATH. Read-only.

  xstctl decode --dump FILE [--draft] [--json]
      Decode a saved 190-byte EEPROM dump without a device. With --draft print
      a ConfigDraft JSON that can be edited and passed to `apply --draft`.

  xstctl export-draft [--out PATH] [--timeout-ms N]
      Read the device and print (or save) the current ConfigDraft JSON.

  xstctl apply --draft FILE [--dry-run | --yes] [--from-dump FILE] [--json]
               [--timeout-ms N]
      Plan (and optionally perform) an edit from a ConfigDraft JSON file.
        --dry-run        show the planned EEPROM writes, send no write command.
        --yes            actually write; requires a connected device.
        --from-dump FILE with --dry-run: plan against a saved dump offline.
      Without --dry-run the command refuses to run unless --yes is given.

  xstctl --help | --version

All commands except `apply --yes` only send the read-only commands 0x03, 0x04,
0x08 and 0x0E. `0x07` (EEPROM write) is sent only by `apply --yes`.
"#;

struct FlagSet {
    positional: Vec<String>,
    flags: HashMap<String, Option<String>>,
}

fn parse_flags(args: &[String], value_flags: &[&str], bool_flags: &[&str]) -> Result<FlagSet, String> {
    let mut positional = Vec::new();
    let mut flags: HashMap<String, Option<String>> = HashMap::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if value_flags.contains(&arg.as_str()) {
            let value = args
                .get(i + 1)
                .ok_or_else(|| format!("option {arg} needs a value"))?;
            flags.insert(arg.clone(), Some(value.clone()));
            i += 2;
        } else if bool_flags.contains(&arg.as_str()) || arg == "--help" || arg == "-h" || arg == "--version" {
            flags.insert(arg.clone(), None);
            i += 1;
        } else if arg.starts_with("--") {
            return Err(format!("unknown option {arg}"));
        } else {
            positional.push(arg.clone());
            i += 1;
        }
    }
    Ok(FlagSet { positional, flags })
}

impl FlagSet {
    fn has(&self, name: &str) -> bool {
        self.flags.contains_key(name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.flags.get(name).and_then(|v| v.as_deref())
    }
}

fn parse_u32(value: &str, what: &str) -> Result<u32, String> {
    let trimmed = value.trim();
    let parsed = if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16)
    } else {
        trimmed.parse::<u32>()
    };
    parsed.map_err(|_| format!("invalid {what} '{value}' (use decimal or 0x-prefixed hex)"))
}

fn read_file(path: &str, what: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {what} '{path}': {e}"))
}

fn write_file(path: &str, data: &[u8], what: &str) -> Result<(), String> {
    std::fs::write(path, data).map_err(|e| format!("cannot write {what} '{path}': {e}"))
}

fn json_pretty<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|e| format!("JSON serialisation failed: {e}"))
}

fn hexdump(data: &[u8], base: usize) -> String {
    let mut out = String::new();
    for (row, chunk) in data.chunks(16).enumerate() {
        let addr = base + row * 16;
        let hex = chunk.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
        let ascii: String = chunk
            .iter()
            .map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' })
            .collect();
        out.push_str(&format!("{addr:04x}: {hex:<47}  {ascii}\n"));
    }
    out
}

fn on_off(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "on",
        Some(false) => "off",
        None => "?",
    }
}

fn opt_u8(value: Option<u8>) -> String {
    value.map(|v| v.to_string()).unwrap_or_else(|| "?".into())
}

fn print_config_summary(config: &MouseConfig) {
    println!("polling rate : {} Hz (code 0x{:02x})", config.polling_rate_hz.map(|v| v.to_string()).unwrap_or_else(|| "?".into()), config.polling_rate_code);
    println!(
        "dpi count    : {}   active index: {} (0-based)",
        opt_u8(config.dpi_count),
        opt_u8(config.active_dpi_index)
    );
    let stages: Vec<String> = config
        .dpi_stages
        .iter()
        .enumerate()
        .map(|(i, s)| match (s.x_dpi, s.y_dpi) {
            (Some(x), Some(y)) if x == y => format!("[{i}] {x}"),
            (Some(x), Some(y)) => format!("[{i}] X={x} Y={y}"),
            _ => format!("[{i}] ?"),
        })
        .collect();
    println!("dpi stages   : {}", stages.join(", "));
    println!("lod          : {} mm", opt_u8(config.lod_mm));
    println!("debounce     : {} ms", opt_u8(config.debounce_ms));
    println!("motion sync  : {}", on_off(config.motion_sync));
    println!(
        "sleep        : {}",
        config.sleep_seconds.map(|v| format!("{v} s")).unwrap_or_else(|| "?".into())
    );
    println!("angle snap   : {}", on_off(config.angle_snap));
    println!("ripple ctrl  : {}", on_off(config.ripple_control));
    println!("led off move : {}", on_off(config.led_off_on_moving));
    let colors: Vec<String> = config
        .colors
        .iter()
        .map(|c| format!("#{:02x}{:02x}{:02x}{}", c.r, c.g, c.b, if c.checksum_ok { "" } else { "!" }))
        .collect();
    println!("dpi colors   : {}", colors.join(" "));
    println!(
        "keys raw     : {} slots, {} checksum issue(s); bad slots: {}",
        config.key_slots.len(),
        config.key_slots.iter().filter(|k| !k.checksum_ok).count(),
        config
            .key_slots
            .iter()
            .filter(|k| !k.checksum_ok)
            .map(|k| k.index.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    println!("lighting raw : {}", hex_spaced(&config.lighting_raw));
    println!("dpi effect   : {}", hex_spaced(&config.dpi_effect_raw));
    println!("tail raw     : {}", hex_spaced(&config.tail_raw));
    if config.issues.is_empty() {
        println!("config issues: none");
    } else {
        println!("config issues: {}", config.issues.len());
        for issue in &config.issues {
            println!("  - @0x{:04x} {}: {}", issue.offset, issue.field, issue.message);
        }
    }
}

fn print_snapshot(snapshot: &DeviceSnapshot) {
    println!(
        "device       : {:04x}:{:04x} {}",
        snapshot.vendor_id,
        snapshot.product_id,
        snapshot.product_string.as_deref().unwrap_or("(no product string)")
    );
    println!("command if   : {}", snapshot.command_interface.path);
    println!("notify if    : {}", snapshot.notify_interface.path);
    println!("captured at  : {}", snapshot.captured_at);
    println!("link         : {}", if snapshot.connected { "connected" } else { "NOT connected" });
    println!(
        "battery      : {}% ({})",
        snapshot.battery.percent,
        if snapshot.battery.charging { "charging" } else { "not charging" }
    );
    println!("profile      : {}", snapshot.profile);
    println!(
        "eeprom       : {} bytes  sha256={}",
        snapshot.eeprom.len(),
        snapshot.eeprom_sha256
    );
    print_config_summary(&snapshot.config);
    if !snapshot.warnings.is_empty() {
        println!("warnings     :");
        for warning in &snapshot.warnings {
            println!("  - {warning}");
        }
    }
}

fn print_interfaces(interfaces: &[InterfaceInfo]) {
    if interfaces.is_empty() {
        println!("no 25a7:fa7c / 25a7:fa7b HID interfaces found");
        return;
    }
    println!(
        "{:>2}  {:<6} {:<6} {:<7} {:<7} {:<7} {:<5} {}",
        "#", "pid", "page", "usage", "iface", "role", "in", "path"
    );
    for (i, info) in interfaces.iter().enumerate() {
        println!(
            "{:>2}  0x{:04x} 0x{:04x} 0x{:04x}  {:<7} {:<7} {:<5} {}",
            i,
            info.product_id,
            info.usage_page,
            info.usage,
            info.interface_number,
            info.role(),
            if info.is_command() || info.is_notify() { "yes" } else { "no" },
            info.path
        );
    }
    let cmd = interfaces.iter().filter(|i| i.is_command()).count();
    let notify = interfaces.iter().filter(|i| i.is_notify()).count();
    println!("command collections: {cmd}, notification collections: {notify}");
}

fn print_plan(plan: &PatchPlan) {
    let expected_sha = sha256_hex(&plan.expected);
    if plan.items.is_empty() {
        println!("no changes: the draft matches the current configuration (0 patches)");
    } else {
        println!("{} patch(es):", plan.items.len());
        for item in &plan.items {
            println!(
                "  {:<24} 0x{:04x}  {:>2} B  {}",
                item.field,
                item.addr,
                item.data.len(),
                hex_spaced(&item.data)
            );
        }
    }
    println!("expected eeprom sha256: {expected_sha}");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("xstctl: {e}");
            ExitCode::from(e.exit_code())
        }
    }
}

enum CliError {
    Usage(String),
    Runtime(String),
}

impl CliError {
    fn exit_code(&self) -> u8 {
        match self {
            CliError::Usage(_) => 2,
            CliError::Runtime(_) => 1,
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Usage(m) | CliError::Runtime(m) => write!(f, "{m}"),
        }
    }
}

impl From<HidError> for CliError {
    fn from(e: HidError) -> Self {
        CliError::Runtime(e.to_string())
    }
}

impl From<String> for CliError {
    fn from(message: String) -> Self {
        CliError::Runtime(message)
    }
}

fn with_timeout(session: &mut DeviceSession, flags: &FlagSet) -> Result<(), CliError> {
    if let Some(raw) = flags.value("--timeout-ms") {
        let ms = parse_u32(raw, "--timeout-ms").map_err(CliError::Usage)? as u64;
        if !(50..=60_000).contains(&ms) {
            return Err(CliError::Usage("--timeout-ms must be between 50 and 60000".into()));
        }
        session.set_timeout_ms(ms);
        session.set_write_timeout_ms(ms.max(500));
    }
    Ok(())
}

fn run(args: &[String]) -> Result<u8, CliError> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        println!("{HELP}");
        return Ok(0);
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!("xstctl {VERSION}");
        return Ok(0);
    }
    let command = args[0].as_str();
    let rest = &args[1..];

    match command {
        "list" => cmd_list(rest),
        "probe" => cmd_probe(rest, false),
        "read" => cmd_probe(rest, true),
        "status" => cmd_status(rest),
        "dump" => cmd_dump(rest),
        "decode" => cmd_decode(rest),
        "export-draft" => cmd_export_draft(rest),
        "apply" => cmd_apply(rest),
        other => Err(CliError::Usage(format!(
            "unknown command '{other}' (try `xstctl --help`)"
        ))),
    }
}

fn cmd_list(args: &[String]) -> Result<u8, CliError> {
    let parsed = parse_flags(args, &[], &["--json"]).map_err(CliError::Usage)?;
    if !parsed.positional.is_empty() {
        return Err(CliError::Usage("list takes no positional arguments".into()));
    }
    let interfaces = list_devices().map_err(|e| CliError::Runtime(e.to_string()))?;
    if parsed.has("--json") {
        let body = serde_json::json!({
            "vendor_id": format!("0x{:04x}", VENDOR_ID),
            "product_ids": [format!("0x{:04x}", PRODUCT_ID_WIRELESS), format!("0x{:04x}", PRODUCT_ID_WIRED)],
            "interfaces": interfaces,
        });
        println!("{}", json_pretty(&body).map_err(CliError::Runtime)?);
    } else {
        print_interfaces(&interfaces);
    }
    Ok(0)
}

fn cmd_probe(args: &[String], json_default: bool) -> Result<u8, CliError> {
    let parsed = parse_flags(args, &["--timeout-ms"], &["--json"]).map_err(CliError::Usage)?;
    if !parsed.positional.is_empty() {
        return Err(CliError::Usage("probe/read take no positional arguments".into()));
    }
    let json = json_default || parsed.has("--json");
    let mut session = DeviceSession::open()?;
    with_timeout(&mut session, &parsed)?;
    let snapshot = session.read_snapshot()?;
    if json {
        println!("{}", json_pretty(&snapshot).map_err(CliError::Runtime)?);
    } else {
        print_snapshot(&snapshot);
    }
    Ok(0)
}

fn cmd_status(args: &[String]) -> Result<u8, CliError> {
    let parsed = parse_flags(args, &["--timeout-ms"], &["--json"]).map_err(CliError::Usage)?;
    if !parsed.positional.is_empty() {
        return Err(CliError::Usage("status takes no positional arguments".into()));
    }
    let mut session = DeviceSession::open()?;
    with_timeout(&mut session, &parsed)?;
    let connected = session.read_connect_status()?;
    let battery = session.read_battery()?;
    let profile = session.read_current_profile()?;
    if parsed.has("--json") {
        let body = serde_json::json!({
            "vendor_id": format!("0x{:04x}", session.command_interface().vendor_id),
            "product_id": format!("0x{:04x}", session.command_interface().product_id),
            "connected": connected,
            "battery": battery,
            "profile": profile,
        });
        println!("{}", json_pretty(&body).map_err(CliError::Runtime)?);
    } else {
        println!("link     : {}", if connected { "connected" } else { "NOT connected" });
        println!(
            "battery  : {}% ({})",
            battery.percent,
            if battery.charging { "charging" } else { "not charging" }
        );
        println!("profile  : {profile}");
    }
    Ok(0)
}

fn cmd_dump(args: &[String]) -> Result<u8, CliError> {
    let parsed = parse_flags(
        args,
        &["--start", "--length", "--out", "--timeout-ms"],
        &["--json"],
    )
    .map_err(CliError::Usage)?;
    if !parsed.positional.is_empty() {
        return Err(CliError::Usage("dump takes no positional arguments".into()));
    }
    let start = match parsed.value("--start") {
        Some(v) => parse_u32(v, "--start").map_err(CliError::Usage)?,
        None => 0,
    };
    if start > 0xFFFF {
        return Err(CliError::Usage("--start must be within 0x0000..=0xFFFF".into()));
    }
    let length = match parsed.value("--length") {
        Some(v) => parse_u32(v, "--length").map_err(CliError::Usage)? as usize,
        None => 0x00BE,
    };
    if length == 0 || length > 0x1_0000 - start as usize {
        return Err(CliError::Usage(format!(
            "--length must be 1..={} for start 0x{start:04X}",
            0x1_0000 - start as usize
        )));
    }

    let mut session = DeviceSession::open()?;
    with_timeout(&mut session, &parsed)?;
    let data = session.read_eeprom(start as u16, length)?;
    let hash = sha256_hex(&data);

    if let Some(out) = parsed.value("--out") {
        write_file(out, &data, "dump")?;
    }

    if parsed.has("--json") {
        let body = serde_json::json!({
            "start": start,
            "length": data.len(),
            "sha256": hash,
            "hex": hex_encode(&data),
            "out": parsed.value("--out"),
        });
        println!("{}", json_pretty(&body).map_err(CliError::Runtime)?);
    } else {
        print!("{}", hexdump(&data, start as usize));
        println!("read {} bytes from 0x{start:04x}; sha256={hash}", data.len());
        if let Some(out) = parsed.value("--out") {
            println!("wrote {} bytes to {out}", data.len());
        }
    }
    Ok(0)
}

fn load_dump_config(path: &str) -> Result<MouseConfig, CliError> {
    let bytes = read_file(path, "dump").map_err(CliError::Runtime)?;
    MouseConfig::parse(&bytes).map_err(|e| CliError::Runtime(format!("invalid dump: {e}")))
}

fn cmd_decode(args: &[String]) -> Result<u8, CliError> {
    let parsed = parse_flags(args, &["--dump"], &["--draft", "--json"]).map_err(CliError::Usage)?;
    if !parsed.positional.is_empty() {
        return Err(CliError::Usage("decode takes no positional arguments".into()));
    }
    let dump = parsed
        .value("--dump")
        .ok_or_else(|| CliError::Usage("decode requires --dump FILE".into()))?;
    let config = load_dump_config(dump)?;
    if parsed.has("--draft") {
        let draft = ConfigDraft::from_config(&config);
        println!("{}", json_pretty(&draft).map_err(CliError::Runtime)?);
    } else if parsed.has("--json") {
        println!("{}", json_pretty(&config).map_err(CliError::Runtime)?);
    } else {
        println!("dump         : {dump}");
        println!(
            "raw          : {} bytes  sha256={}",
            config.raw.len(),
            sha256_hex(&config.raw)
        );
        print_config_summary(&config);
    }
    Ok(0)
}

fn cmd_export_draft(args: &[String]) -> Result<u8, CliError> {
    let parsed = parse_flags(args, &["--out", "--timeout-ms"], &[]).map_err(CliError::Usage)?;
    if !parsed.positional.is_empty() {
        return Err(CliError::Usage("export-draft takes no positional arguments".into()));
    }
    let mut session = DeviceSession::open()?;
    with_timeout(&mut session, &parsed)?;
    let snapshot = session.read_snapshot()?;
    let draft = ConfigDraft::from_config(&snapshot.config);
    let text = json_pretty(&draft).map_err(CliError::Runtime)?;
    match parsed.value("--out") {
        Some(path) => {
            write_file(path, format!("{text}\n").as_bytes(), "draft")?;
            eprintln!("wrote draft JSON to {path}");
            eprintln!("edit values, then preview with: xstctl apply --draft {path} --dry-run");
        }
        None => println!("{text}"),
    }
    Ok(0)
}

fn cmd_apply(args: &[String]) -> Result<u8, CliError> {
    let parsed = parse_flags(
        args,
        &["--draft", "--from-dump", "--timeout-ms"],
        &["--dry-run", "--yes", "--json"],
    )
    .map_err(CliError::Usage)?;
    if !parsed.positional.is_empty() {
        return Err(CliError::Usage("apply takes no positional arguments".into()));
    }
    let draft_path = parsed
        .value("--draft")
        .ok_or_else(|| CliError::Usage("apply requires --draft FILE (see `xstctl export-draft`)".into()))?;
    let dry_run = parsed.has("--dry-run");
    let yes = parsed.has("--yes");
    if dry_run == yes {
        return Err(CliError::Usage(
            "apply: pass exactly one of --dry-run (preview; no write commands) or --yes (write to the device)".into(),
        ));
    }
    let draft_text = std::fs::read_to_string(draft_path)
        .map_err(|e| CliError::Runtime(format!("cannot read draft '{draft_path}': {e}")))?;
    let draft: ConfigDraft = serde_json::from_str(&draft_text)
        .map_err(|e| CliError::Runtime(format!("invalid draft JSON '{draft_path}': {e}")))?;

    // Offline dry run against a saved dump: no device needed.
    if let Some(dump_path) = parsed.value("--from-dump") {
        if !dry_run {
            return Err(CliError::Usage(
                "--from-dump is only allowed with --dry-run (it cannot write to a file)".into(),
            ));
        }
        let original = load_dump_config(dump_path)?;
        let report = dry_run_draft(&original, &draft)
            .map_err(|e| CliError::Runtime(format!("planning failed: {e}")))?;
        if parsed.has("--json") {
            println!("{}", json_pretty(&report).map_err(CliError::Runtime)?);
        } else {
            println!("dry run against {dump_path}: no device opened, no writes performed");
            print_plan(&PatchPlan {
                baseline: original.raw.clone(),
                expected: report.expected.clone(),
                items: report.patches.clone(),
            });
        }
        return Ok(0);
    }

    let mut session = DeviceSession::open()?;
    with_timeout(&mut session, &parsed)?;
    let snapshot = session.read_snapshot()?;
    if dry_run {
        let report = dry_run_draft(&snapshot.config, &draft)
            .map_err(|e| CliError::Runtime(format!("planning failed: {e}")))?;
        if parsed.has("--json") {
            println!("{}", json_pretty(&report).map_err(CliError::Runtime)?);
        } else {
            println!("dry run: no write command was sent");
            print_plan(&PatchPlan {
                baseline: snapshot.config.raw.clone(),
                expected: report.expected.clone(),
                items: report.patches.clone(),
            });
        }
        return Ok(0);
    }

    // --yes: the only code path in this binary that sends a write command.
    let report = apply_draft(&mut session, &snapshot.config, &draft)
        .map_err(|e| CliError::Runtime(format!("apply failed: {e}")))?;
    if parsed.has("--json") {
        println!("{}", json_pretty(&report).map_err(CliError::Runtime)?);
    } else {
        println!("apply complete: verified={}", report.verified);
        print_plan(&PatchPlan {
            baseline: snapshot.config.raw.clone(),
            expected: report.expected.clone(),
            items: report.patches.clone(),
        });
        if let Some(readback) = &report.readback {
            println!("readback eeprom sha256: {}", sha256_hex(readback));
        }
        if !report.unexpected_diffs.is_empty() {
            println!(
                "note: {} non-targeted byte(s) differ from the expected image: {:?}",
                report.unexpected_diffs.len(),
                report.unexpected_diffs
            );
        }
    }
    Ok(0)
}

// Keep the offsets module-visible to guard against accidental constant drift
// (used by docs/tests; no runtime effect).
#[allow(dead_code)]
const _OFFSETS: [usize; 16] = [
    OFF_POLLING, OFF_DPI_COUNT, OFF_ACTIVE_DPI, OFF_LOD, OFF_DPI_STAGES, OFF_COLORS,
    OFF_DPI_EFFECT, OFF_KEYS, OFF_LIGHTING, OFF_DEBOUNCE, OFF_MOTION_SYNC, OFF_SLEEP,
    OFF_ANGLE_SNAP, OFF_RIPPLE, OFF_LED_OFF_MOVING, OFF_TAIL,
];
