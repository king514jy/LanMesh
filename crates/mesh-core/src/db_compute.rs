use anyhow::{anyhow, Result};
use mesh_protocol::rest::OffloadedTaskDto;
use rusqlite::{params, Connection};
use serde_json::Value;
use tracing::info;

use crate::db::MeshDatabase;

impl MeshDatabase {
    /// 初始化分布式算力任务持久化表
    pub fn init_compute_tables(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS mesh_offloaded_tasks (
                task_id             TEXT PRIMARY KEY,
                file_hash           TEXT NOT NULL,
                task_type           TEXT NOT NULL,
                required_capability TEXT NOT NULL DEFAULT '[]',
                status              TEXT NOT NULL DEFAULT 'pending',
                claimant_node_id    TEXT,
                claimant_name       TEXT,
                claimed_at          INTEGER,
                lease_timeout       INTEGER,
                payload_json        TEXT NOT NULL,
                result_json         TEXT,
                created_at          INTEGER NOT NULL,
                updated_at          INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_mesh_tasks_status ON mesh_offloaded_tasks(status);
            "#,
        )?;
        Ok(())
    }

    /// 发布外溢任务到本地数据库（等待局域网对等节点抢单）
    pub fn publish_offloaded_task(
        conn: &Connection,
        task_id: Option<String>,
        file_hash: Option<String>,
        task_type: &str,
        required_capabilities: &[String],
        payload: &Value,
    ) -> Result<OffloadedTaskDto> {
        let tid = task_id.unwrap_or_else(|| format!("tsk-{}", uuid::Uuid::new_v4()));
        let fhash = file_hash.unwrap_or_else(|| "mock_hash_none".to_string());
        let req_caps_json = serde_json::to_string(required_capabilities).unwrap_or_else(|_| "[]".to_string());
        let payload_str = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
        let now = chrono::Utc::now().timestamp();

        conn.execute(
            r#"
            INSERT INTO mesh_offloaded_tasks 
            (task_id, file_hash, task_type, required_capability, status, payload_json, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, 'pending', ?5, ?6, ?6)
            ON CONFLICT(task_id) DO UPDATE SET
                file_hash = excluded.file_hash,
                task_type = excluded.task_type,
                required_capability = excluded.required_capability,
                status = 'pending',
                claimant_node_id = NULL,
                claimant_name = NULL,
                claimed_at = NULL,
                lease_timeout = NULL,
                payload_json = excluded.payload_json,
                updated_at = excluded.updated_at
            "#,
            params![tid, fhash, task_type, req_caps_json, payload_str, now],
        )?;

        info!("Published offloaded task [{}] type: '{}'", tid, task_type);

        Ok(OffloadedTaskDto {
            task_id: tid,
            file_hash: fhash,
            task_type: task_type.to_string(),
            required_capabilities: required_capabilities.to_vec(),
            status: "pending".to_string(),
            claimant_node_id: None,
            claimant_name: None,
            claimed_at: None,
            lease_timeout: None,
            payload: payload.clone(),
            result: None,
            created_at: now,
            updated_at: now,
        })
    }

    /// 查询待认领的外溢任务列表 (供局域网空闲节点拉取待办)
    pub fn list_unclaimed_tasks(conn: &Connection) -> Result<Vec<OffloadedTaskDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT task_id, file_hash, task_type, required_capability, status,
                   claimant_node_id, claimant_name, claimed_at, lease_timeout,
                   payload_json, result_json, created_at, updated_at
            FROM mesh_offloaded_tasks
            WHERE status = 'pending'
            ORDER BY created_at ASC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            let req_caps_str: String = row.get(3)?;
            let payload_str: String = row.get(9)?;
            let result_str: Option<String> = row.get(10)?;

            Ok(OffloadedTaskDto {
                task_id: row.get(0)?,
                file_hash: row.get(1)?,
                task_type: row.get(2)?,
                required_capabilities: serde_json::from_str(&req_caps_str).unwrap_or_default(),
                status: row.get(4)?,
                claimant_node_id: row.get(5)?,
                claimant_name: row.get(6)?,
                claimed_at: row.get(7)?,
                lease_timeout: row.get(8)?,
                payload: serde_json::from_str(&payload_str).unwrap_or(Value::Null),
                result: result_str.and_then(|s| serde_json::from_str(&s).ok()),
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 查询本机发布的所有任务 (含 pending, claimed, completed, failed)
    pub fn list_all_offloaded_tasks(conn: &Connection) -> Result<Vec<OffloadedTaskDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT task_id, file_hash, task_type, required_capability, status,
                   claimant_node_id, claimant_name, claimed_at, lease_timeout,
                   payload_json, result_json, created_at, updated_at
            FROM mesh_offloaded_tasks
            ORDER BY created_at DESC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            let req_caps_str: String = row.get(3)?;
            let payload_str: String = row.get(9)?;
            let result_str: Option<String> = row.get(10)?;

            Ok(OffloadedTaskDto {
                task_id: row.get(0)?,
                file_hash: row.get(1)?,
                task_type: row.get(2)?,
                required_capabilities: serde_json::from_str(&req_caps_str).unwrap_or_default(),
                status: row.get(4)?,
                claimant_node_id: row.get(5)?,
                claimant_name: row.get(6)?,
                claimed_at: row.get(7)?,
                lease_timeout: row.get(8)?,
                payload: serde_json::from_str(&payload_str).unwrap_or(Value::Null),
                result: result_str.and_then(|s| serde_json::from_str(&s).ok()),
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// 查询单个任务详情
    pub fn get_offloaded_task(conn: &Connection, task_id: &str) -> Result<Option<OffloadedTaskDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT task_id, file_hash, task_type, required_capability, status,
                   claimant_node_id, claimant_name, claimed_at, lease_timeout,
                   payload_json, result_json, created_at, updated_at
            FROM mesh_offloaded_tasks
            WHERE task_id = ?1
            "#,
        )?;

        let mut rows = stmt.query_map(params![task_id], |row| {
            let req_caps_str: String = row.get(3)?;
            let payload_str: String = row.get(9)?;
            let result_str: Option<String> = row.get(10)?;

            Ok(OffloadedTaskDto {
                task_id: row.get(0)?,
                file_hash: row.get(1)?,
                task_type: row.get(2)?,
                required_capabilities: serde_json::from_str(&req_caps_str).unwrap_or_default(),
                status: row.get(4)?,
                claimant_node_id: row.get(5)?,
                claimant_name: row.get(6)?,
                claimed_at: row.get(7)?,
                lease_timeout: row.get(8)?,
                payload: serde_json::from_str(&payload_str).unwrap_or(Value::Null),
                result: result_str.and_then(|s| serde_json::from_str(&s).ok()),
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })?;

        if let Some(r) = rows.next() {
            Ok(Some(r?))
        } else {
            Ok(None)
        }
    }

    /// 原子条件抢单 (Atomic CAS Claiming)
    /// 返回 Ok(Some(task)) 表示抢单成功；返回 Ok(None) 表示已被其他节点先一步认领
    pub fn atomic_claim_task(
        conn: &Connection,
        task_id: &str,
        claimant_id: &str,
        claimant_name: &str,
        lease_seconds: i64,
    ) -> Result<Option<OffloadedTaskDto>> {
        let now = chrono::Utc::now().timestamp();
        let lease_timeout = now + lease_seconds.max(1);

        // 利用 SQLite 单行原子更新条件锁，只有 status == 'pending' 时才能成功更新
        let rows_affected = conn.execute(
            r#"
            UPDATE mesh_offloaded_tasks
            SET status = 'claimed',
                claimant_node_id = ?1,
                claimant_name = ?2,
                claimed_at = ?3,
                lease_timeout = ?4,
                updated_at = ?3
            WHERE task_id = ?5 AND status = 'pending'
            "#,
            params![claimant_id, claimant_name, now, lease_timeout, task_id],
        )?;

        if rows_affected == 1 {
            info!("Node [{}] ({}) successfully claimed task [{}]", claimant_name, claimant_id, task_id);
            Self::get_offloaded_task(conn, task_id)
        } else {
            // 影响行数为 0，说明已经被其他节点抢先认领
            Ok(None)
        }
    }

    /// 心跳续约
    pub fn heartbeat_offloaded_task(
        conn: &Connection,
        task_id: &str,
        claimant_id: &str,
        extend_seconds: i64,
    ) -> Result<bool> {
        let now = chrono::Utc::now().timestamp();
        let new_lease = now + extend_seconds.max(1);

        let affected = conn.execute(
            r#"
            UPDATE mesh_offloaded_tasks
            SET lease_timeout = ?1, updated_at = ?2
            WHERE task_id = ?3 AND status = 'claimed' AND claimant_node_id = ?4
            "#,
            params![new_lease, now, task_id, claimant_id],
        )?;

        Ok(affected > 0)
    }

    /// 认领方提交任务计算结果
    pub fn submit_task_result(
        conn: &Connection,
        task_id: &str,
        claimant_id: &str,
        result: &Value,
    ) -> Result<bool> {
        let now = chrono::Utc::now().timestamp();
        let result_str = serde_json::to_string(result).unwrap_or_else(|_| "{}".to_string());

        let affected = conn.execute(
            r#"
            UPDATE mesh_offloaded_tasks
            SET status = 'completed', result_json = ?1, updated_at = ?2
            WHERE task_id = ?3 AND status = 'claimed' AND claimant_node_id = ?4
            "#,
            params![result_str, now, task_id, claimant_id],
        )?;

        if affected > 0 {
            info!("Task [{}] completed and result saved from claimant [{}]", task_id, claimant_id);
            Ok(true)
        } else {
            Err(anyhow!("Task not found or claimant mismatch"))
        }
    }

    /// 超时租约看门狗回滚 (Watchdog Rollback)
    /// 自动将超出租约时间、且未完成的任务回滚为 'pending'，重新放开认领
    pub fn watchdog_rollback_expired_tasks(conn: &Connection) -> Result<usize> {
        let now = chrono::Utc::now().timestamp();

        let affected = conn.execute(
            r#"
            UPDATE mesh_offloaded_tasks
            SET status = 'pending',
                claimant_node_id = NULL,
                claimant_name = NULL,
                claimed_at = NULL,
                lease_timeout = NULL,
                updated_at = ?1
            WHERE status = 'claimed' AND lease_timeout IS NOT NULL AND lease_timeout < ?1
            "#,
            params![now],
        )?;

        if affected > 0 {
            info!("Watchdog rolled back {} expired claimed tasks to 'pending'", affected);
        }

        Ok(affected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_distributed_tasks_cas_and_lifecycle() {
        let conn = Connection::open_in_memory().unwrap();
        MeshDatabase::init_compute_tables(&conn).unwrap();

        // 1. 发布任务
        let payload = json!({ "text": "hello distributed world" });
        let task = MeshDatabase::publish_offloaded_task(
            &conn,
            Some("tsk-test-01".to_string()),
            Some("mock_hash_01".to_string()),
            "mock_text_op",
            &["pure_text_chunking".to_string()],
            &payload,
        ).unwrap();
        assert_eq!(task.status, "pending");

        // 2. 待认领列表应包含该任务
        let unclaimed = MeshDatabase::list_unclaimed_tasks(&conn).unwrap();
        assert_eq!(unclaimed.len(), 1);
        assert_eq!(unclaimed[0].task_id, "tsk-test-01");

        // 3. 第一次抢单 (Node B 成功)
        let claim_b = MeshDatabase::atomic_claim_task(
            &conn,
            "tsk-test-01",
            "node_desktop_b",
            "Desktop-Node-B",
            60,
        ).unwrap();
        assert!(claim_b.is_some());
        let claimed_task = claim_b.unwrap();
        assert_eq!(claimed_task.status, "claimed");
        assert_eq!(claimed_task.claimant_node_id.as_deref(), Some("node_desktop_b"));

        // 4. 第二次并发抢单 (Node C 抢同一个任务，应失败返回 None)
        let claim_c = MeshDatabase::atomic_claim_task(
            &conn,
            "tsk-test-01",
            "node_laptop_c",
            "Laptop-Node-C",
            60,
        ).unwrap();
        assert!(claim_c.is_none(), "第二次抢已被认领的任务必须失败");

        // 此时待认领列表应为空
        let unclaimed_after = MeshDatabase::list_unclaimed_tasks(&conn).unwrap();
        assert_eq!(unclaimed_after.len(), 0);

        // 5. 提交计算成果
        let result_data = json!({ "reversed": "dlrow detubirtsid olleh" });
        let submit_ok = MeshDatabase::submit_task_result(
            &conn,
            "tsk-test-01",
            "node_desktop_b",
            &result_data,
        ).unwrap();
        assert!(submit_ok);

        let finished = MeshDatabase::get_offloaded_task(&conn, "tsk-test-01").unwrap().unwrap();
        assert_eq!(finished.status, "completed");
        assert_eq!(finished.result.unwrap()["reversed"], "dlrow detubirtsid olleh");

        // 6. 测试看门狗超时回滚
        let task2 = MeshDatabase::publish_offloaded_task(
            &conn,
            Some("tsk-test-02".to_string()),
            None,
            "mock_text_op",
            &[],
            &json!({ "foo": "bar" }),
        ).unwrap();
        // 认领且租约设定在过去 (已超时)
        conn.execute(
            "UPDATE mesh_offloaded_tasks SET status = 'claimed', claimant_node_id = 'node_dead', lease_timeout = 1000 WHERE task_id = 'tsk-test-02'",
            [],
        ).unwrap();

        // 触发看门狗
        let rolled_back = MeshDatabase::watchdog_rollback_expired_tasks(&conn).unwrap();
        assert_eq!(rolled_back, 1);

        // 验证 task2 回退为 pending 状态
        let task2_after = MeshDatabase::get_offloaded_task(&conn, "tsk-test-02").unwrap().unwrap();
        assert_eq!(task2_after.status, "pending");
        assert!(task2_after.claimant_node_id.is_none());
    }
}
