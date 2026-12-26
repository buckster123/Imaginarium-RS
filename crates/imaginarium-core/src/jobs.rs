//! SQLite job store.

use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, TransactionBehavior};
use tracing::debug;
use ulid::Ulid;

use crate::config::LimitsConfig;
use crate::error::{Error, Result};
use crate::types::{JobId, JobMode, JobResult, JobStatus, UsageInfo};

/// Open a SQLite database in `WAL` mode with a 5-second busy timeout and
/// owner-only (`0600`) file permissions on Unix.
pub(crate) fn open_sqlite_wal(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
    )?;
    tighten_private_file_permissions(path);
    Ok(conn)
}

/// Set `0600` permissions on sensitive SQLite DB / config files (+ `-wal`/`-shm` sidecars).
pub(crate) fn tighten_private_file_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        if let Some(s) = path.to_str() {
            for suffix in ["-wal", "-shm"] {
                let sidecar = std::path::PathBuf::from(format!("{s}{suffix}"));
                if sidecar.exists() {
                    let _ =
                        std::fs::set_permissions(&sidecar, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Return UTC start-of-day (`00:00:00Z`) for daily spend cap accounting.
pub fn utc_day_start() -> DateTime<Utc> {
    Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|dt| dt.and_utc())
        .unwrap_or_else(Utc::now)
}

/// Sync job store — Connection is !Sync, so we mutex it for axum Send futures.
pub struct JobStore {
    conn: Mutex<Connection>,
}

pub const JOB_LIST_DEFAULT: usize = 20;
pub const JOB_LIST_MAX: usize = 100;

/// 0 → default 20. Anything above [`JOB_LIST_MAX`] is capped (HTTP/CLI/MCP).
pub fn sanitize_job_list_limit(limit: usize) -> usize {
    match limit {
        0 => JOB_LIST_DEFAULT,
        n => n.min(JOB_LIST_MAX),
    }
}

impl JobStore {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = open_sqlite_wal(path)?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.migrate()?;
        tighten_private_file_permissions(path);
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS jobs (
                job_id TEXT PRIMARY KEY,
                upstream_request_id TEXT,
                status TEXT NOT NULL,
                mode TEXT NOT NULL,
                model TEXT NOT NULL,
                prompt TEXT,
                result_json TEXT,
                created_at TEXT NOT NULL,
                completed_at TEXT,
                error TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_jobs_created ON jobs(created_at DESC);
            CREATE TABLE IF NOT EXISTS spend_ledger (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                model TEXT NOT NULL,
                estimated_usd REAL NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_spend_created ON spend_ledger(created_at DESC);
            CREATE TABLE IF NOT EXISTS h3_gemini_prompt_cache (
                cache_key TEXT PRIMARY KEY,
                model_id TEXT NOT NULL,
                prompt_text TEXT NOT NULL,
                total_tokens INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    pub fn upsert_result(&self, result: &JobResult) -> Result<()> {
        let result_json = serde_json::to_string(result)?;
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        Self::upsert_on_conn(&conn, result, &result_json)?;
        debug!(job_id = %result.job_id, status = result.status.as_str(), "job upserted");
        Ok(())
    }

    fn upsert_on_conn(conn: &Connection, result: &JobResult, result_json: &str) -> Result<()> {
        conn.execute(
            r#"
            INSERT INTO jobs (job_id, upstream_request_id, status, mode, model, prompt, result_json, created_at, completed_at, error)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(job_id) DO UPDATE SET
                upstream_request_id = excluded.upstream_request_id,
                status = excluded.status,
                mode = excluded.mode,
                model = excluded.model,
                prompt = excluded.prompt,
                result_json = excluded.result_json,
                completed_at = excluded.completed_at,
                error = excluded.error
            WHERE NOT (
                jobs.status IN ('done', 'failed', 'expired', 'cancelled')
                AND (
                    excluded.status NOT IN ('done', 'failed', 'expired', 'cancelled')
                    OR jobs.status != excluded.status
                    OR (
                        jobs.status = 'done'
                        AND instr(jobs.result_json, '"ok":true') > 0
                        AND instr(excluded.result_json, '"ok":false') > 0
                    )
                )
            )
            "#,
            params![
                result.job_id.as_str(),
                result.upstream_request_id,
                result.status.as_str(),
                result.mode.as_str(),
                result.model,
                result.prompt,
                result_json,
                result.created_at.to_rfc3339(),
                result.completed_at.map(|t| t.to_rfc3339()),
                result.error,
            ],
        )?;
        Ok(())
    }

    fn sum_spend_since_on_conn(conn: &Connection, since: DateTime<Utc>) -> Result<f64> {
        let since_s = since.to_rfc3339();
        let mut stmt = conn.prepare(
            "SELECT result_json FROM jobs WHERE created_at >= ?1 AND status IN ('pending','running','done')",
        )?;
        let mut rows = stmt.query(params![since_s])?;
        let mut total = 0.0;
        while let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                if let Some(usd) = v.pointer("/usage/estimated_usd").and_then(|x| x.as_f64()) {
                    if usd.is_finite() && usd > 0.0 {
                        total += usd;
                    }
                }
            }
        }
        let aux_sum: f64 = conn.query_row(
            "SELECT COALESCE(SUM(estimated_usd), 0.0) FROM spend_ledger WHERE created_at >= ?1",
            params![since_s],
            |r| r.get(0),
        )?;
        if aux_sum.is_finite() && aux_sum > 0.0 {
            total += aux_sum;
        }
        Ok(total)
    }

    /// Atomically enforce `max_usd_per_job` + `max_usd_per_day` under `BEGIN IMMEDIATE`
    /// and insert the initial `Running` job row with `usage.estimated_usd` populated so
    /// concurrent in-flight requests across processes cannot race past the daily cap.
    pub fn reserve_spend_and_insert(
        &self,
        result: &mut JobResult,
        limits: &LimitsConfig,
        this_job_usd: f64,
    ) -> Result<()> {
        let prev_ticks = result.usage.as_ref().and_then(|u| u.upstream_ticks);
        result.usage = Some(UsageInfo {
            estimated_usd: Some(this_job_usd),
            upstream_ticks: prev_ticks,
        });
        let result_json = serde_json::to_string(result)?;
        let mut conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if this_job_usd > 0.0 {
            let spent_today = if limits.max_usd_per_day.is_some() {
                Self::sum_spend_since_on_conn(&tx, utc_day_start())?
            } else {
                0.0
            };
            limits.check(this_job_usd, spent_today)?;
        }
        Self::upsert_on_conn(&tx, result, &result_json)?;
        tx.commit()?;
        debug!(
            job_id = %result.job_id,
            est_usd = this_job_usd,
            "job spend reserved and inserted"
        );
        Ok(())
    }

    /// Atomically check spend limits and record an auxiliary paid call (e.g. Gemini Stage-2 HME
    /// semantic audio analysis or Video QA Tier-2 VLM judge) without polluting `/v1/jobs`.
    pub fn reserve_auxiliary_spend(
        &self,
        kind: &str,
        model: &str,
        this_usd: f64,
        limits: &LimitsConfig,
    ) -> Result<String> {
        let id = Ulid::new().to_string();
        let mut conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if this_usd > 0.0 {
            let spent_today = if limits.max_usd_per_day.is_some() {
                Self::sum_spend_since_on_conn(&tx, utc_day_start())?
            } else {
                0.0
            };
            limits.check(this_usd, spent_today)?;
            tx.execute(
                "INSERT INTO spend_ledger (id, kind, model, estimated_usd, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, kind, model, this_usd, Utc::now().to_rfc3339()],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Update an auxiliary spend entry with actual post-response usage (or delete if refunded on pre-bill failure).
    pub fn settle_auxiliary_spend(&self, id: &str, final_usd: Option<f64>) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        match final_usd {
            Some(usd) if usd.is_finite() && usd >= 0.0 => {
                conn.execute(
                    "UPDATE spend_ledger SET estimated_usd = ?1 WHERE id = ?2",
                    params![usd, id],
                )?;
            }
            _ => {
                conn.execute("DELETE FROM spend_ledger WHERE id = ?1", params![id])?;
            }
        }
        Ok(())
    }

    pub fn get_h3_prompt_cache(&self, cache_key: &str) -> Result<Option<(String, u64)>> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT prompt_text, total_tokens FROM h3_gemini_prompt_cache WHERE cache_key = ?1",
        )?;
        let mut rows = stmt.query(params![cache_key])?;
        if let Some(row) = rows.next()? {
            let text: String = row.get(0)?;
            let toks: i64 = row.get(1)?;
            Ok(Some((text, toks.max(0) as u64)))
        } else {
            Ok(None)
        }
    }

    pub fn put_h3_prompt_cache(
        &self,
        cache_key: &str,
        model_id: &str,
        prompt_text: &str,
        total_tokens: u64,
    ) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        conn.execute(
            r#"
            INSERT INTO h3_gemini_prompt_cache (cache_key, model_id, prompt_text, total_tokens, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(cache_key) DO UPDATE SET
                model_id = excluded.model_id,
                prompt_text = excluded.prompt_text,
                total_tokens = excluded.total_tokens,
                created_at = excluded.created_at
            "#,
            params![
                cache_key,
                model_id,
                prompt_text,
                total_tokens as i64,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn get(&self, job_id: &JobId) -> Result<Option<JobResult>> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let mut stmt = conn.prepare("SELECT result_json FROM jobs WHERE job_id = ?1")?;
        let mut rows = stmt.query(params![job_id.as_str()])?;
        if let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            let result: JobResult = serde_json::from_str(&json)?;
            Ok(Some(result))
        } else {
            Ok(None)
        }
    }

    pub fn list_recent(&self, limit: usize) -> Result<Vec<JobListItem>> {
        let limit = sanitize_job_list_limit(limit);
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        let mut stmt = conn.prepare(
            r#"
            SELECT job_id, status, mode, model, created_at, error, prompt, result_json
            FROM jobs
            ORDER BY created_at DESC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            // Gallery projection: prompt + asset count ride along so list
            // consumers (jobs rails, galleries) stop needing N+1 detail GETs.
            let result_json: Option<String> = row.get(7)?;
            let assets = result_json
                .as_deref()
                .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok())
                .and_then(|v| v.get("assets").and_then(|a| a.as_array().map(|a| a.len())))
                .unwrap_or(0);
            Ok(JobListItem {
                job_id: JobId(row.get(0)?),
                status: row.get(1)?,
                mode: row.get(2)?,
                model: row.get(3)?,
                created_at: row.get(4)?,
                error: row.get(5)?,
                prompt: row.get(6)?,
                assets,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Sum `usage.estimated_usd` for jobs created at/after `since` that look
    /// like committed spend (pending/running/done), plus auxiliary paid calls.
    pub fn estimated_spend_since(&self, since: DateTime<Utc>) -> Result<f64> {
        let conn = self.conn.lock().map_err(|e| Error::Db(e.to_string()))?;
        Self::sum_spend_since_on_conn(&conn, since)
    }
}

/// Helper used by providers: atomically reserve spend & insert `Running` row when a `JobStore`
/// is attached, or validate per-job cap and stamp `usage.estimated_usd` when `store` is `None`.
pub fn check_or_reserve_spend(
    store: Option<&JobStore>,
    limits: &LimitsConfig,
    job: &mut JobResult,
    this_job_usd: f64,
) -> Result<()> {
    if let Some(s) = store {
        s.reserve_spend_and_insert(job, limits, this_job_usd)
    } else {
        if this_job_usd > 0.0 {
            limits.check(this_job_usd, 0.0)?;
        }
        let prev_ticks = job.usage.as_ref().and_then(|u| u.upstream_ticks);
        job.usage = Some(UsageInfo {
            estimated_usd: Some(this_job_usd),
            upstream_ticks: prev_ticks,
        });
        Ok(())
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct JobListItem {
    pub job_id: JobId,
    pub status: String,
    pub mode: String,
    pub model: String,
    pub created_at: String,
    pub error: Option<String>,
    /// The job's prompt (None for imports) — additive; old clients ignore it.
    pub prompt: Option<String>,
    /// Media assets on the job (0 when unknown) — `?i=` addresses each.
    pub assets: usize,
}

/// Helper to stamp a running job skeleton.
pub fn pending_job(mode: JobMode, model: impl Into<String>, prompt: Option<String>) -> JobResult {
    JobResult {
        ok: true,
        job_id: JobId::new(),
        upstream_request_id: None,
        status: JobStatus::Pending,
        mode,
        model: model.into(),
        assets: vec![],
        usage: None,
        error: None,
        error_type: None,
        created_at: Utc::now(),
        completed_at: None,
        prompt,
    }
}

pub fn parse_rfc3339(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn job(id: &JobId, status: JobStatus) -> JobResult {
        let mut j = pending_job(JobMode::VideoGenerate, "grok-imagine-video", None);
        j.job_id = id.clone();
        j.status = status;
        j
    }

    #[test]
    fn terminal_job_not_clobbered_by_stale_running() {
        let dir = tempdir().unwrap();
        let store = JobStore::open(&dir.path().join("j.db")).unwrap();
        let id = JobId::new();
        store.upsert_result(&job(&id, JobStatus::Done)).unwrap();
        // a stale in-flight write for the same job lands late
        store.upsert_result(&job(&id, JobStatus::Running)).unwrap();
        assert_eq!(
            store.get(&id).unwrap().unwrap().status,
            JobStatus::Done,
            "a completed job must not be reset to running"
        );
    }

    #[test]
    fn running_still_advances_to_done() {
        let dir = tempdir().unwrap();
        let store = JobStore::open(&dir.path().join("j.db")).unwrap();
        let id = JobId::new();
        store.upsert_result(&job(&id, JobStatus::Running)).unwrap();
        store.upsert_result(&job(&id, JobStatus::Done)).unwrap();
        assert_eq!(store.get(&id).unwrap().unwrap().status, JobStatus::Done);
    }

    #[test]
    fn estimated_spend_sums_todays_committed_jobs() {
        let dir = tempdir().unwrap();
        let store = JobStore::open(&dir.path().join("j.db")).unwrap();
        let mut a = pending_job(JobMode::ImageGenerate, "grok-imagine-image", None);
        a.status = JobStatus::Done;
        a.usage = Some(crate::types::UsageInfo {
            estimated_usd: Some(0.04),
            upstream_ticks: None,
        });
        store.upsert_result(&a).unwrap();
        let mut b = pending_job(JobMode::VideoGenerate, "grok-imagine-video-1.5", None);
        b.status = JobStatus::Failed;
        b.usage = Some(crate::types::UsageInfo {
            estimated_usd: Some(9.99),
            upstream_ticks: None,
        });
        store.upsert_result(&b).unwrap();
        let since = Utc::now() - chrono::Duration::hours(1);
        let sum = store.estimated_spend_since(since).unwrap();
        assert!((sum - 0.04).abs() < 1e-9, "failed jobs must not count");
    }

    #[test]
    fn job_list_limit_is_capped() {
        assert_eq!(sanitize_job_list_limit(0), JOB_LIST_DEFAULT);
        assert_eq!(sanitize_job_list_limit(20), 20);
        assert_eq!(sanitize_job_list_limit(100), JOB_LIST_MAX);
        assert_eq!(sanitize_job_list_limit(10_000), JOB_LIST_MAX);
    }

    #[test]
    fn wal_mode_permissions_immutable_done_and_atomic_spend_reservation() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("j.db");
        let store = JobStore::open(&db_path).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&db_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "SQLite DB must be owner-only 0600");
        }

        // Late Failed must never clobber an already-succeeded Done row.
        let id = JobId::new();
        store.upsert_result(&job(&id, JobStatus::Done)).unwrap();
        let mut late_fail = job(&id, JobStatus::Failed);
        late_fail.ok = false;
        late_fail.error = Some("late race".into());
        store.upsert_result(&late_fail).unwrap();
        let persisted = store.get(&id).unwrap().unwrap();
        assert_eq!(persisted.status, JobStatus::Done);
        assert!(persisted.ok);

        // Atomic spend reservation counts in-flight Running jobs and auxiliary spend.
        let limits = LimitsConfig {
            max_usd_per_job: Some(0.50),
            max_usd_per_day: Some(0.75),
            ..LimitsConfig::default()
        };
        let mut j1 = pending_job(JobMode::VideoGenerate, "grok-imagine-video-1.5", None);
        j1.status = JobStatus::Running;
        store
            .reserve_spend_and_insert(&mut j1, &limits, 0.40)
            .unwrap();
        assert_eq!(j1.usage.as_ref().unwrap().estimated_usd, Some(0.40));

        let aux_id = store
            .reserve_auxiliary_spend("audio_semantic", "gemini-4-neon", 0.20, &limits)
            .unwrap();
        assert!(!aux_id.is_empty());

        let mut j2 = pending_job(JobMode::VideoGenerate, "grok-imagine-video-1.5", None);
        j2.status = JobStatus::Running;
        let err = store.reserve_spend_and_insert(&mut j2, &limits, 0.20);
        assert!(
            err.is_err(),
            "0.40 + 0.20 + 0.20 = 0.80 must trip 0.75 daily cap while j1 is Running"
        );
        assert!(
            store.get(&j2.job_id).unwrap().is_none(),
            "rejected job must not be inserted"
        );
    }
}
