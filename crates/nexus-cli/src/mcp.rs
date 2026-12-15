use crate::collect_with_warmup;
use nexus_automation::now_unix_ms;
use nexus_collectors_macos::MacCollector;
use nexus_collectors_macos::system_ops::{
    collect_mounted_volumes, collect_storage_inspector, list_services, list_startup_items,
};
use nexus_core::{
    HealthScoring, HostPlatform, McpDiskDrive, McpHistoryPoint, McpOverview, McpProcessDetail,
    McpProcessEntry, McpProcessRangeSummary, McpProcessRollupRow, McpServiceEntry, McpStartupItem,
    ServiceEntry, StartupItem, SystemSnapshot,
};
use nexus_disk::{
    HistoryRecord, MetricsHistoryStore, ProcessRangeSummary, ProcessRollupRow,
    default_telemetry_db_path,
};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-11-25";
const SNAPSHOT_CACHE_TTL: Duration = Duration::from_secs(2);

pub trait McpBackend {
    fn snapshot(&mut self) -> SystemSnapshot;
    fn services(&self) -> Vec<ServiceEntry>;
    fn startup_items(&self) -> Vec<StartupItem>;
    fn disks(&self) -> Vec<McpDiskDrive>;
    fn query_history(
        &self,
        from_ts_ms: i64,
        to_ts_ms: i64,
        max_points: usize,
    ) -> Result<Vec<HistoryRecord>, String>;
    fn query_process_range(
        &self,
        from_ts_s: i64,
        to_ts_s: i64,
        sort_by: &str,
        limit: usize,
    ) -> Result<Vec<ProcessRangeSummary>, String>;
    fn query_process_moment(
        &self,
        target_ts_s: i64,
        limit: usize,
    ) -> Result<(Option<i64>, Vec<ProcessRollupRow>), String>;
}

pub struct LiveMcpBackend<'a> {
    collector: &'a MacCollector,
    db_path: PathBuf,
    cached_snapshot: Option<(Instant, SystemSnapshot)>,
}

impl<'a> LiveMcpBackend<'a> {
    pub fn new(collector: &'a MacCollector) -> Self {
        Self {
            collector,
            db_path: default_telemetry_db_path(),
            cached_snapshot: None,
        }
    }
}

impl McpBackend for LiveMcpBackend<'_> {
    fn snapshot(&mut self) -> SystemSnapshot {
        let now = Instant::now();
        if let Some((captured_at, ref snap)) = self.cached_snapshot
            && now.duration_since(captured_at) < SNAPSHOT_CACHE_TTL
        {
            return snap.clone();
        }
        let snap = if self.cached_snapshot.is_none() {
            collect_with_warmup(self.collector, 200, false)
        } else {
            self.collector.collect()
        };
        self.cached_snapshot = Some((Instant::now(), snap.clone()));
        snap
    }

    fn services(&self) -> Vec<ServiceEntry> {
        list_services()
    }

    fn startup_items(&self) -> Vec<StartupItem> {
        list_startup_items()
    }

    fn disks(&self) -> Vec<McpDiskDrive> {
        let inspected = collect_storage_inspector();
        if !inspected.is_empty() {
            return inspected
                .iter()
                .map(|d| {
                    McpDiskDrive::from_parts(
                        d.model_name.as_str(),
                        d.mount_point.as_deref(),
                        d.file_system.as_deref(),
                        d.total_bytes,
                        d.available_bytes,
                        Some(d.smart_status.as_str()),
                    )
                })
                .collect();
        }
        collect_mounted_volumes()
            .iter()
            .map(McpDiskDrive::from_volume)
            .collect()
    }

    fn query_history(
        &self,
        from_ts_ms: i64,
        to_ts_ms: i64,
        max_points: usize,
    ) -> Result<Vec<HistoryRecord>, String> {
        let store = MetricsHistoryStore::open_path(&self.db_path)
            .map_err(|e| format!("DB open error: {e}"))?;
        store
            .query_range(from_ts_ms, to_ts_ms, max_points)
            .map_err(|e| format!("DB query error: {e}"))
    }

    fn query_process_range(
        &self,
        from_ts_s: i64,
        to_ts_s: i64,
        sort_by: &str,
        limit: usize,
    ) -> Result<Vec<ProcessRangeSummary>, String> {
        let store = MetricsHistoryStore::open_path(&self.db_path)
            .map_err(|e| format!("DB open error: {e}"))?;
        store
            .query_process_range(from_ts_s, to_ts_s, sort_by, limit)
            .map_err(|e| format!("DB query error: {e}"))
    }

    fn query_process_moment(
        &self,
        target_ts_s: i64,
        limit: usize,
    ) -> Result<(Option<i64>, Vec<ProcessRollupRow>), String> {
        let store = MetricsHistoryStore::open_path(&self.db_path)
            .map_err(|e| format!("DB open error: {e}"))?;
        store
            .query_process_moment(target_ts_s, limit)
            .map_err(|e| format!("DB query error: {e}"))
    }
}

pub struct McpServer<B: McpBackend> {
    backend: B,
}

impl<B: McpBackend> McpServer<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    pub fn run_io<R: BufRead, W: Write>(
        &mut self,
        reader: R,
        mut writer: W,
    ) -> std::io::Result<()> {
        for line_res in reader.lines() {
            let line = line_res?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(response) = self.handle_line(trimmed) {
                writer.write_all(response.as_bytes())?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let parsed: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                let err = json_rpc_error(Value::Null, -32700, format!("Parse error: {e}"));
                return serde_json::to_string(&err).ok();
            }
        };
        self.handle_request(parsed)
            .and_then(|resp| serde_json::to_string(&resp).ok())
    }

    pub fn handle_request(&mut self, req: Value) -> Option<Value> {
        let Some(obj) = req.as_object() else {
            return Some(json_rpc_error(
                Value::Null,
                -32600,
                "Invalid Request: expected JSON object",
            ));
        };

        let id = obj.get("id").cloned();
        let method = match obj.get("method").and_then(Value::as_str) {
            Some(m) => m,
            None => {
                return Some(json_rpc_error(
                    id.unwrap_or(Value::Null),
                    -32600,
                    "Invalid Request: missing string 'method'",
                ));
            }
        };
        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        // JSON-RPC notifications have no `id`; `notifications/*` never emit a response.
        if id.is_none() || method.starts_with("notifications/") {
            return None;
        }
        let req_id = id.expect("checked id.is_some()");

        match method {
            "initialize" => Some(json_rpc_ok(req_id, handle_initialize(&params))),
            "ping" => Some(json_rpc_ok(req_id, json!({}))),
            "tools/list" => Some(json_rpc_ok(req_id, handle_tools_list())),
            "tools/call" => Some(self.handle_tools_call(req_id, &params)),
            _ => Some(json_rpc_error(
                req_id,
                -32601,
                format!("Method not found: {method}"),
            )),
        }
    }

    fn handle_tools_call(&mut self, req_id: Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return json_rpc_error(req_id, -32602, "Invalid params: missing tool 'name'");
        };
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if !args.is_object() {
            return json_rpc_error(
                req_id,
                -32602,
                "Invalid params: 'arguments' must be an object",
            );
        }

        match self.dispatch_tool(name, &args) {
            Ok(payload) => {
                let text = serde_json::to_string_pretty(&payload).unwrap_or_default();
                json_rpc_ok(
                    req_id,
                    json!({
                        "content": [{ "type": "text", "text": text }],
                        "structuredContent": payload,
                        "isError": false
                    }),
                )
            }
            Err(ToolCallError::InvalidParams(msg)) => json_rpc_error(req_id, -32602, msg),
            Err(ToolCallError::Execution(msg)) => json_rpc_ok(
                req_id,
                json!({
                    "content": [{ "type": "text", "text": msg }],
                    "isError": true
                }),
            ),
        }
    }

    fn dispatch_tool(&mut self, name: &str, args: &Value) -> Result<Value, ToolCallError> {
        match name {
            "get_overview" => {
                let snap = self.backend.snapshot();
                let health = HealthScoring::evaluate_snapshot(&snap);
                let score = health.overall_score.round().clamp(0.0, 100.0) as u32;
                let dto = McpOverview::from_snapshot_with_platform(
                    &snap,
                    HostPlatform::current(),
                    Some(score),
                );
                Ok(serde_json::to_value(dto).unwrap_or_default())
            }
            "list_processes" => {
                let sort_by = args.get("sortBy").and_then(Value::as_str).unwrap_or("cpu");
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(25)
                    .clamp(1, 200) as usize;
                let name_filter = args
                    .get("nameContains")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty());

                let snap = self.backend.snapshot();
                let mut entries: Vec<McpProcessEntry> = snap
                    .processes
                    .iter()
                    .filter(|p| p.exited_at_ns.is_none())
                    .map(McpProcessEntry::from_process)
                    .filter(|p| match &name_filter {
                        Some(needle) => p.name.to_ascii_lowercase().contains(needle),
                        None => true,
                    })
                    .collect();

                entries.sort_by(|a, b| match sort_by {
                    "memory" | "mem" => opt_desc(a.memory_bytes, b.memory_bytes)
                        .then_with(|| opt_desc(a.cpu_percent, b.cpu_percent)),
                    "gpu" => opt_desc(a.gpu_percent, b.gpu_percent)
                        .then_with(|| opt_desc(a.cpu_percent, b.cpu_percent)),
                    "disk" => {
                        let da =
                            a.disk_read_bytes.unwrap_or(0.0) + a.disk_write_bytes.unwrap_or(0.0);
                        let db =
                            b.disk_read_bytes.unwrap_or(0.0) + b.disk_write_bytes.unwrap_or(0.0);
                        db.total_cmp(&da)
                    }
                    "net" => opt_desc(a.cpu_percent, b.cpu_percent),
                    _ => opt_desc(a.cpu_percent, b.cpu_percent)
                        .then_with(|| opt_desc(a.memory_bytes, b.memory_bytes)),
                });

                let total_matching = entries.len();
                entries.truncate(limit);
                Ok(json!({
                    "sortBy": sort_by,
                    "totalMatching": total_matching,
                    "returned": entries.len(),
                    "processes": entries,
                }))
            }
            "get_process" => {
                let pid_i64 = args.get("pid").and_then(Value::as_i64).ok_or_else(|| {
                    ToolCallError::InvalidParams("Missing integer parameter 'pid'".into())
                })?;
                let pid = i32::try_from(pid_i64)
                    .map_err(|_| ToolCallError::InvalidParams(format!("Invalid pid: {pid_i64}")))?;
                let snap = self.backend.snapshot();
                let proc = snap
                    .processes
                    .iter()
                    .find(|p| p.key.pid == pid)
                    .ok_or_else(|| {
                        ToolCallError::Execution(format!(
                            "Process with PID {pid} not found in live snapshot"
                        ))
                    })?;
                let dto = McpProcessDetail::from_process(proc);
                Ok(serde_json::to_value(dto).unwrap_or_default())
            }
            "query_history" => {
                let now_ms = now_unix_ms();
                let to_ts = args
                    .get("toTs")
                    .and_then(Value::as_i64)
                    .map(normalize_ms_timestamp)
                    .unwrap_or(now_ms);
                let from_ts = args
                    .get("fromTs")
                    .and_then(Value::as_i64)
                    .map(normalize_ms_timestamp)
                    .unwrap_or_else(|| to_ts.saturating_sub(3_600_000));
                let max_points = args
                    .get("maxPoints")
                    .and_then(Value::as_u64)
                    .unwrap_or(200)
                    .clamp(1, 2_000) as usize;

                let rows = self
                    .backend
                    .query_history(from_ts, to_ts, max_points)
                    .map_err(ToolCallError::Execution)?;
                let points: Vec<McpHistoryPoint> = rows
                    .into_iter()
                    .map(|r| McpHistoryPoint {
                        sampled_at_unix_ms: r.sampled_at_unix_ms,
                        generation: r.generation,
                        cpu_percent: r.cpu_percent,
                        mem_used_bytes: r.mem_used_bytes,
                        mem_used_percent: r.mem_used_percent,
                        gpu_percent: r.gpu_percent,
                        package_watts: r.package_watts,
                        max_die_celsius: r.max_die_celsius,
                        disk_read_bps: r.disk_read_bps,
                        disk_write_bps: r.disk_write_bps,
                        net_rx_bps: r.net_rx_bps,
                        net_tx_bps: r.net_tx_bps,
                    })
                    .collect();
                Ok(json!({
                    "fromTs": from_ts,
                    "toTs": to_ts,
                    "count": points.len(),
                    "points": points,
                }))
            }
            "get_history_processes" => {
                let now_s = now_unix_ms() / 1_000;
                let sort_by = args.get("sortBy").and_then(Value::as_str).unwrap_or("cpu");
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(20)
                    .clamp(1, 100) as usize;

                if let Some(at_raw) = args.get("atTs").and_then(Value::as_i64) {
                    let target_s = normalize_secs_timestamp(at_raw);
                    let (bucket_ts, rows) = self
                        .backend
                        .query_process_moment(target_s, limit)
                        .map_err(ToolCallError::Execution)?;
                    let processes: Vec<McpProcessRollupRow> = rows
                        .into_iter()
                        .map(|r| {
                            McpProcessRollupRow::new(
                                r.bucket_ts,
                                r.pid,
                                &r.process_name,
                                r.cpu_percent,
                                r.memory_bytes,
                                r.gpu_percent,
                                r.disk_bps,
                                r.net_bps,
                            )
                        })
                        .collect();
                    return Ok(json!({
                        "mode": "moment",
                        "targetTs": target_s,
                        "bucketTs": bucket_ts,
                        "count": processes.len(),
                        "processes": processes,
                    }));
                }

                let to_ts = args
                    .get("toTs")
                    .and_then(Value::as_i64)
                    .map(normalize_secs_timestamp)
                    .unwrap_or(now_s);
                let from_ts = args
                    .get("fromTs")
                    .and_then(Value::as_i64)
                    .map(normalize_secs_timestamp)
                    .unwrap_or_else(|| to_ts.saturating_sub(3_600));

                let rows = self
                    .backend
                    .query_process_range(from_ts, to_ts, sort_by, limit)
                    .map_err(ToolCallError::Execution)?;
                let processes: Vec<McpProcessRangeSummary> = rows
                    .into_iter()
                    .map(|r| {
                        McpProcessRangeSummary::new(
                            &r.process_name,
                            r.sample_count,
                            r.avg_cpu_percent,
                            r.peak_cpu_percent,
                            r.peak_memory_bytes,
                            r.avg_gpu_percent,
                            r.peak_disk_bps,
                            r.peak_net_bps,
                        )
                    })
                    .collect();
                Ok(json!({
                    "mode": "range",
                    "fromTs": from_ts,
                    "toTs": to_ts,
                    "sortBy": sort_by,
                    "count": processes.len(),
                    "processes": processes,
                }))
            }
            "list_services" => {
                let state_filter = args
                    .get("state")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty());
                let name_filter = args
                    .get("nameContains")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty());
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(100)
                    .clamp(1, 500) as usize;

                let mut services: Vec<McpServiceEntry> = self
                    .backend
                    .services()
                    .iter()
                    .map(McpServiceEntry::from_service)
                    .filter(|s| match &state_filter {
                        Some(st) => s.state.to_ascii_lowercase() == *st,
                        None => true,
                    })
                    .filter(|s| match &name_filter {
                        Some(needle) => {
                            s.name.to_ascii_lowercase().contains(needle)
                                || s.display_name.to_ascii_lowercase().contains(needle)
                        }
                        None => true,
                    })
                    .collect();
                let total_matching = services.len();
                services.truncate(limit);
                Ok(json!({
                    "totalMatching": total_matching,
                    "returned": services.len(),
                    "services": services,
                }))
            }
            "list_startup_items" => {
                let enabled_only = args
                    .get("enabledOnly")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(100)
                    .clamp(1, 500) as usize;

                let mut items: Vec<McpStartupItem> = self
                    .backend
                    .startup_items()
                    .iter()
                    .map(McpStartupItem::from_startup_item)
                    .filter(|item| !enabled_only || item.enabled)
                    .collect();
                let total_matching = items.len();
                items.truncate(limit);
                Ok(json!({
                    "totalMatching": total_matching,
                    "returned": items.len(),
                    "startupItems": items,
                }))
            }
            "list_disks" => {
                let disks = self.backend.disks();
                Ok(json!({
                    "count": disks.len(),
                    "disks": disks,
                }))
            }
            unknown => Err(ToolCallError::InvalidParams(format!(
                "Unknown tool: {unknown}"
            ))),
        }
    }
}

enum ToolCallError {
    InvalidParams(String),
    Execution(String),
}

#[inline]
fn opt_desc(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(va), Some(vb)) => vb.total_cmp(&va),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

#[inline]
fn normalize_ms_timestamp(ts: i64) -> i64 {
    if (1_000_000_000..10_000_000_000).contains(&ts) {
        ts.saturating_mul(1_000)
    } else {
        ts
    }
}

#[inline]
fn normalize_secs_timestamp(ts: i64) -> i64 {
    if ts >= 1_000_000_000_000 {
        ts / 1_000
    } else {
        ts
    }
}

fn handle_initialize(params: &Value) -> Value {
    let requested = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);
    let protocol_version = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
        requested
    } else {
        DEFAULT_PROTOCOL_VERSION
    };
    json!({
        "protocolVersion": protocol_version,
        "capabilities": {
            "tools": {}
        },
        "serverInfo": {
            "name": "nexus-system-monitor",
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

fn handle_tools_list() -> Value {
    let annotations = json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true
    });
    json!({
        "tools": [
            {
                "name": "get_overview",
                "description": "Returns a redacted live host telemetry summary (OS platform, CPU, memory, GPU, power, thermals, counts, and health score).",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                },
                "annotations": annotations
            },
            {
                "name": "list_processes",
                "description": "Lists live processes sorted by cpu, memory, gpu, disk, or net, with optional name substring filtering.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sortBy": {
                            "type": "string",
                            "enum": ["cpu", "memory", "gpu", "disk", "net"],
                            "description": "Sort field (default: cpu)."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 200,
                            "description": "Maximum processes to return (default: 25)."
                        },
                        "nameContains": {
                            "type": "string",
                            "description": "Optional case-insensitive process name filter."
                        }
                    },
                    "additionalProperties": false
                },
                "annotations": annotations
            },
            {
                "name": "get_process",
                "description": "Returns detailed redacted telemetry for a single live process by PID.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "pid": {
                            "type": "integer",
                            "description": "Process ID (PID) to inspect."
                        }
                    },
                    "required": ["pid"],
                    "additionalProperties": false
                },
                "annotations": annotations
            },
            {
                "name": "query_history",
                "description": "Queries historical system telemetry from telemetry.db over [fromTs, toTs] (Unix ms), downsampled up to maxPoints.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "fromTs": {
                            "type": "integer",
                            "description": "Start timestamp in Unix milliseconds (defaults to 1 hour ago)."
                        },
                        "toTs": {
                            "type": "integer",
                            "description": "End timestamp in Unix milliseconds (defaults to now)."
                        },
                        "maxPoints": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 2000,
                            "description": "Maximum points to return (default: 200)."
                        }
                    },
                    "additionalProperties": false
                },
                "annotations": annotations
            },
            {
                "name": "get_history_processes",
                "description": "Queries historical process rollups from telemetry.db either aggregated over [fromTs, toTs] or at the nearest bucket within ±120s of atTs (Unix seconds).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "fromTs": {
                            "type": "integer",
                            "description": "Range start timestamp in Unix seconds."
                        },
                        "toTs": {
                            "type": "integer",
                            "description": "Range end timestamp in Unix seconds."
                        },
                        "atTs": {
                            "type": "integer",
                            "description": "Optional point-in-time target in Unix seconds (finds nearest bucket within ±120s)."
                        },
                        "sortBy": {
                            "type": "string",
                            "enum": ["cpu", "cpu_peak", "memory", "gpu", "disk", "net"],
                            "description": "Sort field for range aggregation (default: cpu)."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 100,
                            "description": "Maximum processes to return (default: 20)."
                        }
                    },
                    "additionalProperties": false
                },
                "annotations": annotations
            },
            {
                "name": "list_services",
                "description": "Lists redacted OS services (omits binary paths and user accounts).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "state": {
                            "type": "string",
                            "description": "Optional state filter (e.g. Running, Stopped)."
                        },
                        "nameContains": {
                            "type": "string",
                            "description": "Optional case-insensitive service name filter."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 500,
                            "description": "Maximum services to return (default: 100)."
                        }
                    },
                    "additionalProperties": false
                },
                "annotations": annotations
            },
            {
                "name": "list_startup_items",
                "description": "Lists redacted OS startup / login items (omits commands, arguments, and filesystem paths).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "enabledOnly": {
                            "type": "boolean",
                            "description": "If true, return only enabled startup items."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 500,
                            "description": "Maximum startup items to return (default: 100)."
                        }
                    },
                    "additionalProperties": false
                },
                "annotations": annotations
            },
            {
                "name": "list_disks",
                "description": "Lists mounted disks/volumes with capacity and SMART status (user profile mount paths redacted).",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                },
                "annotations": annotations
            }
        ]
    })
}

fn json_rpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn json_rpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

pub fn run_stdio_server(collector: &MacCollector) -> ExitCode {
    let backend = LiveMcpBackend::new(collector);
    let mut server = McpServer::new(backend);
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if let Err(e) = server.run_io(stdin.lock(), stdout.lock()) {
        eprintln!("nexus mcp: stdio I/O error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use compact_str::CompactString;
    use nexus_core::{
        Metric, MetricProvenance, MetricQuality, ProcessKey, ProcessSnapshot, ServiceStartType,
        ServiceState, SourceId, StartupItemType, UnitTag,
    };

    struct MockBackend {
        snap: SystemSnapshot,
        store: MetricsHistoryStore,
        services: Vec<ServiceEntry>,
        startup: Vec<StartupItem>,
        disks: Vec<McpDiskDrive>,
    }

    impl MockBackend {
        fn seeded() -> Self {
            let prov = MetricProvenance {
                source: SourceId(0),
                unit_tag: Some(UnitTag::PERCENT),
                sampled_at_ns: 1_000_000,
                window_ns: 250_000_000,
                quality: MetricQuality::Authoritative,
                contributed_by_stale: false,
            };
            let mut snap = SystemSnapshot::new_empty(7, 1_000_000);
            snap.system.cpu_percent = Metric::measured(24.5, prov);
            snap.system.mem_used_percent = Metric::measured(60.0, prov);
            snap.system.gpu_model = CompactString::from("Apple M4 Pro");
            snap.processes.push(ProcessSnapshot {
                key: ProcessKey {
                    pid: 42,
                    creation_token_us: 100,
                    uid: Some(501),
                },
                ppid: 1,
                name: CompactString::from("/Users/testuser/bin/worker"),
                cpu_percent: Metric::measured(35.0, prov),
                phys_footprint_bytes: Metric::measured(128_000_000.0, prov),
                resident_bytes: Metric::measured(140_000_000.0, prov),
                disk_read_bytes: Metric::measured(4096.0, prov),
                disk_write_bytes: Metric::measured(2048.0, prov),
                exited_at_ns: None,
            });
            snap.processes.push(ProcessSnapshot {
                key: ProcessKey {
                    pid: 99,
                    creation_token_us: 200,
                    uid: Some(501),
                },
                ppid: 1,
                name: CompactString::from("cargo"),
                cpu_percent: Metric::measured(12.0, prov),
                phys_footprint_bytes: Metric::measured(512_000_000.0, prov),
                resident_bytes: Metric::measured(520_000_000.0, prov),
                disk_read_bytes: Metric::measured(1024.0, prov),
                disk_write_bytes: Metric::measured(0.0, prov),
                exited_at_ns: None,
            });

            let store = MetricsHistoryStore::open_in_memory().expect("mem db");
            store.insert_snapshot(&snap, 10_000).expect("insert hist 1");
            store.insert_snapshot(&snap, 20_000).expect("insert hist 2");
            store
                .record_process_rollup_snapshot(1_700_000_000, &snap)
                .expect("rollup");

            Self {
                snap,
                store,
                services: vec![ServiceEntry {
                    name: CompactString::from("com.test.svc"),
                    display_name: CompactString::from("Test Service"),
                    description: CompactString::from("Desc"),
                    state: ServiceState::Running,
                    start_type: ServiceStartType::Automatic,
                    pid: Some(42),
                    binary_path: CompactString::from("/Users/testuser/secret/bin"),
                    user_account: CompactString::from("secret_acct"),
                }],
                startup: vec![StartupItem {
                    name: CompactString::from("TestAgent"),
                    command: CompactString::from("/Users/testuser/agent --secret=TOKEN123"),
                    publisher: CompactString::from("Test"),
                    location: CompactString::from(
                        "/Users/testuser/Library/LaunchAgents/test.plist",
                    ),
                    is_enabled: true,
                    run_at_load: true,
                    item_type: StartupItemType::LaunchAgent,
                    user_writable: true,
                }],
                disks: vec![McpDiskDrive::from_parts(
                    "Macintosh HD",
                    Some("/Users/testuser/Vault"),
                    Some("apfs"),
                    1_000_000,
                    400_000,
                    Some("Verified"),
                )],
            }
        }
    }

    impl McpBackend for MockBackend {
        fn snapshot(&mut self) -> SystemSnapshot {
            self.snap.clone()
        }
        fn services(&self) -> Vec<ServiceEntry> {
            self.services.clone()
        }
        fn startup_items(&self) -> Vec<StartupItem> {
            self.startup.clone()
        }
        fn disks(&self) -> Vec<McpDiskDrive> {
            self.disks.clone()
        }
        fn query_history(
            &self,
            from_ts_ms: i64,
            to_ts_ms: i64,
            max_points: usize,
        ) -> Result<Vec<HistoryRecord>, String> {
            self.store
                .query_range(from_ts_ms, to_ts_ms, max_points)
                .map_err(|e| e.to_string())
        }
        fn query_process_range(
            &self,
            from_ts_s: i64,
            to_ts_s: i64,
            sort_by: &str,
            limit: usize,
        ) -> Result<Vec<ProcessRangeSummary>, String> {
            self.store
                .query_process_range(from_ts_s, to_ts_s, sort_by, limit)
                .map_err(|e| e.to_string())
        }
        fn query_process_moment(
            &self,
            target_ts_s: i64,
            limit: usize,
        ) -> Result<(Option<i64>, Vec<ProcessRollupRow>), String> {
            self.store
                .query_process_moment(target_ts_s, limit)
                .map_err(|e| e.to_string())
        }
    }

    fn call(srv: &mut McpServer<MockBackend>, req: Value) -> Option<Value> {
        let line = serde_json::to_string(&req).unwrap();
        srv.handle_line(&line)
            .map(|resp| serde_json::from_str(&resp).unwrap())
    }

    #[test]
    fn mcp_json_rpc_initialize_tools_list_and_calls_work_with_redaction() {
        let mut srv = McpServer::new(MockBackend::seeded());

        // 1. initialize (protocol negotiation)
        for ver in SUPPORTED_PROTOCOL_VERSIONS {
            let resp = call(
                &mut srv,
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": { "protocolVersion": ver }
                }),
            )
            .expect("initialize response");
            assert_eq!(resp["result"]["protocolVersion"], *ver);
            assert_eq!(resp["result"]["serverInfo"]["name"], "nexus-system-monitor");
            assert!(resp["result"]["capabilities"]["tools"].is_object());
        }

        // 2. notifications/initialized emits no response
        let notif = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }),
        );
        assert!(notif.is_none());

        // 3. ping
        let ping =
            call(&mut srv, json!({"jsonrpc":"2.0","id":2,"method":"ping"})).expect("ping response");
        assert!(ping["result"].is_object());

        // 4. tools/list has all 8 read-only tools
        let list = call(
            &mut srv,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
        )
        .expect("tools/list");
        let tools = list["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 8);
        for t in tools {
            assert_eq!(t["annotations"]["readOnlyHint"], true);
            assert_eq!(t["annotations"]["destructiveHint"], false);
            assert_eq!(t["annotations"]["idempotentHint"], true);
        }

        // 5. get_overview
        let ov = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "get_overview", "arguments": {} }
            }),
        )
        .expect("get_overview");
        assert_eq!(ov["result"]["isError"], false);
        assert_eq!(ov["result"]["structuredContent"]["generation"], 7);
        assert_eq!(
            ov["result"]["structuredContent"]["cpuPercent"]["value"],
            24.5
        );

        // 6. list_processes (redacts user paths + supports sorting & filtering)
        let procs = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "list_processes",
                    "arguments": { "sortBy": "memory", "limit": 5 }
                }
            }),
        )
        .expect("list_processes");
        let proc_arr = procs["result"]["structuredContent"]["processes"]
            .as_array()
            .unwrap();
        assert_eq!(proc_arr.len(), 2);
        assert_eq!(proc_arr[0]["name"], "cargo");
        assert_eq!(proc_arr[1]["name"], "<user>/bin/worker");

        // 7. query_history
        let hist = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "query_history",
                    "arguments": { "fromTs": 0, "toTs": 50_000, "maxPoints": 100 }
                }
            }),
        )
        .expect("query_history");
        assert_eq!(hist["result"]["structuredContent"]["count"], 2);

        // 8. get_history_processes (both range and moment)
        let hp_range = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "get_history_processes",
                    "arguments": {
                        "fromTs": 1_699_999_900,
                        "toTs": 1_700_000_100,
                        "sortBy": "cpu",
                        "limit": 5
                    }
                }
            }),
        )
        .expect("get_history_processes range");
        assert_eq!(hp_range["result"]["structuredContent"]["mode"], "range");
        assert_eq!(hp_range["result"]["structuredContent"]["count"], 2);
        assert_eq!(
            hp_range["result"]["structuredContent"]["processes"][0]["processName"],
            "<user>/bin/worker"
        );

        let hp_moment = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "get_history_processes",
                    "arguments": { "atTs": 1_700_000_050, "limit": 5 }
                }
            }),
        )
        .expect("get_history_processes moment");
        assert_eq!(hp_moment["result"]["structuredContent"]["mode"], "moment");
        assert_eq!(
            hp_moment["result"]["structuredContent"]["bucketTs"],
            1_700_000_000
        );

        // 9. services & startup items & disks strip secrets
        let svcs = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": { "name": "list_services", "arguments": { "state": "Running" } }
            }),
        )
        .unwrap();
        let svcs_str = serde_json::to_string(&svcs).unwrap();
        assert!(!svcs_str.contains("secret_acct"));
        assert!(!svcs_str.contains("/Users/testuser"));

        let startup = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": { "name": "list_startup_items", "arguments": {} }
            }),
        )
        .unwrap();
        let startup_str = serde_json::to_string(&startup).unwrap();
        assert!(!startup_str.contains("TOKEN123"));
        assert!(!startup_str.contains("/Users/testuser"));

        // 10. unknown tool returns JSON-RPC error
        let unknown = call(
            &mut srv,
            json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": { "name": "delete_everything", "arguments": {} }
            }),
        )
        .expect("unknown tool error");
        assert_eq!(unknown["error"]["code"], -32602);
        assert!(
            unknown["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Unknown tool")
        );
    }
}
