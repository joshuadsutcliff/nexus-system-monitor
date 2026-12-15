use crate::{DiskNode, DiskScanReport, SnapshotDbError};
use compact_str::CompactString;
use nexus_core::{Metric, MetricReading, SystemSnapshot};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskSnapshotInfo {
    pub id: i64,
    pub label: CompactString,
    pub root_path: CompactString,
    pub created_at_unix_ms: i64,
    pub total_bytes: u64,
    pub total_files: u64,
    pub total_dirs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskPathDelta {
    pub path: CompactString,
    pub baseline_bytes: u64,
    pub target_bytes: u64,
    pub delta_bytes: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskSnapshotDiff {
    pub baseline_id: i64,
    pub target_id: i64,
    pub root_path: CompactString,
    pub total_delta_bytes: i64,
    pub total_delta_files: i64,
    pub added_paths: Vec<DiskPathDelta>,
    pub removed_paths: Vec<DiskPathDelta>,
    pub grown_paths: Vec<DiskPathDelta>,
    pub shrunk_paths: Vec<DiskPathDelta>,
}

/// Persistent SQLite store for disk directory scans (`disk_snapshots` & `disk_nodes`).
pub struct DiskSnapshotStore {
    conn: Connection,
}

impl DiskSnapshotStore {
    pub fn open_in_memory() -> Result<Self, SnapshotDbError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_path(path: &Path) -> Result<Self, SnapshotDbError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), SnapshotDbError> {
        self.conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS disk_snapshots (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 label TEXT NOT NULL,
                 root_path TEXT NOT NULL,
                 created_at_unix_ms INTEGER NOT NULL,
                 total_bytes INTEGER NOT NULL,
                 total_files INTEGER NOT NULL,
                 total_dirs INTEGER NOT NULL,
                 complete INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS disk_nodes (
                 snapshot_id INTEGER NOT NULL,
                 path TEXT NOT NULL,
                 name TEXT NOT NULL,
                 is_dir INTEGER NOT NULL,
                 size INTEGER NOT NULL,
                 file_count INTEGER NOT NULL,
                 PRIMARY KEY (snapshot_id, path)
             );
             DELETE FROM disk_nodes WHERE snapshot_id IN (SELECT id FROM disk_snapshots WHERE complete = 0);
             DELETE FROM disk_snapshots WHERE complete = 0;",
        )?;
        Ok(())
    }

    pub fn save_disk_snapshot(
        &mut self,
        report: &DiskScanReport,
        label: Option<&str>,
    ) -> Result<i64, SnapshotDbError> {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let lbl = label.unwrap_or("Scan");

        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO disk_snapshots
             (label, root_path, created_at_unix_ms, total_bytes, total_files, total_dirs, complete)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            params![
                lbl,
                report.root_path.as_str(),
                now_ms,
                report.total_bytes as i64,
                report.total_files as i64,
                report.root_node.folder_count as i64,
            ],
        )?;
        let sid = tx.last_insert_rowid();

        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO disk_nodes (snapshot_id, path, name, is_dir, size, file_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            insert_tree_nodes(&mut stmt, sid, &report.root_node)?;
        }

        tx.execute(
            "UPDATE disk_snapshots SET complete = 1 WHERE id = ?1",
            params![sid],
        )?;
        tx.commit()?;
        Ok(sid)
    }

    pub fn list_disk_snapshots(
        &self,
        root_filter: Option<&str>,
    ) -> Result<Vec<DiskSnapshotInfo>, SnapshotDbError> {
        let mut out = Vec::new();
        let sql = if root_filter.is_some() {
            "SELECT id, label, root_path, created_at_unix_ms, total_bytes, total_files, total_dirs
             FROM disk_snapshots WHERE complete = 1 AND root_path = ?1 ORDER BY id DESC"
        } else {
            "SELECT id, label, root_path, created_at_unix_ms, total_bytes, total_files, total_dirs
             FROM disk_snapshots WHERE complete = 1 ORDER BY id DESC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<DiskSnapshotInfo> {
            Ok(DiskSnapshotInfo {
                id: row.get(0)?,
                label: CompactString::from(row.get::<_, String>(1)?),
                root_path: CompactString::from(row.get::<_, String>(2)?),
                created_at_unix_ms: row.get(3)?,
                total_bytes: row.get::<_, i64>(4)?.max(0) as u64,
                total_files: row.get::<_, i64>(5)?.max(0) as u64,
                total_dirs: row.get::<_, i64>(6)?.max(0) as u64,
            })
        };
        if let Some(rf) = root_filter {
            let rows = stmt.query_map(params![rf], map_row)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let rows = stmt.query_map([], map_row)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn delete_disk_snapshot(&mut self, id: i64) -> Result<bool, SnapshotDbError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM disk_nodes WHERE snapshot_id = ?1", params![id])?;
        let deleted = tx.execute("DELETE FROM disk_snapshots WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(deleted > 0)
    }

    pub fn diff_disk_snapshots(
        &self,
        baseline_id: i64,
        target_id: i64,
    ) -> Result<DiskSnapshotDiff, SnapshotDbError> {
        let base_info = self.get_info(baseline_id)?;
        let targ_info = self.get_info(target_id)?;
        let base_nodes = self.load_nodes_map(baseline_id)?;
        let targ_nodes = self.load_nodes_map(target_id)?;

        let mut added_paths = Vec::new();
        let mut removed_paths = Vec::new();
        let mut grown_paths = Vec::new();
        let mut shrunk_paths = Vec::new();

        for (path, &t_size) in &targ_nodes {
            match base_nodes.get(path) {
                None => {
                    added_paths.push(DiskPathDelta {
                        path: CompactString::from(path.as_str()),
                        baseline_bytes: 0,
                        target_bytes: t_size,
                        delta_bytes: t_size as i64,
                    });
                }
                Some(&b_size) if t_size > b_size => {
                    grown_paths.push(DiskPathDelta {
                        path: CompactString::from(path.as_str()),
                        baseline_bytes: b_size,
                        target_bytes: t_size,
                        delta_bytes: (t_size - b_size) as i64,
                    });
                }
                Some(&b_size) if t_size < b_size => {
                    shrunk_paths.push(DiskPathDelta {
                        path: CompactString::from(path.as_str()),
                        baseline_bytes: b_size,
                        target_bytes: t_size,
                        delta_bytes: -((b_size - t_size) as i64),
                    });
                }
                Some(_) => {}
            }
        }

        for (path, &b_size) in &base_nodes {
            if !targ_nodes.contains_key(path) {
                removed_paths.push(DiskPathDelta {
                    path: CompactString::from(path.as_str()),
                    baseline_bytes: b_size,
                    target_bytes: 0,
                    delta_bytes: -(b_size as i64),
                });
            }
        }

        added_paths.sort_by_key(|a| std::cmp::Reverse(a.delta_bytes));
        removed_paths.sort_by_key(|a| a.delta_bytes);
        grown_paths.sort_by_key(|a| std::cmp::Reverse(a.delta_bytes));
        shrunk_paths.sort_by_key(|a| a.delta_bytes);

        Ok(DiskSnapshotDiff {
            baseline_id,
            target_id,
            root_path: targ_info.root_path,
            total_delta_bytes: (targ_info.total_bytes as i64) - (base_info.total_bytes as i64),
            total_delta_files: (targ_info.total_files as i64) - (base_info.total_files as i64),
            added_paths,
            removed_paths,
            grown_paths,
            shrunk_paths,
        })
    }

    fn get_info(&self, id: i64) -> Result<DiskSnapshotInfo, SnapshotDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, label, root_path, created_at_unix_ms, total_bytes, total_files, total_dirs
             FROM disk_snapshots WHERE id = ?1 AND complete = 1",
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            Ok(DiskSnapshotInfo {
                id: row.get(0)?,
                label: CompactString::from(row.get::<_, String>(1)?),
                root_path: CompactString::from(row.get::<_, String>(2)?),
                created_at_unix_ms: row.get(3)?,
                total_bytes: row.get::<_, i64>(4)?.max(0) as u64,
                total_files: row.get::<_, i64>(5)?.max(0) as u64,
                total_dirs: row.get::<_, i64>(6)?.max(0) as u64,
            })
        } else {
            Err(SnapshotDbError::NotFound(id))
        }
    }

    fn load_nodes_map(&self, sid: i64) -> Result<HashMap<String, u64>, SnapshotDbError> {
        let mut stmt = self
            .conn
            .prepare("SELECT path, size FROM disk_nodes WHERE snapshot_id = ?1")?;
        let rows = stmt.query_map(params![sid], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?.max(0) as u64,
            ))
        })?;
        let mut map = HashMap::new();
        for r in rows {
            let (p, sz) = r?;
            map.insert(p, sz);
        }
        Ok(map)
    }
}

fn insert_tree_nodes(
    stmt: &mut rusqlite::Statement<'_>,
    sid: i64,
    root: &DiskNode,
) -> Result<(), rusqlite::Error> {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        stmt.execute(params![
            sid,
            node.full_path.as_str(),
            node.name.as_str(),
            i32::from(node.is_dir),
            node.size as i64,
            node.file_count as i64,
        ])?;
        for child in &node.children {
            if child.is_dir || child.size >= 4096 {
                stack.push(child);
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricsHistoryRow {
    pub id: i64,
    pub sampled_at_unix_ms: i64,
    pub generation: u64,
    pub cpu_percent: Option<f64>,
    pub mem_used_bytes: Option<f64>,
    pub mem_used_percent: Option<f64>,
    pub gpu_percent: Option<f64>,
    pub package_watts: Option<f64>,
    pub max_die_celsius: Option<f64>,
    pub disk_read_bps: Option<f64>,
    pub disk_write_bps: Option<f64>,
    pub net_rx_bps: Option<f64>,
    pub net_tx_bps: Option<f64>,
}

/// Alias for historical telemetry rows returned by `MetricsHistoryStore::query_range`.
pub type HistoryRecord = MetricsHistoryRow;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessRollupRow {
    pub bucket_ts: i64,
    pub pid: i32,
    pub process_name: String,
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    pub gpu_percent: f64,
    pub disk_bps: u64,
    pub net_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessRangeSummary {
    pub process_name: String,
    pub sample_count: u32,
    pub avg_cpu_percent: f64,
    pub peak_cpu_percent: f64,
    pub peak_memory_bytes: u64,
    pub avg_gpu_percent: f64,
    pub peak_disk_bps: u64,
    pub peak_net_bps: u64,
}

/// 7-day retention window for `process_history_rollups` (Unix seconds).
const PROCESS_ROLLUP_RETENTION_SECS: i64 = 7 * 86_400;
/// Maximum unique processes persisted per rollup bucket.
const PROCESS_ROLLUP_CAP: usize = 15;
/// Search radius in seconds when resolving the nearest rollup bucket in `query_process_moment`.
const PROCESS_MOMENT_RADIUS_SECS: i64 = 120;

/// Rolling SQLite history store (`telemetry.db`) preserving `NULL` for unavailable metrics.
pub struct MetricsHistoryStore {
    conn: Connection,
}

impl MetricsHistoryStore {
    pub fn open_in_memory() -> Result<Self, SnapshotDbError> {
        let conn = Connection::open_in_memory()?;
        let s = Self { conn };
        s.init_schema()?;
        Ok(s)
    }

    pub fn open_path(path: &Path) -> Result<Self, SnapshotDbError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        let s = Self { conn };
        s.init_schema()?;
        Ok(s)
    }

    fn init_schema(&self) -> Result<(), SnapshotDbError> {
        self.conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS metrics_history (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 sampled_at_unix_ms INTEGER NOT NULL,
                 generation INTEGER NOT NULL,
                 cpu_percent REAL,
                 mem_used_bytes REAL,
                 mem_used_percent REAL,
                 gpu_percent REAL,
                 package_watts REAL,
                 max_die_celsius REAL,
                 disk_read_bps REAL,
                 disk_write_bps REAL,
                 net_rx_bps REAL,
                 net_tx_bps REAL
             );
             CREATE INDEX IF NOT EXISTS idx_metrics_history_ts
                 ON metrics_history (sampled_at_unix_ms);
             CREATE TABLE IF NOT EXISTS process_history_rollups (
                 bucket_ts INTEGER NOT NULL,
                 pid INTEGER NOT NULL,
                 process_name TEXT NOT NULL,
                 cpu_percent REAL NOT NULL,
                 memory_bytes INTEGER NOT NULL,
                 gpu_percent REAL NOT NULL,
                 disk_bps INTEGER NOT NULL,
                 net_bps INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_proc_rollups_ts
                 ON process_history_rollups (bucket_ts);",
        )?;
        Ok(())
    }

    pub fn insert_snapshot(
        &self,
        snap: &SystemSnapshot,
        sampled_at_unix_ms: i64,
    ) -> Result<i64, SnapshotDbError> {
        let opt = |m: &Metric<f64>| match m.reading {
            MetricReading::Measured { value, .. } if value.is_finite() => Some(value),
            _ => None,
        };
        let disk0 = snap.disks.first();
        let net0 = snap
            .networks
            .iter()
            .find(|n| n.interface.as_str() == "en0")
            .or_else(|| snap.networks.first());

        self.conn.execute(
            "INSERT INTO metrics_history (
                sampled_at_unix_ms, generation, cpu_percent, mem_used_bytes, mem_used_percent,
                gpu_percent, package_watts, max_die_celsius, disk_read_bps, disk_write_bps,
                net_rx_bps, net_tx_bps
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                sampled_at_unix_ms,
                snap.generation as i64,
                opt(&snap.system.cpu_percent),
                opt(&snap.system.mem_used_bytes),
                opt(&snap.system.mem_used_percent),
                opt(&snap.system.gpu_utilization_percent),
                opt(&snap.hardware_telemetry.soc_power.package_watts),
                opt(&snap.hardware_telemetry.thermals.max_die_celsius),
                disk0.and_then(|d| opt(&d.read_bytes_per_sec)),
                disk0.and_then(|d| opt(&d.write_bytes_per_sec)),
                net0.and_then(|n| opt(&n.rx_bytes_per_sec)),
                net0.and_then(|n| opt(&n.tx_bytes_per_sec)),
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn query_recent(&self, limit: usize) -> Result<Vec<MetricsHistoryRow>, SnapshotDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, sampled_at_unix_ms, generation, cpu_percent, mem_used_bytes,
                    mem_used_percent, gpu_percent, package_watts, max_die_celsius,
                    disk_read_bps, disk_write_bps, net_rx_bps, net_tx_bps
             FROM metrics_history
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.max(1) as i64], |r| {
            Ok(MetricsHistoryRow {
                id: r.get(0)?,
                sampled_at_unix_ms: r.get(1)?,
                generation: r.get::<_, i64>(2)?.max(0) as u64,
                cpu_percent: r.get(3)?,
                mem_used_bytes: r.get(4)?,
                mem_used_percent: r.get(5)?,
                gpu_percent: r.get(6)?,
                package_watts: r.get(7)?,
                max_die_celsius: r.get(8)?,
                disk_read_bps: r.get(9)?,
                disk_write_bps: r.get(10)?,
                net_rx_bps: r.get(11)?,
                net_tx_bps: r.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out.reverse();
        Ok(out)
    }

    pub fn row_count(&self) -> Result<usize, SnapshotDbError> {
        let cnt: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM metrics_history", [], |r| r.get(0))?;
        Ok(cnt.max(0) as usize)
    }

    pub fn prune_to_max_rows(&self, max_rows: usize) -> Result<usize, SnapshotDbError> {
        let deleted = self.conn.execute(
            "DELETE FROM metrics_history WHERE id NOT IN (
                 SELECT id FROM metrics_history ORDER BY id DESC LIMIT ?1
             )",
            params![max_rows.max(1) as i64],
        )?;
        Ok(deleted)
    }

    /// Queries time-bucketed `(bucket_ts_ms, avg_cpu, avg_mem, avg_temp)` points from `metrics_history`
    /// since `since_unix_ms`, downsampled to at most `max_buckets`.
    pub fn query_health_trend_points(
        &self,
        since_unix_ms: i64,
        max_buckets: usize,
    ) -> Result<Vec<(i64, f64, f64, f64)>, SnapshotDbError> {
        let mut stmt = self.conn.prepare(
            "SELECT sampled_at_unix_ms, cpu_percent, mem_used_percent, max_die_celsius
             FROM metrics_history
             WHERE sampled_at_unix_ms >= ?1
             ORDER BY sampled_at_unix_ms ASC",
        )?;
        let rows = stmt.query_map(params![since_unix_ms], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<f64>>(1)?,
                r.get::<_, Option<f64>>(2)?,
                r.get::<_, Option<f64>>(3)?,
            ))
        })?;
        let mut raw = Vec::new();
        for row in rows {
            raw.push(row?);
        }
        if raw.is_empty() {
            return Ok(Vec::new());
        }
        let buckets = max_buckets.max(1);
        let chunk_size = raw.len().div_ceil(buckets).max(1);
        let mut out = Vec::with_capacity(raw.len().div_ceil(chunk_size));
        for chunk in raw.chunks(chunk_size) {
            let mut ts_sum = 0_i128;
            let mut cpu_sum = 0.0_f64;
            let mut cpu_n = 0usize;
            let mut mem_sum = 0.0_f64;
            let mut mem_n = 0usize;
            let mut temp_sum = 0.0_f64;
            let mut temp_n = 0usize;
            for &(ts, cpu, mem, temp) in chunk {
                ts_sum += i128::from(ts);
                if let Some(v) = cpu.filter(|x| x.is_finite()) {
                    cpu_sum += v;
                    cpu_n += 1;
                }
                if let Some(v) = mem.filter(|x| x.is_finite()) {
                    mem_sum += v;
                    mem_n += 1;
                }
                if let Some(v) = temp.filter(|x| x.is_finite()) {
                    temp_sum += v;
                    temp_n += 1;
                }
            }
            let avg_ts = (ts_sum / (chunk.len() as i128)) as i64;
            let avg_cpu = if cpu_n > 0 {
                cpu_sum / (cpu_n as f64)
            } else {
                0.0
            };
            let avg_mem = if mem_n > 0 {
                mem_sum / (mem_n as f64)
            } else {
                0.0
            };
            let avg_temp = if temp_n > 0 {
                temp_sum / (temp_n as f64)
            } else {
                0.0
            };
            out.push((avg_ts, avg_cpu, avg_mem, avg_temp));
        }
        Ok(out)
    }

    /// Queries `metrics_history` across `[from_ts, to_ts]` (Unix milliseconds),
    /// downsampling cleanly to at most `max_points` rows when the range exceeds `max_points`.
    pub fn query_range(
        &self,
        from_ts: i64,
        to_ts: i64,
        max_points: usize,
    ) -> Result<Vec<HistoryRecord>, SnapshotDbError> {
        if max_points == 0 || to_ts < from_ts {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, sampled_at_unix_ms, generation, cpu_percent, mem_used_bytes,
                    mem_used_percent, gpu_percent, package_watts, max_die_celsius,
                    disk_read_bps, disk_write_bps, net_rx_bps, net_tx_bps
             FROM metrics_history
             WHERE sampled_at_unix_ms >= ?1 AND sampled_at_unix_ms <= ?2
             ORDER BY sampled_at_unix_ms ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![from_ts, to_ts], |r| {
            Ok(MetricsHistoryRow {
                id: r.get(0)?,
                sampled_at_unix_ms: r.get(1)?,
                generation: r.get::<_, i64>(2)?.max(0) as u64,
                cpu_percent: r.get(3)?,
                mem_used_bytes: r.get(4)?,
                mem_used_percent: r.get(5)?,
                gpu_percent: r.get(6)?,
                package_watts: r.get(7)?,
                max_die_celsius: r.get(8)?,
                disk_read_bps: r.get(9)?,
                disk_write_bps: r.get(10)?,
                net_rx_bps: r.get(11)?,
                net_tx_bps: r.get(12)?,
            })
        })?;
        let mut raw = Vec::new();
        for row in rows {
            raw.push(row?);
        }
        if raw.len() <= max_points {
            return Ok(raw);
        }

        let chunk_size = raw.len().div_ceil(max_points).max(1);
        let mut out = Vec::with_capacity(raw.len().div_ceil(chunk_size));
        for chunk in raw.chunks(chunk_size) {
            let last = chunk.last().expect("non-empty chunk");
            let avg_ts = (chunk
                .iter()
                .map(|r| i128::from(r.sampled_at_unix_ms))
                .sum::<i128>()
                / (chunk.len() as i128)) as i64;
            out.push(MetricsHistoryRow {
                id: last.id,
                sampled_at_unix_ms: avg_ts,
                generation: last.generation,
                cpu_percent: avg_opt(chunk.iter().map(|r| r.cpu_percent)),
                mem_used_bytes: avg_opt(chunk.iter().map(|r| r.mem_used_bytes)),
                mem_used_percent: avg_opt(chunk.iter().map(|r| r.mem_used_percent)),
                gpu_percent: avg_opt(chunk.iter().map(|r| r.gpu_percent)),
                package_watts: avg_opt(chunk.iter().map(|r| r.package_watts)),
                max_die_celsius: avg_opt(chunk.iter().map(|r| r.max_die_celsius)),
                disk_read_bps: avg_opt(chunk.iter().map(|r| r.disk_read_bps)),
                disk_write_bps: avg_opt(chunk.iter().map(|r| r.disk_write_bps)),
                net_rx_bps: avg_opt(chunk.iter().map(|r| r.net_rx_bps)),
                net_tx_bps: avg_opt(chunk.iter().map(|r| r.net_tx_bps)),
            });
        }
        Ok(out)
    }

    /// Selects the top 15 unique processes (union of top by CPU, memory, GPU, disk, net),
    /// inserts them into `process_history_rollups` in a single SQLite transaction,
    /// and prunes buckets older than 7 days (`bucket_ts - 7 * 86_400`).
    pub fn record_process_rollup_snapshot(
        &self,
        bucket_ts: i64,
        snap: &SystemSnapshot,
    ) -> Result<usize, SnapshotDbError> {
        let selected = select_top_process_rollups(bucket_ts, snap, PROCESS_ROLLUP_CAP);
        let cutoff_ts = bucket_ts.saturating_sub(PROCESS_ROLLUP_RETENTION_SECS);

        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO process_history_rollups (
                    bucket_ts, pid, process_name, cpu_percent, memory_bytes,
                    gpu_percent, disk_bps, net_bps
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for row in &selected {
                stmt.execute(params![
                    row.bucket_ts,
                    row.pid,
                    row.process_name.as_str(),
                    row.cpu_percent,
                    row.memory_bytes.min(i64::MAX as u64) as i64,
                    row.gpu_percent,
                    row.disk_bps.min(i64::MAX as u64) as i64,
                    row.net_bps.min(i64::MAX as u64) as i64,
                ])?;
            }
        }
        tx.execute(
            "DELETE FROM process_history_rollups WHERE bucket_ts < ?1",
            params![cutoff_ts],
        )?;
        tx.commit()?;
        Ok(selected.len())
    }

    /// Aggregates `process_history_rollups` by `process_name` across `[from_ts, to_ts]` (Unix seconds).
    /// `sort_by`: `"cpu"` (default), `"cpu_peak"`, `"memory"`, `"gpu"`, `"disk"`, or `"net"`.
    pub fn query_process_range(
        &self,
        from_ts: i64,
        to_ts: i64,
        sort_by: &str,
        limit: usize,
    ) -> Result<Vec<ProcessRangeSummary>, SnapshotDbError> {
        if limit == 0 || to_ts < from_ts {
            return Ok(Vec::new());
        }
        let order_clause = match sort_by {
            "cpu_peak" | "cpuPeak" => "ORDER BY peak_cpu_percent DESC, avg_cpu_percent DESC",
            "memory" | "mem" => "ORDER BY peak_memory_bytes DESC, avg_cpu_percent DESC",
            "gpu" => "ORDER BY avg_gpu_percent DESC, peak_cpu_percent DESC",
            "disk" => "ORDER BY peak_disk_bps DESC, avg_cpu_percent DESC",
            "net" => "ORDER BY peak_net_bps DESC, avg_cpu_percent DESC",
            _ => "ORDER BY avg_cpu_percent DESC, peak_cpu_percent DESC",
        };
        let sql = format!(
            "SELECT
                 process_name,
                 COUNT(*) AS sample_count,
                 AVG(cpu_percent) AS avg_cpu_percent,
                 MAX(cpu_percent) AS peak_cpu_percent,
                 MAX(memory_bytes) AS peak_memory_bytes,
                 AVG(gpu_percent) AS avg_gpu_percent,
                 MAX(disk_bps) AS peak_disk_bps,
                 MAX(net_bps) AS peak_net_bps
             FROM process_history_rollups
             WHERE bucket_ts >= ?1 AND bucket_ts <= ?2
             GROUP BY process_name
             {order_clause}
             LIMIT ?3"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![from_ts, to_ts, limit.max(1) as i64], |r| {
            Ok(ProcessRangeSummary {
                process_name: r.get(0)?,
                sample_count: r.get::<_, i64>(1)?.max(0) as u32,
                avg_cpu_percent: r.get(2)?,
                peak_cpu_percent: r.get(3)?,
                peak_memory_bytes: r.get::<_, i64>(4)?.max(0) as u64,
                avg_gpu_percent: r.get(5)?,
                peak_disk_bps: r.get::<_, i64>(6)?.max(0) as u64,
                peak_net_bps: r.get::<_, i64>(7)?.max(0) as u64,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Finds the nearest `bucket_ts` within ±120s of `target_ts` and returns its top processes.
    pub fn query_process_moment(
        &self,
        target_ts: i64,
        limit: usize,
    ) -> Result<(Option<i64>, Vec<ProcessRollupRow>), SnapshotDbError> {
        let min_ts = target_ts.saturating_sub(PROCESS_MOMENT_RADIUS_SECS);
        let max_ts = target_ts.saturating_add(PROCESS_MOMENT_RADIUS_SECS);
        let nearest: Option<i64> = self
            .conn
            .query_row(
                "SELECT bucket_ts
                 FROM process_history_rollups
                 WHERE bucket_ts >= ?1 AND bucket_ts <= ?2
                 ORDER BY ABS(bucket_ts - ?3) ASC, bucket_ts DESC
                 LIMIT 1",
                params![min_ts, max_ts, target_ts],
                |r| r.get(0),
            )
            .optional()?;

        let Some(bucket_ts) = nearest else {
            return Ok((None, Vec::new()));
        };
        if limit == 0 {
            return Ok((Some(bucket_ts), Vec::new()));
        }

        let mut stmt = self.conn.prepare(
            "SELECT bucket_ts, pid, process_name, cpu_percent, memory_bytes,
                    gpu_percent, disk_bps, net_bps
             FROM process_history_rollups
             WHERE bucket_ts = ?1
             ORDER BY cpu_percent DESC, memory_bytes DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![bucket_ts, limit.max(1) as i64], |r| {
            Ok(ProcessRollupRow {
                bucket_ts: r.get(0)?,
                pid: r.get(1)?,
                process_name: r.get(2)?,
                cpu_percent: r.get(3)?,
                memory_bytes: r.get::<_, i64>(4)?.max(0) as u64,
                gpu_percent: r.get(5)?,
                disk_bps: r.get::<_, i64>(6)?.max(0) as u64,
                net_bps: r.get::<_, i64>(7)?.max(0) as u64,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok((Some(bucket_ts), out))
    }
}

fn avg_opt<I>(iter: I) -> Option<f64>
where
    I: Iterator<Item = Option<f64>>,
{
    let mut sum = 0.0_f64;
    let mut count = 0usize;
    for v in iter.flatten() {
        if v.is_finite() {
            sum += v;
            count += 1;
        }
    }
    (count > 0).then(|| sum / (count as f64))
}

#[inline]
fn measured_nonneg(metric: &Metric<f64>) -> f64 {
    match metric.reading {
        MetricReading::Measured { value, .. } if value.is_finite() && value > 0.0 => value,
        _ => 0.0,
    }
}

fn select_top_process_rollups(
    bucket_ts: i64,
    snap: &SystemSnapshot,
    cap: usize,
) -> Vec<ProcessRollupRow> {
    if cap == 0 {
        return Vec::new();
    }
    let candidates: Vec<ProcessRollupRow> = snap
        .processes
        .iter()
        .filter(|p| p.exited_at_ns.is_none())
        .map(|p| {
            let cpu = measured_nonneg(&p.cpu_percent);
            let mem = {
                let fp = measured_nonneg(&p.phys_footprint_bytes);
                if fp > 0.0 {
                    fp
                } else {
                    measured_nonneg(&p.resident_bytes)
                }
            } as u64;
            let disk =
                (measured_nonneg(&p.disk_read_bytes) + measured_nonneg(&p.disk_write_bytes)) as u64;
            ProcessRollupRow {
                bucket_ts,
                pid: p.key.pid,
                process_name: p.name.to_string(),
                cpu_percent: cpu,
                memory_bytes: mem,
                gpu_percent: 0.0,
                disk_bps: disk,
                net_bps: 0,
            }
        })
        .collect();

    if candidates.is_empty() {
        return Vec::new();
    }

    let n = candidates.len();
    let mut by_cpu: Vec<usize> = (0..n).collect();
    by_cpu.sort_by(|&a, &b| {
        candidates[b]
            .cpu_percent
            .total_cmp(&candidates[a].cpu_percent)
            .then_with(|| candidates[b].memory_bytes.cmp(&candidates[a].memory_bytes))
    });

    let mut by_mem: Vec<usize> = (0..n).collect();
    by_mem.sort_by(|&a, &b| {
        candidates[b]
            .memory_bytes
            .cmp(&candidates[a].memory_bytes)
            .then_with(|| {
                candidates[b]
                    .cpu_percent
                    .total_cmp(&candidates[a].cpu_percent)
            })
    });

    let mut by_gpu: Vec<usize> = (0..n).collect();
    by_gpu.sort_by(|&a, &b| {
        candidates[b]
            .gpu_percent
            .total_cmp(&candidates[a].gpu_percent)
    });

    let mut by_disk: Vec<usize> = (0..n).collect();
    by_disk.sort_by(|&a, &b| candidates[b].disk_bps.cmp(&candidates[a].disk_bps));

    let mut by_net: Vec<usize> = (0..n).collect();
    by_net.sort_by(|&a, &b| candidates[b].net_bps.cmp(&candidates[a].net_bps));

    let mut seen_pids = HashSet::with_capacity(cap);
    let mut selected = Vec::with_capacity(cap.min(n));
    let mut cursors = [0usize; 5];

    while selected.len() < cap {
        let mut progressed = false;

        // Axis 0: CPU
        while cursors[0] < n {
            let idx = by_cpu[cursors[0]];
            cursors[0] += 1;
            if seen_pids.insert(candidates[idx].pid) {
                selected.push(candidates[idx].clone());
                progressed = true;
                break;
            }
        }
        if selected.len() >= cap {
            break;
        }

        // Axis 1: Memory
        while cursors[1] < n {
            let idx = by_mem[cursors[1]];
            cursors[1] += 1;
            if seen_pids.insert(candidates[idx].pid) {
                selected.push(candidates[idx].clone());
                progressed = true;
                break;
            }
        }
        if selected.len() >= cap {
            break;
        }

        // Axis 2: GPU (only when non-zero)
        while cursors[2] < n {
            let idx = by_gpu[cursors[2]];
            cursors[2] += 1;
            if candidates[idx].gpu_percent <= 0.0 {
                cursors[2] = n;
                break;
            }
            if seen_pids.insert(candidates[idx].pid) {
                selected.push(candidates[idx].clone());
                progressed = true;
                break;
            }
        }
        if selected.len() >= cap {
            break;
        }

        // Axis 3: Disk (only when non-zero)
        while cursors[3] < n {
            let idx = by_disk[cursors[3]];
            cursors[3] += 1;
            if candidates[idx].disk_bps == 0 {
                cursors[3] = n;
                break;
            }
            if seen_pids.insert(candidates[idx].pid) {
                selected.push(candidates[idx].clone());
                progressed = true;
                break;
            }
        }
        if selected.len() >= cap {
            break;
        }

        // Axis 4: Net (only when non-zero)
        while cursors[4] < n {
            let idx = by_net[cursors[4]];
            cursors[4] += 1;
            if candidates[idx].net_bps == 0 {
                cursors[4] = n;
                break;
            }
            if seen_pids.insert(candidates[idx].pid) {
                selected.push(candidates[idx].clone());
                progressed = true;
                break;
            }
        }

        if !progressed {
            break;
        }
    }

    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_health_trend_points_buckets_time_series_cleanly() {
        let store = MetricsHistoryStore::open_in_memory().expect("in-memory history store");
        let snap = SystemSnapshot::new_empty(1, 1_000_000);
        for i in 0..10_i64 {
            let mut s = snap.clone();
            let prov = nexus_core::MetricProvenance {
                source: nexus_core::SourceId(1),
                unit_tag: Some(nexus_core::UnitTag::PERCENT),
                sampled_at_ns: (i as u64 + 1) * 1_000_000_000,
                window_ns: 250_000_000,
                quality: nexus_core::MetricQuality::Authoritative,
                contributed_by_stale: false,
            };
            s.system.cpu_percent = Metric::measured(20.0 + (i as f64) * 2.0, prov);
            s.system.mem_used_percent = Metric::measured(50.0, prov);
            store
                .insert_snapshot(&s, 1_000 + i * 1_000)
                .expect("insert");
        }
        let pts = store
            .query_health_trend_points(1_000, 5)
            .expect("query trend");
        assert_eq!(pts.len(), 5);
        assert!(pts[0].1 < pts[4].1);
        assert!((pts[0].2 - 50.0).abs() < 1e-6);
    }

    fn make_proc(
        pid: i32,
        name: &str,
        cpu: f64,
        mem: f64,
        disk_read: f64,
        disk_write: f64,
    ) -> nexus_core::ProcessSnapshot {
        let prov = nexus_core::MetricProvenance {
            source: nexus_core::SourceId(0),
            unit_tag: None,
            sampled_at_ns: 1_000_000,
            window_ns: 250_000_000,
            quality: nexus_core::MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        nexus_core::ProcessSnapshot {
            key: nexus_core::ProcessKey {
                pid,
                creation_token_us: pid as u64,
                uid: Some(501),
            },
            ppid: 1,
            name: CompactString::from(name),
            cpu_percent: Metric::measured(cpu, prov),
            phys_footprint_bytes: Metric::measured(mem, prov),
            resident_bytes: Metric::measured(mem, prov),
            disk_read_bytes: Metric::measured(disk_read, prov),
            disk_write_bytes: Metric::measured(disk_write, prov),
            exited_at_ns: None,
        }
    }

    #[test]
    fn query_range_returns_over_500_rows_and_downsamples_above_max_points() {
        let store = MetricsHistoryStore::open_in_memory().expect("in-memory history store");
        let prov = nexus_core::MetricProvenance {
            source: nexus_core::SourceId(1),
            unit_tag: Some(nexus_core::UnitTag::PERCENT),
            sampled_at_ns: 1_000_000_000,
            window_ns: 250_000_000,
            quality: nexus_core::MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        for i in 0..750_i64 {
            let mut s = SystemSnapshot::new_empty(i as u64 + 1, 1_000_000);
            s.system.cpu_percent = Metric::measured((i % 100) as f64, prov);
            store
                .insert_snapshot(&s, 1_000_000 + i * 1_000)
                .expect("insert");
        }

        let full = store
            .query_range(1_000_000, 1_750_000, 100_000)
            .expect("full range");
        assert_eq!(full.len(), 750);
        assert_eq!(full[0].sampled_at_unix_ms, 1_000_000);
        assert_eq!(full[749].sampled_at_unix_ms, 1_749_000);

        let downsampled = store
            .query_range(1_000_000, 1_750_000, 50)
            .expect("downsampled range");
        assert!(downsampled.len() <= 50);
        assert!(!downsampled.is_empty());
    }

    #[test]
    fn process_history_rollups_cap_prune_range_and_moment() {
        let store = MetricsHistoryStore::open_in_memory().expect("in-memory history store");

        let mut old_snap = SystemSnapshot::new_empty(1, 1_000_000);
        old_snap
            .processes
            .push(make_proc(900, "ancient_proc", 99.0, 1_000.0, 0.0, 0.0));
        let base_ts = 1_700_000_000_i64;
        let old_ts = base_ts - 7 * 86_400 - 10;
        assert_eq!(
            store
                .record_process_rollup_snapshot(old_ts, &old_snap)
                .expect("record old"),
            1
        );

        let mut snap1 = SystemSnapshot::new_empty(2, 2_000_000);
        for i in 0..20_i32 {
            let cpu = if i == 0 { 85.0 } else { (20 - i) as f64 };
            let mem = if i == 19 {
                9_000_000_000.0
            } else {
                (i as f64 + 1.0) * 1_000_000.0
            };
            let disk = if i == 18 { 500_000_000.0 } else { 0.0 };
            snap1.processes.push(make_proc(
                100 + i,
                &format!("proc_{i}"),
                cpu,
                mem,
                disk,
                0.0,
            ));
        }

        let inserted = store
            .record_process_rollup_snapshot(base_ts, &snap1)
            .expect("record snap1");
        assert_eq!(inserted, 15);

        // Old bucket (> 7 days before `base_ts`) must be pruned automatically.
        let ancient_query = store
            .query_process_moment(old_ts, 10)
            .expect("query ancient");
        assert_eq!(ancient_query.0, None);
        assert!(ancient_query.1.is_empty());

        // Second bucket 60s later with overlapping process names.
        let mut snap2 = SystemSnapshot::new_empty(3, 3_000_000);
        snap2
            .processes
            .push(make_proc(100, "proc_0", 45.0, 2_000_000.0, 0.0, 0.0));
        snap2
            .processes
            .push(make_proc(119, "proc_19", 5.0, 10_000_000_000.0, 0.0, 0.0));
        snap2.processes.push(make_proc(
            118,
            "proc_18",
            2.0,
            1_000_000.0,
            800_000_000.0,
            0.0,
        ));
        store
            .record_process_rollup_snapshot(base_ts + 60, &snap2)
            .expect("record snap2");

        let by_cpu = store
            .query_process_range(base_ts, base_ts + 60, "cpu", 5)
            .expect("range by cpu");
        assert_eq!(by_cpu[0].process_name, "proc_0");
        assert_eq!(by_cpu[0].sample_count, 2);
        assert!((by_cpu[0].avg_cpu_percent - 65.0).abs() < 1e-6);
        assert!((by_cpu[0].peak_cpu_percent - 85.0).abs() < 1e-6);

        let by_mem = store
            .query_process_range(base_ts, base_ts + 60, "memory", 5)
            .expect("range by mem");
        assert_eq!(by_mem[0].process_name, "proc_19");
        assert_eq!(by_mem[0].peak_memory_bytes, 10_000_000_000);

        let by_disk = store
            .query_process_range(base_ts, base_ts + 60, "disk", 5)
            .expect("range by disk");
        assert_eq!(by_disk[0].process_name, "proc_18");
        assert_eq!(by_disk[0].peak_disk_bps, 800_000_000);

        let (nearest_ts, moment_rows) = store
            .query_process_moment(base_ts + 50, 3)
            .expect("moment near base_ts + 60");
        assert_eq!(nearest_ts, Some(base_ts + 60));
        assert_eq!(moment_rows.len(), 3);
        assert_eq!(moment_rows[0].process_name, "proc_0");

        let (miss_ts, miss_rows) = store
            .query_process_moment(base_ts + 500, 3)
            .expect("moment outside 120s");
        assert_eq!(miss_ts, None);
        assert!(miss_rows.is_empty());
    }
}
