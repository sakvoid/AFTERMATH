use std::collections::HashSet;
use std::fs;
use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::blobs::{BlobStore, GcReport};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub root_id: String,
    pub root_path: String,
    pub project_alias: String,
    pub label: String,
    pub mode: String,
    pub state: String,
    pub started_at: String,
    pub stopped_at: Option<String>,
    pub include_patterns: Vec<String>,
    pub exclude_patterns: Vec<String>,
    pub max_file_kib: u64,
    pub max_session_mib: u64,
    pub retention_days: u64,
    pub config_digest: String,
    pub bytes_used: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventRecord {
    pub session_id: String,
    pub seq: i64,
    pub time: String,
    pub kind: String,
    pub summary: String,
    pub checkpoint_id: Option<String>,
    pub run_id: Option<String>,
    pub verdict: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OmittedPath {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeFacts {
    pub os: String,
    pub runner_mode: String,
    pub runner_image: String,
    pub image_id: String,
    pub cwd: String,
    pub env_present: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointRecord {
    pub id: String,
    pub session_id: String,
    pub seq: i64,
    pub label: String,
    pub time: String,
    pub manifest_digest: String,
    pub completeness: String,
    pub omitted_paths: Vec<OmittedPath>,
    pub runtime: RuntimeFacts,
    pub bytes_used: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryRecord {
    pub checkpoint_id: String,
    pub path: String,
    pub blob_id: String,
    pub mode: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    pub session_id: String,
    pub checkpoint_id: String,
    pub seq: i64,
    pub time: String,
    pub check_name: String,
    pub check_digest: String,
    pub image_id: String,
    pub verdict: String,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub signature: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncidentRecord {
    pub id: String,
    pub session_id: String,
    pub check_name: String,
    pub failed_run: String,
    pub recovered_run: Option<String>,
    pub evidence: String,
    pub report_json: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedTrialRecord {
    pub incident_id: String,
    pub trial_seq: i64,
    pub phase: String,
    pub input_digest: String,
    pub applied_files: Vec<String>,
    pub removed_files: Vec<String>,
    pub outcome: String,
    pub exit_code: Option<i32>,
    pub marker: Option<String>,
    pub cached: bool,
    pub state: String,
    pub container_id: Option<String>,
    pub duration_ms: u64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallRecord {
    pub id: String,
    pub session_id: String,
    pub project_alias: String,
    pub date: String,
    pub check_name: String,
    pub error_marker: String,
    pub runtime_summary: String,
    pub evidence: String,
    pub candidate_files: Vec<String>,
    pub context_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgetPlan {
    pub session_id: String,
    pub label: String,
    pub events: usize,
    pub checkpoints: usize,
    pub entries: usize,
    pub runs: usize,
    pub incidents: usize,
    pub trials: usize,
    pub recall_entries: usize,
    pub exclusive_blobs: usize,
    pub shared_blobs: usize,
    pub disclaimer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgetReport {
    pub session_id: String,
    pub deleted_events: usize,
    pub deleted_checkpoints: usize,
    pub deleted_runs: usize,
    pub deleted_incidents: usize,
    pub deleted_trials: usize,
    pub gc: GcReport,
    pub disclaimer: String,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(db_path: &Path) -> AppResult<Self> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA busy_timeout = 5000;",
        )?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> AppResult<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                root_id TEXT NOT NULL,
                root_path TEXT NOT NULL,
                project_alias TEXT NOT NULL,
                label TEXT NOT NULL,
                mode TEXT NOT NULL,
                state TEXT NOT NULL,
                started_at TEXT NOT NULL,
                stopped_at TEXT,
                include_json TEXT NOT NULL,
                exclude_json TEXT NOT NULL,
                max_file_kib INTEGER NOT NULL,
                max_session_mib INTEGER NOT NULL,
                retention_days INTEGER NOT NULL,
                config_digest TEXT NOT NULL,
                bytes_used INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS events (
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                seq INTEGER NOT NULL,
                time TEXT NOT NULL,
                kind TEXT NOT NULL,
                summary TEXT NOT NULL,
                checkpoint_id TEXT,
                run_id TEXT,
                verdict TEXT,
                detail TEXT,
                PRIMARY KEY (session_id, seq)
            );

            CREATE TABLE IF NOT EXISTS checkpoints (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                seq INTEGER NOT NULL,
                label TEXT NOT NULL,
                time TEXT NOT NULL,
                manifest_digest TEXT NOT NULL,
                completeness TEXT NOT NULL,
                omitted_json TEXT NOT NULL,
                runtime_json TEXT NOT NULL,
                bytes_used INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS entries (
                checkpoint_id TEXT NOT NULL REFERENCES checkpoints(id) ON DELETE CASCADE,
                path TEXT NOT NULL,
                blob_id TEXT NOT NULL,
                mode TEXT NOT NULL,
                bytes INTEGER NOT NULL,
                PRIMARY KEY (checkpoint_id, path)
            );

            CREATE TABLE IF NOT EXISTS runs (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                checkpoint_id TEXT NOT NULL REFERENCES checkpoints(id) ON DELETE CASCADE,
                seq INTEGER NOT NULL,
                time TEXT NOT NULL,
                check_name TEXT NOT NULL,
                check_digest TEXT NOT NULL,
                image_id TEXT NOT NULL,
                verdict TEXT NOT NULL,
                exit_code INTEGER NOT NULL,
                duration_ms INTEGER NOT NULL,
                signature TEXT,
                summary TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS incidents (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                check_name TEXT NOT NULL,
                failed_run TEXT NOT NULL,
                recovered_run TEXT,
                evidence TEXT NOT NULL,
                report_json TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS trials (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                incident_id TEXT NOT NULL REFERENCES incidents(id) ON DELETE CASCADE,
                trial_seq INTEGER NOT NULL,
                phase TEXT NOT NULL,
                input_digest TEXT NOT NULL,
                applied_json TEXT NOT NULL,
                removed_json TEXT NOT NULL,
                outcome TEXT NOT NULL,
                exit_code INTEGER,
                marker TEXT,
                cached INTEGER NOT NULL,
                state TEXT NOT NULL,
                container_id TEXT,
                duration_ms INTEGER NOT NULL,
                note TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS recall_index (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                project_alias TEXT NOT NULL,
                date TEXT NOT NULL,
                check_name TEXT NOT NULL,
                error_marker TEXT NOT NULL,
                runtime_summary TEXT NOT NULL,
                evidence TEXT NOT NULL,
                candidate_files_json TEXT NOT NULL,
                context_summary TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS owned_resources (
                container_id TEXT PRIMARY KEY,
                incident_id TEXT NOT NULL,
                created_at TEXT NOT NULL,
                state TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    /// Mark any running trials left over from a crash as `interrupted`.
    pub fn reconcile_interrupted_trials(&self) -> AppResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT container_id FROM owned_resources WHERE state = 'running'")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut containers = Vec::new();
        for r in rows {
            containers.push(r?);
        }
        self.conn.execute(
            "UPDATE trials SET state = 'interrupted' WHERE state = 'running'",
            [],
        )?;
        Ok(containers)
    }

    pub fn record_owned_container(&self, container_id: &str, incident_id: &str) -> AppResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO owned_resources (container_id, incident_id, created_at, state)
             VALUES (?1, ?2, ?3, 'running')",
            params![container_id, incident_id, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn mark_owned_container_cleaned(&self, container_id: &str) -> AppResult<()> {
        self.conn.execute(
            "UPDATE owned_resources SET state = 'cleaned' WHERE container_id = ?1",
            params![container_id],
        )?;
        Ok(())
    }

    pub fn active_session_for_root(&self, root_id: &str) -> AppResult<Option<SessionRecord>> {
        self.conn
            .query_row(
                "SELECT id, root_id, root_path, project_alias, label, mode, state, started_at,
                        stopped_at, include_json, exclude_json, max_file_kib, max_session_mib,
                        retention_days, config_digest, bytes_used
                 FROM sessions
                 WHERE root_id = ?1 AND state = 'RECORDING'
                 ORDER BY started_at DESC
                 LIMIT 1",
                params![root_id],
                row_to_session,
            )
            .optional()
            .map_err(AppError::from)
    }

    pub fn insert_session(&self, s: &SessionRecord) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO sessions (
                id, root_id, root_path, project_alias, label, mode, state, started_at,
                stopped_at, include_json, exclude_json, max_file_kib, max_session_mib,
                retention_days, config_digest, bytes_used
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
            params![
                s.id,
                s.root_id,
                s.root_path,
                s.project_alias,
                s.label,
                s.mode,
                s.state,
                s.started_at,
                s.stopped_at,
                serde_json::to_string(&s.include_patterns)?,
                serde_json::to_string(&s.exclude_patterns)?,
                s.max_file_kib as i64,
                s.max_session_mib as i64,
                s.retention_days as i64,
                s.config_digest,
                s.bytes_used as i64,
            ],
        )?;
        Ok(())
    }

    pub fn update_session_state(
        &self,
        session_id: &str,
        state: &str,
        stopped_at: Option<&str>,
    ) -> AppResult<()> {
        self.conn.execute(
            "UPDATE sessions SET state = ?1, stopped_at = COALESCE(?2, stopped_at) WHERE id = ?3",
            params![state, stopped_at, session_id],
        )?;
        Ok(())
    }

    pub fn add_session_bytes(&self, session_id: &str, delta: u64) -> AppResult<()> {
        self.conn.execute(
            "UPDATE sessions SET bytes_used = bytes_used + ?1 WHERE id = ?2",
            params![delta as i64, session_id],
        )?;
        Ok(())
    }

    pub fn get_session(&self, session_id: &str) -> AppResult<Option<SessionRecord>> {
        self.conn
            .query_row(
                "SELECT id, root_id, root_path, project_alias, label, mode, state, started_at,
                        stopped_at, include_json, exclude_json, max_file_kib, max_session_mib,
                        retention_days, config_digest, bytes_used
                 FROM sessions WHERE id = ?1",
                params![session_id],
                row_to_session,
            )
            .optional()
            .map_err(AppError::from)
    }

    pub fn latest_session(&self, root_id: Option<&str>) -> AppResult<Option<SessionRecord>> {
        match root_id {
            Some(rid) => self
                .conn
                .query_row(
                    "SELECT id, root_id, root_path, project_alias, label, mode, state, started_at,
                            stopped_at, include_json, exclude_json, max_file_kib, max_session_mib,
                            retention_days, config_digest, bytes_used
                     FROM sessions WHERE root_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1",
                    params![rid],
                    row_to_session,
                )
                .optional()
                .map_err(AppError::from),
            None => self
                .conn
                .query_row(
                    "SELECT id, root_id, root_path, project_alias, label, mode, state, started_at,
                            stopped_at, include_json, exclude_json, max_file_kib, max_session_mib,
                            retention_days, config_digest, bytes_used
                     FROM sessions ORDER BY started_at DESC, rowid DESC LIMIT 1",
                    [],
                    row_to_session,
                )
                .optional()
                .map_err(AppError::from),
        }
    }

    pub fn list_sessions(&self) -> AppResult<Vec<SessionRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, root_id, root_path, project_alias, label, mode, state, started_at,
                    stopped_at, include_json, exclude_json, max_file_kib, max_session_mib,
                    retention_days, config_digest, bytes_used
             FROM sessions ORDER BY started_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], row_to_session)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn next_event_seq(&self, session_id: &str) -> AppResult<i64> {
        let max_seq: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM events WHERE session_id = ?1",
            params![session_id],
            |r| r.get(0),
        )?;
        Ok(max_seq + 1)
    }

    pub fn append_event(&self, ev: &EventRecord) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO events (session_id, seq, time, kind, summary, checkpoint_id, run_id, verdict, detail)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                ev.session_id,
                ev.seq,
                ev.time,
                ev.kind,
                ev.summary,
                ev.checkpoint_id,
                ev.run_id,
                ev.verdict,
                ev.detail,
            ],
        )?;
        Ok(())
    }

    pub fn list_events(&self, session_id: &str) -> AppResult<Vec<EventRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT session_id, seq, time, kind, summary, checkpoint_id, run_id, verdict, detail
             FROM events WHERE session_id = ?1 ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], |r| {
            Ok(EventRecord {
                session_id: r.get(0)?,
                seq: r.get(1)?,
                time: r.get(2)?,
                kind: r.get(3)?,
                summary: r.get(4)?,
                checkpoint_id: r.get(5)?,
                run_id: r.get(6)?,
                verdict: r.get(7)?,
                detail: r.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn next_checkpoint_seq(&self, session_id: &str) -> AppResult<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM checkpoints WHERE session_id = ?1",
            params![session_id],
            |r| r.get(0),
        )?;
        Ok(count as usize + 1)
    }

    pub fn insert_checkpoint(
        &self,
        cp: &CheckpointRecord,
        entries: &[EntryRecord],
    ) -> AppResult<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO checkpoints (id, session_id, seq, label, time, manifest_digest, completeness, omitted_json, runtime_json, bytes_used)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                cp.id,
                cp.session_id,
                cp.seq,
                cp.label,
                cp.time,
                cp.manifest_digest,
                cp.completeness,
                serde_json::to_string(&cp.omitted_paths)?,
                serde_json::to_string(&cp.runtime)?,
                cp.bytes_used as i64,
            ],
        )?;
        for e in entries {
            tx.execute(
                "INSERT INTO entries (checkpoint_id, path, blob_id, mode, bytes)
                 VALUES (?1,?2,?3,?4,?5)",
                params![e.checkpoint_id, e.path, e.blob_id, e.mode, e.bytes as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_checkpoints(&self, session_id: &str) -> AppResult<Vec<CheckpointRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, seq, label, time, manifest_digest, completeness, omitted_json, runtime_json, bytes_used
             FROM checkpoints WHERE session_id = ?1 ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], row_to_checkpoint)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_checkpoint(&self, checkpoint_id: &str) -> AppResult<Option<CheckpointRecord>> {
        self.conn
            .query_row(
                "SELECT id, session_id, seq, label, time, manifest_digest, completeness, omitted_json, runtime_json, bytes_used
                 FROM checkpoints WHERE id = ?1",
                params![checkpoint_id],
                row_to_checkpoint,
            )
            .optional()
            .map_err(AppError::from)
    }

    pub fn list_entries(&self, checkpoint_id: &str) -> AppResult<Vec<EntryRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT checkpoint_id, path, blob_id, mode, bytes
             FROM entries WHERE checkpoint_id = ?1 ORDER BY path ASC",
        )?;
        let rows = stmt.query_map(params![checkpoint_id], |r| {
            Ok(EntryRecord {
                checkpoint_id: r.get(0)?,
                path: r.get(1)?,
                blob_id: r.get(2)?,
                mode: r.get(3)?,
                bytes: r.get::<_, i64>(4)? as u64,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn insert_run(&self, run: &RunRecord) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO runs (id, session_id, checkpoint_id, seq, time, check_name, check_digest, image_id, verdict, exit_code, duration_ms, signature, summary)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![
                run.id,
                run.session_id,
                run.checkpoint_id,
                run.seq,
                run.time,
                run.check_name,
                run.check_digest,
                run.image_id,
                run.verdict,
                run.exit_code,
                run.duration_ms as i64,
                run.signature,
                run.summary,
            ],
        )?;
        Ok(())
    }

    pub fn next_run_count(&self, session_id: &str) -> AppResult<usize> {
        let c: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM runs WHERE session_id = ?1",
            params![session_id],
            |r| r.get(0),
        )?;
        Ok(c as usize + 1)
    }

    pub fn list_runs(&self, session_id: &str) -> AppResult<Vec<RunRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, checkpoint_id, seq, time, check_name, check_digest, image_id, verdict, exit_code, duration_ms, signature, summary
             FROM runs WHERE session_id = ?1 ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id], |r| {
            Ok(RunRecord {
                id: r.get(0)?,
                session_id: r.get(1)?,
                checkpoint_id: r.get(2)?,
                seq: r.get(3)?,
                time: r.get(4)?,
                check_name: r.get(5)?,
                check_digest: r.get(6)?,
                image_id: r.get(7)?,
                verdict: r.get(8)?,
                exit_code: r.get(9)?,
                duration_ms: r.get::<_, i64>(10)? as u64,
                signature: r.get(11)?,
                summary: r.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn upsert_incident(&self, inc: &IncidentRecord) -> AppResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO incidents (id, session_id, check_name, failed_run, recovered_run, evidence, report_json, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                inc.id,
                inc.session_id,
                inc.check_name,
                inc.failed_run,
                inc.recovered_run,
                inc.evidence,
                inc.report_json,
                inc.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_incident(&self, id: &str) -> AppResult<Option<IncidentRecord>> {
        self.conn
            .query_row(
                "SELECT id, session_id, check_name, failed_run, recovered_run, evidence, report_json, created_at
                 FROM incidents WHERE id = ?1",
                params![id],
                |r| {
                    Ok(IncidentRecord {
                        id: r.get(0)?,
                        session_id: r.get(1)?,
                        check_name: r.get(2)?,
                        failed_run: r.get(3)?,
                        recovered_run: r.get(4)?,
                        evidence: r.get(5)?,
                        report_json: r.get(6)?,
                        created_at: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(AppError::from)
    }

    pub fn list_incidents(&self, session_id: &str) -> AppResult<Vec<IncidentRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, check_name, failed_run, recovered_run, evidence, report_json, created_at
             FROM incidents WHERE session_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![session_id], |r| {
            Ok(IncidentRecord {
                id: r.get(0)?,
                session_id: r.get(1)?,
                check_name: r.get(2)?,
                failed_run: r.get(3)?,
                recovered_run: r.get(4)?,
                evidence: r.get(5)?,
                report_json: r.get(6)?,
                created_at: r.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn replace_trials(
        &self,
        incident_id: &str,
        trials: &[PersistedTrialRecord],
    ) -> AppResult<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM trials WHERE incident_id = ?1",
            params![incident_id],
        )?;
        for t in trials {
            tx.execute(
                "INSERT INTO trials (
                    incident_id, trial_seq, phase, input_digest, applied_json, removed_json,
                    outcome, exit_code, marker, cached, state, container_id, duration_ms, note
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                params![
                    t.incident_id,
                    t.trial_seq,
                    t.phase,
                    t.input_digest,
                    serde_json::to_string(&t.applied_files)?,
                    serde_json::to_string(&t.removed_files)?,
                    t.outcome,
                    t.exit_code,
                    t.marker,
                    if t.cached { 1 } else { 0 },
                    t.state,
                    t.container_id,
                    t.duration_ms as i64,
                    t.note,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_trials(&self, incident_id: &str) -> AppResult<Vec<PersistedTrialRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT incident_id, trial_seq, phase, input_digest, applied_json, removed_json,
                    outcome, exit_code, marker, cached, state, container_id, duration_ms, note
             FROM trials WHERE incident_id = ?1 ORDER BY trial_seq ASC",
        )?;
        let rows = stmt.query_map(params![incident_id], |r| {
            let applied_raw: String = r.get(4)?;
            let removed_raw: String = r.get(5)?;
            Ok(PersistedTrialRecord {
                incident_id: r.get(0)?,
                trial_seq: r.get(1)?,
                phase: r.get(2)?,
                input_digest: r.get(3)?,
                applied_files: serde_json::from_str(&applied_raw).unwrap_or_default(),
                removed_files: serde_json::from_str(&removed_raw).unwrap_or_default(),
                outcome: r.get(6)?,
                exit_code: r.get(7)?,
                marker: r.get(8)?,
                cached: r.get::<_, i64>(9)? != 0,
                state: r.get(10)?,
                container_id: r.get(11)?,
                duration_ms: r.get::<_, i64>(12)? as u64,
                note: r.get(13)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn upsert_recall(&self, rec: &RecallRecord) -> AppResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO recall_index (
                id, session_id, project_alias, date, check_name, error_marker,
                runtime_summary, evidence, candidate_files_json, context_summary
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                rec.id,
                rec.session_id,
                rec.project_alias,
                rec.date,
                rec.check_name,
                rec.error_marker,
                rec.runtime_summary,
                rec.evidence,
                serde_json::to_string(&rec.candidate_files)?,
                rec.context_summary,
            ],
        )?;
        Ok(())
    }

    pub fn search_recall(
        &self,
        query: &str,
        project: Option<&str>,
        runtime: Option<&str>,
        evidence: Option<&str>,
    ) -> AppResult<Vec<RecallRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, project_alias, date, check_name, error_marker,
                    runtime_summary, evidence, candidate_files_json, context_summary
             FROM recall_index ORDER BY date DESC, id DESC",
        )?;
        let q = query.trim().to_ascii_lowercase();
        let proj_f = project.map(|s| s.to_ascii_lowercase());
        let rt_f = runtime.map(|s| s.to_ascii_lowercase());
        let ev_f = evidence.map(|s| s.to_ascii_lowercase());

        let rows = stmt.query_map([], |r| {
            let files_raw: String = r.get(8)?;
            Ok(RecallRecord {
                id: r.get(0)?,
                session_id: r.get(1)?,
                project_alias: r.get(2)?,
                date: r.get(3)?,
                check_name: r.get(4)?,
                error_marker: r.get(5)?,
                runtime_summary: r.get(6)?,
                evidence: r.get(7)?,
                candidate_files: serde_json::from_str(&files_raw).unwrap_or_default(),
                context_summary: r.get(9)?,
            })
        })?;

        let mut out = Vec::new();
        for r in rows {
            let rec = r?;
            if let Some(p) = &proj_f {
                if !rec.project_alias.to_ascii_lowercase().contains(p) {
                    continue;
                }
            }
            if let Some(rt) = &rt_f {
                if !rec.runtime_summary.to_ascii_lowercase().contains(rt) {
                    continue;
                }
            }
            if let Some(ev) = &ev_f {
                if rec.evidence.to_ascii_lowercase() != *ev {
                    continue;
                }
            }
            if !q.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    rec.error_marker,
                    rec.check_name,
                    rec.project_alias,
                    rec.context_summary,
                    rec.candidate_files.join(" "),
                    rec.runtime_summary
                )
                .to_ascii_lowercase();
                if !q.split_whitespace().all(|tok| hay.contains(tok)) {
                    continue;
                }
            }
            out.push(rec);
        }
        Ok(out)
    }

    pub fn referenced_blobs(&self) -> AppResult<HashSet<String>> {
        let mut stmt = self.conn.prepare("SELECT DISTINCT blob_id FROM entries")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut set = HashSet::new();
        for r in rows {
            set.insert(r?);
        }
        Ok(set)
    }

    fn blobs_for_session(&self, session_id: &str) -> AppResult<HashSet<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT e.blob_id
             FROM entries e
             JOIN checkpoints c ON c.id = e.checkpoint_id
             WHERE c.session_id = ?1",
        )?;
        let rows = stmt.query_map(params![session_id], |r| r.get::<_, String>(0))?;
        let mut set = HashSet::new();
        for r in rows {
            set.insert(r?);
        }
        Ok(set)
    }

    fn blobs_outside_session(&self, session_id: &str) -> AppResult<HashSet<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT e.blob_id
             FROM entries e
             JOIN checkpoints c ON c.id = e.checkpoint_id
             WHERE c.session_id != ?1",
        )?;
        let rows = stmt.query_map(params![session_id], |r| r.get::<_, String>(0))?;
        let mut set = HashSet::new();
        for r in rows {
            set.insert(r?);
        }
        Ok(set)
    }

    pub fn plan_forget(&self, session_id: &str) -> AppResult<ForgetPlan> {
        let session = self
            .get_session(session_id)?
            .ok_or_else(|| AppError::invalid(format!("Session `{session_id}` not found")))?;

        let count_i = |sql: &str| -> AppResult<usize> {
            let c: i64 = self
                .conn
                .query_row(sql, params![session_id], |r| r.get(0))?;
            Ok(c as usize)
        };

        let events = count_i("SELECT COUNT(*) FROM events WHERE session_id = ?1")?;
        let checkpoints = count_i("SELECT COUNT(*) FROM checkpoints WHERE session_id = ?1")?;
        let entries = count_i(
            "SELECT COUNT(*) FROM entries e JOIN checkpoints c ON c.id = e.checkpoint_id WHERE c.session_id = ?1",
        )?;
        let runs = count_i("SELECT COUNT(*) FROM runs WHERE session_id = ?1")?;
        let incidents = count_i("SELECT COUNT(*) FROM incidents WHERE session_id = ?1")?;
        let trials = count_i(
            "SELECT COUNT(*) FROM trials t JOIN incidents i ON i.id = t.incident_id WHERE i.session_id = ?1",
        )?;
        let recall_entries = count_i("SELECT COUNT(*) FROM recall_index WHERE session_id = ?1")?;

        let sess_blobs = self.blobs_for_session(session_id)?;
        let other_blobs = self.blobs_outside_session(session_id)?;
        let shared = sess_blobs.intersection(&other_blobs).count();
        let exclusive = sess_blobs.len().saturating_sub(shared);

        Ok(ForgetPlan {
            session_id: session.id,
            label: session.label,
            events,
            checkpoints,
            entries,
            runs,
            incidents,
            trials,
            recall_entries,
            exclusive_blobs: exclusive,
            shared_blobs: shared,
            disclaimer:
                "Exported report files and OS/system backups are outside AFTERMATH's control."
                    .to_string(),
        })
    }

    pub fn execute_forget(&self, session_id: &str, blobs: &BlobStore) -> AppResult<ForgetReport> {
        let plan = self.plan_forget(session_id)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM owned_resources WHERE incident_id IN (SELECT id FROM incidents WHERE session_id = ?1)",
            params![session_id],
        )?;
        tx.execute("DELETE FROM sessions WHERE id = ?1", params![session_id])?;
        tx.commit()?;

        let referenced = self.referenced_blobs()?;
        let gc = blobs.gc_unreferenced(&referenced)?;

        Ok(ForgetReport {
            session_id: plan.session_id,
            deleted_events: plan.events,
            deleted_checkpoints: plan.checkpoints,
            deleted_runs: plan.runs,
            deleted_incidents: plan.incidents,
            deleted_trials: plan.trials,
            gc,
            disclaimer: plan.disclaimer,
        })
    }

    /// Expire sessions older than their configured `retention_days`.
    pub fn expire_old_sessions(
        &self,
        blobs: &BlobStore,
        now: DateTime<Utc>,
    ) -> AppResult<Vec<ForgetReport>> {
        let sessions = self.list_sessions()?;
        let mut expired = Vec::new();
        for s in sessions {
            if s.state == "RECORDING" {
                continue;
            }
            let started = match DateTime::parse_from_rfc3339(&s.started_at) {
                Ok(dt) => dt.with_timezone(&Utc),
                Err(_) => continue,
            };
            if now - started > Duration::days(s.retention_days as i64) {
                expired.push(self.execute_forget(&s.id, blobs)?);
            }
        }
        Ok(expired)
    }
}

fn row_to_session(r: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    let include_raw: String = r.get(9)?;
    let exclude_raw: String = r.get(10)?;
    Ok(SessionRecord {
        id: r.get(0)?,
        root_id: r.get(1)?,
        root_path: r.get(2)?,
        project_alias: r.get(3)?,
        label: r.get(4)?,
        mode: r.get(5)?,
        state: r.get(6)?,
        started_at: r.get(7)?,
        stopped_at: r.get(8)?,
        include_patterns: serde_json::from_str(&include_raw).unwrap_or_default(),
        exclude_patterns: serde_json::from_str(&exclude_raw).unwrap_or_default(),
        max_file_kib: r.get::<_, i64>(11)? as u64,
        max_session_mib: r.get::<_, i64>(12)? as u64,
        retention_days: r.get::<_, i64>(13)? as u64,
        config_digest: r.get(14)?,
        bytes_used: r.get::<_, i64>(15)? as u64,
    })
}

fn row_to_checkpoint(r: &rusqlite::Row<'_>) -> rusqlite::Result<CheckpointRecord> {
    let omitted_raw: String = r.get(7)?;
    let runtime_raw: String = r.get(8)?;
    Ok(CheckpointRecord {
        id: r.get(0)?,
        session_id: r.get(1)?,
        seq: r.get(2)?,
        label: r.get(3)?,
        time: r.get(4)?,
        manifest_digest: r.get(5)?,
        completeness: r.get(6)?,
        omitted_paths: serde_json::from_str(&omitted_raw).unwrap_or_default(),
        runtime: serde_json::from_str(&runtime_raw).unwrap_or(RuntimeFacts {
            os: "unknown".to_string(),
            runner_mode: "unknown".to_string(),
            runner_image: "unknown".to_string(),
            image_id: "unknown".to_string(),
            cwd: ".".to_string(),
            env_present: vec![],
        }),
        bytes_used: r.get::<_, i64>(9)? as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn persists_session_across_reopen_and_forgets_unreferenced_blobs() {
        let tmp = tempdir().unwrap();
        let db = tmp.path().join("aftermath.db");
        let blobs = BlobStore::open(tmp.path().join("blobs")).unwrap();
        let b1 = blobs.put(b"shared").unwrap();
        let b2 = blobs.put(b"only-s1").unwrap();

        {
            let store = Store::open(&db).unwrap();
            let s1 = SessionRecord {
                id: "s-1".into(),
                root_id: "r1".into(),
                root_path: "/tmp/repo".into(),
                project_alias: "demo".into(),
                label: "first".into(),
                mode: "explicit".into(),
                state: "STOPPED".into(),
                started_at: Utc::now().to_rfc3339(),
                stopped_at: Some(Utc::now().to_rfc3339()),
                include_patterns: vec!["src/**".into()],
                exclude_patterns: vec![],
                max_file_kib: 256,
                max_session_mib: 64,
                retention_days: 14,
                config_digest: "abc".into(),
                bytes_used: 13,
            };
            let s2 = SessionRecord {
                id: "s-2".into(),
                label: "second".into(),
                ..s1.clone()
            };
            store.insert_session(&s1).unwrap();
            store.insert_session(&s2).unwrap();

            let rt = RuntimeFacts {
                os: "linux".into(),
                runner_mode: "fixture-runner".into(),
                runner_image: "aftermath-fixture:local".into(),
                image_id: "sha256:abc".into(),
                cwd: ".".into(),
                env_present: vec![],
            };
            store
                .insert_checkpoint(
                    &CheckpointRecord {
                        id: "c1".into(),
                        session_id: "s-1".into(),
                        seq: 1,
                        label: "fail".into(),
                        time: Utc::now().to_rfc3339(),
                        manifest_digest: "m1".into(),
                        completeness: "complete".into(),
                        omitted_paths: vec![],
                        runtime: rt.clone(),
                        bytes_used: 13,
                    },
                    &[
                        EntryRecord {
                            checkpoint_id: "c1".into(),
                            path: "src/a.rs".into(),
                            blob_id: b1.clone(),
                            mode: "100644".into(),
                            bytes: 6,
                        },
                        EntryRecord {
                            checkpoint_id: "c1".into(),
                            path: "src/b.rs".into(),
                            blob_id: b2.clone(),
                            mode: "100644".into(),
                            bytes: 7,
                        },
                    ],
                )
                .unwrap();
            store
                .insert_checkpoint(
                    &CheckpointRecord {
                        id: "c2".into(),
                        session_id: "s-2".into(),
                        seq: 1,
                        label: "pass".into(),
                        time: Utc::now().to_rfc3339(),
                        manifest_digest: "m2".into(),
                        completeness: "complete".into(),
                        omitted_paths: vec![],
                        runtime: rt,
                        bytes_used: 6,
                    },
                    &[EntryRecord {
                        checkpoint_id: "c2".into(),
                        path: "src/a.rs".into(),
                        blob_id: b1.clone(),
                        mode: "100644".into(),
                        bytes: 6,
                    }],
                )
                .unwrap();
        }

        let reopened = Store::open(&db).unwrap();
        let plan = reopened.plan_forget("s-1").unwrap();
        assert_eq!(plan.exclusive_blobs, 1);
        assert_eq!(plan.shared_blobs, 1);

        let report = reopened.execute_forget("s-1", &blobs).unwrap();
        assert_eq!(report.gc.removed_blobs, 1);
        assert!(blobs.exists(&b1));
        assert!(!blobs.exists(&b2));
    }
}
