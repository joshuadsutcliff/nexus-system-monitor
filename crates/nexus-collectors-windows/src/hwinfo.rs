use compact_str::CompactString;
use nexus_core::{
    Metric, MetricProvenance, MetricQuality, MetricReading, SystemSnapshot, ThermalSensorReading,
    UnitTag,
};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::Duration;

pub const DEFAULT_LHM_URL: &str = "http://127.0.0.1:8085/data.json";
const HWINFO_SM2_MAGIC: u32 = 0x5369_5748; // "HWiS"
const HWINFO_SM2_DEAD: u32 = 0x4445_4144; // "DEAD"
const HWINFO_SM2_HEADER_MIN_LEN: usize = 44;
const HWINFO_SENSOR_ELEMENT_MIN_LEN: usize = 264;
const HWINFO_READING_ELEMENT_MIN_LEN: usize = 316;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensorBridgeConfig {
    pub hwinfo_enabled: bool,
    pub lhm_enabled: bool,
    pub lhm_url: String,
}

impl Default for SensorBridgeConfig {
    fn default() -> Self {
        Self {
            hwinfo_enabled: false,
            lhm_enabled: false,
            lhm_url: DEFAULT_LHM_URL.to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SensorBridgeStatus {
    pub active_source: Option<String>,
    pub sensor_count: usize,
    pub status_message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeReadingKind {
    TemperatureCelsius,
    PowerWatts,
    FanRpm,
    VoltageVolts,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeSensorReading {
    pub source_name: &'static str,
    pub sensor_group: CompactString,
    pub label: CompactString,
    pub display_name: CompactString,
    pub kind: BridgeReadingKind,
    pub value: f64,
}

struct BridgeState {
    config: SensorBridgeConfig,
    status: SensorBridgeStatus,
    last_readings: Vec<BridgeSensorReading>,
}

static BRIDGE_STATE: Mutex<Option<BridgeState>> = Mutex::new(None);

fn with_bridge_state<R>(f: impl FnOnce(&mut BridgeState) -> R) -> R {
    let mut guard = BRIDGE_STATE.lock();
    let st = guard.get_or_insert_with(|| BridgeState {
        config: SensorBridgeConfig::default(),
        status: SensorBridgeStatus {
            active_source: None,
            sensor_count: 0,
            status_message: "Disabled (opt-in Layer 2 off)".to_string(),
        },
        last_readings: Vec::new(),
    });
    f(st)
}

pub fn set_sensor_bridge_config(mut cfg: SensorBridgeConfig) {
    if cfg.lhm_url.trim().is_empty() {
        cfg.lhm_url = DEFAULT_LHM_URL.to_string();
    }
    with_bridge_state(|st| {
        let disabled = !cfg.hwinfo_enabled && !cfg.lhm_enabled;
        st.config = cfg;
        if disabled {
            st.status = SensorBridgeStatus {
                active_source: None,
                sensor_count: 0,
                status_message: "Disabled (opt-in Layer 2 off)".to_string(),
            };
            st.last_readings.clear();
        }
    });
}

pub fn sensor_bridge_config() -> SensorBridgeConfig {
    with_bridge_state(|st| st.config.clone())
}

pub fn sensor_bridge_status() -> SensorBridgeStatus {
    with_bridge_state(|st| st.status.clone())
}

pub fn sensor_bridge_readings() -> Vec<BridgeSensorReading> {
    with_bridge_state(|st| st.last_readings.clone())
}

fn read_cstr_lossy(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

/// Clean-room read-only parser for HWiNFO shared memory (`Global\HWiNFO_SENS_SM2`).
///
/// Validates header magic (`"HWiS"`), version, element sizes, and performs checked arithmetic
/// on all section offsets and counts so malformed or truncated mappings never read out of bounds.
pub fn parse_hwinfo_shared_memory(bytes: &[u8]) -> Result<Vec<BridgeSensorReading>, String> {
    if bytes.len() < HWINFO_SM2_HEADER_MIN_LEN {
        return Err("HWiNFO shared memory mapping shorter than header".to_string());
    }
    let read_u32 = |off: usize| -> Result<u32, String> {
        let raw = bytes
            .get(off..off + 4)
            .ok_or_else(|| "HWiNFO header out of bounds".to_string())?;
        Ok(u32::from_le_bytes(raw.try_into().map_err(|_| {
            "HWiNFO u32 slice length mismatch".to_string()
        })?))
    };
    let read_f64 = |slice: &[u8], off: usize| -> Result<f64, String> {
        let raw = slice
            .get(off..off + 8)
            .ok_or_else(|| "HWiNFO reading f64 out of bounds".to_string())?;
        Ok(f64::from_le_bytes(raw.try_into().map_err(|_| {
            "HWiNFO f64 slice length mismatch".to_string()
        })?))
    };

    let sig = read_u32(0)?;
    if sig == HWINFO_SM2_DEAD {
        return Err("HWiNFO shared memory is inactive (DEAD)".to_string());
    }
    if sig != HWINFO_SM2_MAGIC {
        return Err(format!("Invalid HWiNFO signature: 0x{sig:08X}"));
    }
    let version = read_u32(4)?;
    if version < 1 {
        return Err(format!("Unsupported HWiNFO SM2 version: {version}"));
    }

    let sensor_off = read_u32(20)? as usize;
    let sensor_elem_sz = read_u32(24)? as usize;
    let num_sensors = read_u32(28)? as usize;
    let reading_off = read_u32(32)? as usize;
    let reading_elem_sz = read_u32(36)? as usize;
    let num_readings = read_u32(40)? as usize;

    if sensor_elem_sz < HWINFO_SENSOR_ELEMENT_MIN_LEN {
        return Err(format!(
            "Invalid HWiNFO sensor element size: {sensor_elem_sz}"
        ));
    }
    if reading_elem_sz < HWINFO_READING_ELEMENT_MIN_LEN {
        return Err(format!(
            "Invalid HWiNFO reading element size: {reading_elem_sz}"
        ));
    }
    if num_sensors > 8_192 || num_readings > 65_536 {
        return Err("HWiNFO element count exceeds safety cap".to_string());
    }

    let sensor_bytes = num_sensors
        .checked_mul(sensor_elem_sz)
        .and_then(|n| sensor_off.checked_add(n))
        .ok_or_else(|| "HWiNFO sensor section integer overflow".to_string())?;
    if sensor_bytes > bytes.len() {
        return Err("HWiNFO sensor section exceeds mapped region".to_string());
    }

    let reading_bytes = num_readings
        .checked_mul(reading_elem_sz)
        .and_then(|n| reading_off.checked_add(n))
        .ok_or_else(|| "HWiNFO reading section integer overflow".to_string())?;
    if reading_bytes > bytes.len() {
        return Err("HWiNFO reading section exceeds mapped region".to_string());
    }

    let mut sensor_names = Vec::with_capacity(num_sensors);
    for i in 0..num_sensors {
        let base = sensor_off + i * sensor_elem_sz;
        let elem = &bytes[base..base + sensor_elem_sz];
        let user_name = read_cstr_lossy(&elem[136..264]);
        let name = if user_name.is_empty() {
            read_cstr_lossy(&elem[8..136])
        } else {
            user_name
        };
        sensor_names.push(name);
    }

    let mut out = Vec::new();
    for i in 0..num_readings {
        let base = reading_off + i * reading_elem_sz;
        let elem = &bytes[base..base + reading_elem_sz];
        let reading_type = u32::from_le_bytes([elem[0], elem[1], elem[2], elem[3]]);
        let kind = match reading_type {
            1 => BridgeReadingKind::TemperatureCelsius,
            2 => BridgeReadingKind::VoltageVolts,
            3 => BridgeReadingKind::FanRpm,
            5 => BridgeReadingKind::PowerWatts,
            _ => continue,
        };
        let sensor_idx = u32::from_le_bytes([elem[4], elem[5], elem[6], elem[7]]) as usize;
        let sensor_group = sensor_names.get(sensor_idx).cloned().unwrap_or_default();

        let user_label = read_cstr_lossy(&elem[140..268]);
        let label = if user_label.is_empty() {
            read_cstr_lossy(&elem[12..140])
        } else {
            user_label
        };
        if label.is_empty() {
            continue;
        }
        let val = read_f64(elem, 284)?;
        if !val.is_finite() {
            continue;
        }
        if kind == BridgeReadingKind::TemperatureCelsius && !(-40.0..=180.0).contains(&val) {
            continue;
        }
        if matches!(
            kind,
            BridgeReadingKind::PowerWatts | BridgeReadingKind::FanRpm
        ) && val < 0.0
        {
            continue;
        }

        let display_name = if sensor_group.is_empty() {
            label.clone()
        } else {
            format!("{sensor_group}: {label}")
        };
        out.push(BridgeSensorReading {
            source_name: "HWiNFO Shared Memory",
            sensor_group: CompactString::from(sensor_group),
            label: CompactString::from(label),
            display_name: CompactString::from(display_name),
            kind,
            value: val,
        });
    }

    Ok(out)
}

/// Validates that a LibreHardwareMonitor URL strictly targets HTTP on loopback (`127.0.0.1`,
/// `localhost`, or `[::1]`). Rejects non-HTTP schemes, credentials, and any non-loopback host.
pub fn validate_lhm_loopback_url(url: &str) -> Result<(SocketAddr, String, String), String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| "LibreHardwareMonitor URL must use http:// on loopback".to_string())?;
    let (authority, path_raw) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/data.json"),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains('?') {
        return Err("Invalid authority in LibreHardwareMonitor URL".to_string());
    }
    if path_raw
        .bytes()
        .any(|b| b == b'\r' || b == b'\n' || b == b'#' || b.is_ascii_whitespace())
    {
        return Err("Invalid characters in LibreHardwareMonitor URL path".to_string());
    }
    let path = if path_raw.is_empty() {
        "/data.json".to_string()
    } else {
        path_raw.to_string()
    };

    let (host, port): (&str, u16) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let close = after_bracket
            .find(']')
            .ok_or_else(|| "Malformed IPv6 host in LHM URL".to_string())?;
        let inner_host = &after_bracket[..close];
        let rem = &after_bracket[close + 1..];
        let port = if rem.is_empty() {
            80
        } else if let Some(p_str) = rem.strip_prefix(':') {
            p_str
                .parse::<u16>()
                .map_err(|_| "Invalid port in LHM URL".to_string())?
        } else {
            return Err("Invalid host/port separator in LHM URL".to_string());
        };
        (inner_host, port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str
            .parse::<u16>()
            .map_err(|_| "Invalid port in LHM URL".to_string())?;
        (h, port)
    } else {
        (authority, 80)
    };

    if port == 0 {
        return Err("Port 0 is invalid in LHM URL".to_string());
    }

    let ip = if host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else if host == "::1" {
        IpAddr::V6(Ipv6Addr::LOCALHOST)
    } else {
        return Err(format!(
            "Refusing non-loopback LibreHardwareMonitor host '{host}'"
        ));
    };

    let host_header = if ip.is_ipv6() {
        format!("[::1]:{port}")
    } else {
        format!("{host}:{port}")
    };
    Ok((SocketAddr::new(ip, port), host_header, path))
}

fn parse_lhm_numeric_value(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "-" || trimmed.eq_ignore_ascii_case("n/a") {
        return None;
    }
    let first_tok = trimmed.split_whitespace().next()?;
    let normalized = first_tok.replace(',', ".");
    normalized.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn detect_lhm_kind(node_type: &str, value_str: &str) -> Option<BridgeReadingKind> {
    let ty = node_type.trim().to_ascii_lowercase();
    if ty == "temperature" || value_str.contains("°C") || value_str.ends_with(" C") {
        return Some(BridgeReadingKind::TemperatureCelsius);
    }
    if ty == "power" || value_str.ends_with(" W") {
        return Some(BridgeReadingKind::PowerWatts);
    }
    if ty == "fan" || value_str.contains("RPM") {
        return Some(BridgeReadingKind::FanRpm);
    }
    if ty == "voltage" || value_str.ends_with(" V") {
        return Some(BridgeReadingKind::VoltageVolts);
    }
    None
}

fn walk_lhm_node(
    node: &serde_json::Value,
    group_stack: &mut Vec<String>,
    out: &mut Vec<BridgeSensorReading>,
) {
    let text = node
        .get("Text")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let children = node.get("Children").and_then(|v| v.as_array());
    let has_children = children.is_some_and(|c| !c.is_empty());

    if !has_children
        && let Some(val_str) = node.get("Value").and_then(|v| v.as_str())
        && !text.is_empty()
    {
        let node_type = node.get("Type").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(kind) = detect_lhm_kind(node_type, val_str)
            && let Some(val) = parse_lhm_numeric_value(val_str)
        {
            let valid = match kind {
                BridgeReadingKind::TemperatureCelsius => (-40.0..=180.0).contains(&val),
                BridgeReadingKind::PowerWatts | BridgeReadingKind::FanRpm => val >= 0.0,
                BridgeReadingKind::VoltageVolts => (0.0..=30.0).contains(&val),
            };
            if valid {
                let sensor_group = group_stack
                    .iter()
                    .rev()
                    .find(|g| {
                        !matches!(
                            g.as_str(),
                            "Temperatures" | "Powers" | "Fans" | "Voltages" | "Sensor"
                        )
                    })
                    .cloned()
                    .unwrap_or_default();
                let display_name = if sensor_group.is_empty() {
                    text.to_string()
                } else {
                    format!("{sensor_group}: {text}")
                };
                out.push(BridgeSensorReading {
                    source_name: "LibreHardwareMonitor",
                    sensor_group: CompactString::from(sensor_group),
                    label: CompactString::from(text),
                    display_name: CompactString::from(display_name),
                    kind,
                    value: val,
                });
            }
        }
        return;
    }

    let pushed = !text.is_empty();
    if pushed {
        group_stack.push(text.to_string());
    }
    if let Some(arr) = children {
        for child in arr {
            walk_lhm_node(child, group_stack, out);
        }
    }
    if pushed {
        group_stack.pop();
    }
}

/// Parses LibreHardwareMonitor `/data.json` tree JSON into flat sensor readings.
pub fn parse_lhm_json(json_str: &str) -> Result<Vec<BridgeSensorReading>, String> {
    let root: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid LHM JSON: {e}"))?;
    let mut out = Vec::new();
    let mut stack = Vec::new();
    walk_lhm_node(&root, &mut stack, &mut out);
    Ok(out)
}

fn decode_chunked_http_body(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(rel_crlf) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            return Err("Malformed chunked HTTP body".to_string());
        };
        let size_line = std::str::from_utf8(&raw[pos..pos + rel_crlf])
            .map_err(|_| "Non-UTF8 chunk size".to_string())?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(size_line, 16)
            .map_err(|_| "Invalid HTTP chunk size".to_string())?;
        pos += rel_crlf + 2;
        if chunk_len == 0 {
            break;
        }
        let end = pos
            .checked_add(chunk_len)
            .ok_or_else(|| "Chunk size overflow".to_string())?;
        if end > raw.len() {
            return Err("Truncated HTTP chunk".to_string());
        }
        out.extend_from_slice(&raw[pos..end]);
        pos = end + 2; // skip trailing \r\n
    }
    Ok(out)
}

/// Fetches LibreHardwareMonitor JSON strictly over loopback TCP with tight timeouts.
pub fn fetch_lhm_http_json(url: &str) -> Result<Vec<BridgeSensorReading>, String> {
    let (addr, host_hdr, path) = validate_lhm_loopback_url(url)?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(250))
        .map_err(|e| format!("LHM connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(350)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));

    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nConnection: close\r\nAccept: application/json\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("LHM request write failed: {e}"))?;

    const MAX_RESP_BYTES: usize = 4 * 1024 * 1024;
    let mut buf = Vec::with_capacity(65_536);
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > MAX_RESP_BYTES {
                    return Err("LHM response exceeded 4 MiB cap".to_string());
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
            Err(e) => return Err(format!("LHM read failed: {e}")),
        }
    }

    let header_end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "LHM HTTP response missing header terminator".to_string())?;
    let headers_str = String::from_utf8_lossy(&buf[..header_end]);
    let status_line = headers_str.lines().next().unwrap_or("");
    if !status_line.contains(" 200 ") {
        return Err(format!("LHM HTTP error: {status_line}"));
    }
    let body_raw = &buf[header_end + 4..];
    let is_chunked = headers_str.lines().any(|l| {
        l.to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
    });
    let body = if is_chunked {
        decode_chunked_http_body(body_raw)?
    } else {
        body_raw.to_vec()
    };
    let json_str = std::str::from_utf8(&body).map_err(|_| "LHM body is not UTF-8".to_string())?;
    parse_lhm_json(json_str)
}

#[cfg(target_os = "windows")]
fn read_hwinfo_shared_memory_win32() -> Result<Vec<BridgeSensorReading>, String> {
    use std::ffi::c_void;
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Memory::{
        FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
        VirtualQuery,
    };

    struct MappingGuard(HANDLE);
    impl Drop for MappingGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was opened by `OpenFileMappingW`.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    struct ViewGuard(*const c_void);
    impl Drop for ViewGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was returned by `MapViewOfFile`.
                unsafe {
                    let _ = UnmapViewOfFile(
                        windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS {
                            Value: self.0.cast_mut(),
                        },
                    );
                }
            }
        }
    }

    let name_w: Vec<u16> = "Global\\HWiNFO_SENS_SM2\0".encode_utf16().collect();
    // SAFETY: Opens existing read-only HWiNFO shared memory section without creating it.
    let hmap = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name_w.as_ptr()) };
    if hmap.is_null() {
        return Err(
            "HWiNFO shared memory not found (is HWiNFO Shared Memory Support enabled?)".to_string(),
        );
    }
    let _map_guard = MappingGuard(hmap);

    // SAFETY: Maps read-only view of `hmap`.
    let view = unsafe { MapViewOfFile(hmap, FILE_MAP_READ, 0, 0, 0) };
    if view.Value.is_null() {
        return Err("MapViewOfFile failed on HWiNFO_SENS_SM2".to_string());
    }
    let _view_guard = ViewGuard(view.Value);

    let mut mbi = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: `VirtualQuery` reports the committed size of the mapped section.
    let vq = unsafe {
        VirtualQuery(
            view.Value,
            &raw mut mbi,
            size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    if vq == 0 || mbi.RegionSize < HWINFO_SM2_HEADER_MIN_LEN {
        return Err("VirtualQuery failed on HWiNFO shared memory view".to_string());
    }
    let region_len = mbi.RegionSize.min(16 * 1024 * 1024);
    // SAFETY: `view.Value` is mapped read-only for `region_len` bytes, and we copy into an owned
    // buffer before parsing so concurrent HWiNFO updates cannot tear bounds checks.
    let copy = unsafe { std::slice::from_raw_parts(view.Value.cast::<u8>(), region_len) }.to_vec();
    parse_hwinfo_shared_memory(&copy)
}

#[cfg(not(target_os = "windows"))]
fn read_hwinfo_shared_memory_win32() -> Result<Vec<BridgeSensorReading>, String> {
    Err("HWiNFO shared memory is only available on Windows".to_string())
}

fn is_cpu_die_temp_label(display: &str) -> bool {
    let low = display.to_ascii_lowercase();
    let is_cpu_group = low.contains("cpu")
        || low.contains("ryzen")
        || low.contains("core")
        || low.contains("intel")
        || low.contains("amd")
        || low.contains("dts")
        || low.contains("enhanced");
    let is_die = low.contains("package")
        || low.contains("tctl")
        || low.contains("tdie")
        || low.contains("ccd")
        || low.contains("core max")
        || low.contains("cpu die")
        || (low.contains("cpu") && !low.contains("fan") && !low.contains("pump"));
    is_cpu_group && is_die
}

fn is_cpu_package_power_label(display: &str) -> bool {
    let low = display.to_ascii_lowercase();
    low.contains("cpu package power")
        || low.contains("cpu ppt")
        || (low.contains("package") && low.contains("power") && !low.contains("gpu"))
}

/// Applies opt-in Layer 2 bridge sensors to `snap` when enabled on Windows.
/// When disabled (default), never opens shared memory or localhost HTTP.
pub fn apply_sensor_bridge_to_snapshot(snap: &mut SystemSnapshot, sampled_at_ns: u64) {
    let cfg = sensor_bridge_config();
    if !cfg.hwinfo_enabled && !cfg.lhm_enabled {
        return;
    }

    let mut readings = Vec::new();
    let mut active_sources: Vec<&'static str> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    if cfg.hwinfo_enabled {
        match read_hwinfo_shared_memory_win32() {
            Ok(mut hw) if !hw.is_empty() => {
                active_sources.push("HWiNFO Shared Memory");
                readings.append(&mut hw);
            }
            Ok(_) => {
                errors.push("HWiNFO mapping active with 0 readings".to_string());
            }
            Err(e) => {
                errors.push(e);
            }
        }
    }

    if cfg.lhm_enabled {
        match fetch_lhm_http_json(&cfg.lhm_url) {
            Ok(mut lhm) if !lhm.is_empty() => {
                active_sources.push("LibreHardwareMonitor");
                readings.append(&mut lhm);
            }
            Ok(_) => {
                errors.push("LibreHardwareMonitor JSON returned 0 sensors".to_string());
            }
            Err(e) => {
                errors.push(e);
            }
        }
    }

    let active_source = if active_sources.is_empty() {
        None
    } else {
        Some(active_sources.join(" + "))
    };
    let status_message = if let Some(ref src) = active_source {
        if errors.is_empty() {
            format!("Connected ({src}): {} sensors", readings.len())
        } else {
            format!(
                "Connected ({src}): {} sensors ({})",
                readings.len(),
                errors.join("; ")
            )
        }
    } else if errors.is_empty() {
        "No Layer 2 sensors discovered".to_string()
    } else {
        errors.join("; ")
    };

    let mut seen_names: HashSet<CompactString> = snap
        .hardware_telemetry
        .thermals
        .sensors
        .iter()
        .map(|s| s.name.to_ascii_lowercase())
        .collect();

    let mut best_cpu_temp: Option<(f64, &'static str)> = None;
    let mut best_pkg_power: Option<(f64, &'static str)> = None;

    for r in &readings {
        let src_id = snap.intern_source(r.source_name);
        match r.kind {
            BridgeReadingKind::TemperatureCelsius => {
                let key = r.display_name.to_ascii_lowercase();
                if seen_names.insert(key) {
                    let prov = MetricProvenance {
                        source: src_id,
                        unit_tag: Some(UnitTag::CELSIUS),
                        sampled_at_ns,
                        window_ns: 0,
                        quality: MetricQuality::Authoritative,
                        contributed_by_stale: false,
                    };
                    snap.hardware_telemetry
                        .thermals
                        .sensors
                        .push(ThermalSensorReading {
                            name: r.display_name.clone(),
                            celsius: Metric::measured(r.value, prov),
                        });
                }
                if is_cpu_die_temp_label(r.display_name.as_str()) {
                    best_cpu_temp = Some(match best_cpu_temp {
                        Some((cur, cur_src)) if cur >= r.value => (cur, cur_src),
                        _ => (r.value, r.source_name),
                    });
                }
            }
            BridgeReadingKind::PowerWatts => {
                if is_cpu_package_power_label(r.display_name.as_str())
                    && r.value > 0.0
                    && best_pkg_power.is_none()
                {
                    best_pkg_power = Some((r.value, r.source_name));
                }
            }
            BridgeReadingKind::FanRpm | BridgeReadingKind::VoltageVolts => {}
        }
    }

    if !matches!(
        snap.hardware_telemetry.thermals.max_die_celsius.reading,
        MetricReading::Measured { .. }
    ) && let Some((cpu_c, src_name)) = best_cpu_temp
    {
        let src_id = snap.intern_source(src_name);
        snap.hardware_telemetry.thermals.max_die_celsius = Metric::measured(
            cpu_c,
            MetricProvenance {
                source: src_id,
                unit_tag: Some(UnitTag::CELSIUS),
                sampled_at_ns,
                window_ns: 0,
                quality: MetricQuality::Authoritative,
                contributed_by_stale: false,
            },
        );
    }

    if !matches!(
        snap.hardware_telemetry.soc_power.package_watts.reading,
        MetricReading::Measured { .. }
    ) && let Some((watts, src_name)) = best_pkg_power
    {
        let src_id = snap.intern_source(src_name);
        snap.hardware_telemetry.soc_power.package_watts = Metric::measured(
            watts,
            MetricProvenance {
                source: src_id,
                unit_tag: Some(UnitTag::WATTS),
                sampled_at_ns,
                window_ns: 0,
                quality: MetricQuality::Authoritative,
                contributed_by_stale: false,
            },
        );
    }

    let sensor_count = readings.len();
    with_bridge_state(|st| {
        st.status = SensorBridgeStatus {
            active_source,
            sensor_count,
            status_message,
        };
        st.last_readings = readings;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_fake_hwinfo_sm2(
        sig: u32,
        sensor_name: &str,
        reading_type: u32,
        label: &str,
        value: f64,
    ) -> Vec<u8> {
        let sensor_off = 48usize;
        let sensor_sz = 264usize;
        let reading_off = sensor_off + sensor_sz;
        let reading_sz = 316usize;
        let mut buf = vec![0u8; reading_off + reading_sz];

        buf[0..4].copy_from_slice(&sig.to_le_bytes());
        buf[4..8].copy_from_slice(&1u32.to_le_bytes()); // version
        buf[8..12].copy_from_slice(&1u32.to_le_bytes()); // revision
        buf[20..24].copy_from_slice(&(sensor_off as u32).to_le_bytes());
        buf[24..28].copy_from_slice(&(sensor_sz as u32).to_le_bytes());
        buf[28..32].copy_from_slice(&1u32.to_le_bytes());
        buf[32..36].copy_from_slice(&(reading_off as u32).to_le_bytes());
        buf[36..40].copy_from_slice(&(reading_sz as u32).to_le_bytes());
        buf[40..44].copy_from_slice(&1u32.to_le_bytes());

        let sb = sensor_name.as_bytes();
        buf[sensor_off + 8..sensor_off + 8 + sb.len()].copy_from_slice(sb);

        buf[reading_off..reading_off + 4].copy_from_slice(&reading_type.to_le_bytes());
        buf[reading_off + 4..reading_off + 8].copy_from_slice(&0u32.to_le_bytes()); // sensor idx 0
        let lb = label.as_bytes();
        buf[reading_off + 12..reading_off + 12 + lb.len()].copy_from_slice(lb);
        buf[reading_off + 284..reading_off + 292].copy_from_slice(&value.to_le_bytes());
        buf
    }

    #[test]
    fn hwinfo_binary_parser_validates_signature_bounds_and_extracts_sensors() {
        let valid = build_fake_hwinfo_sm2(
            HWINFO_SM2_MAGIC,
            "CPU [#0]: AMD Ryzen 9 9950X",
            1,
            "CPU (Tctl/Tdie)",
            62.5,
        );
        let parsed = parse_hwinfo_shared_memory(&valid).expect("valid SM2 buffer");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].kind, BridgeReadingKind::TemperatureCelsius);
        assert!((parsed[0].value - 62.5).abs() < 1e-9);
        assert!(parsed[0].display_name.contains("CPU (Tctl/Tdie)"));

        // DEAD signature rejected
        let dead = build_fake_hwinfo_sm2(HWINFO_SM2_DEAD, "CPU", 1, "Temp", 50.0);
        assert!(parse_hwinfo_shared_memory(&dead).is_err());

        // Truncated buffer rejected without panic
        assert!(parse_hwinfo_shared_memory(&valid[..20]).is_err());
        assert!(parse_hwinfo_shared_memory(&valid[..valid.len() - 10]).is_err());

        // Out-of-bounds reading count rejected
        let mut oob = valid.clone();
        oob[40..44].copy_from_slice(&999u32.to_le_bytes());
        assert!(parse_hwinfo_shared_memory(&oob).is_err());
    }

    #[test]
    fn lhm_loopback_validator_and_json_tree_parser_work() {
        assert!(validate_lhm_loopback_url("http://127.0.0.1:8085/data.json").is_ok());
        assert!(validate_lhm_loopback_url("http://localhost:8085/data.json").is_ok());
        assert!(validate_lhm_loopback_url("http://[::1]:8085/data.json").is_ok());

        // Non-loopback and non-HTTP rejected
        assert!(validate_lhm_loopback_url("http://192.168.1.50:8085/data.json").is_err());
        assert!(validate_lhm_loopback_url("http://0.0.0.0:8085/data.json").is_err());
        assert!(validate_lhm_loopback_url("http://127.0.0.1.evil.com/data.json").is_err());
        assert!(validate_lhm_loopback_url("https://127.0.0.1:8085/data.json").is_err());
        assert!(validate_lhm_loopback_url("http://user@127.0.0.1:8085/data.json").is_err());

        let sample_json = r#"{
          "Text": "Sensor",
          "Children": [{
            "Text": "AMD Ryzen 9 9950X",
            "Children": [
              {
                "Text": "Temperatures",
                "Children": [
                  { "Text": "Core (Tctl/Tdie)", "Value": "58.4 °C", "Type": "Temperature" }
                ]
              },
              {
                "Text": "Powers",
                "Children": [
                  { "Text": "Package", "Value": "112.5 W", "Type": "Power" }
                ]
              },
              {
                "Text": "Fans",
                "Children": [
                  { "Text": "CPU Fan", "Value": "1420 RPM", "Type": "Fan" }
                ]
              }
            ]
          }]
        }"#;
        let readings = parse_lhm_json(sample_json).expect("valid LHM JSON");
        assert_eq!(readings.len(), 3);
        assert_eq!(readings[0].kind, BridgeReadingKind::TemperatureCelsius);
        assert!((readings[0].value - 58.4).abs() < 1e-6);
        assert_eq!(readings[1].kind, BridgeReadingKind::PowerWatts);
        assert!((readings[1].value - 112.5).abs() < 1e-6);
        assert_eq!(readings[2].kind, BridgeReadingKind::FanRpm);
        assert!((readings[2].value - 1420.0).abs() < 1e-6);
    }
}
