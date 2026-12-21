use anyhow::Result;
use mesh_protocol::rest::{AiProviderConfig, AiSlotBinding};
use rusqlite::{params, Connection};

use crate::db::MeshDatabase;

fn parse_tags(tags_str: Option<String>) -> Vec<String> {
    tags_str
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
}

impl MeshDatabase {
    /// Initialize AI provider and slot binding database tables
    pub fn init_ai_tables(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS ai_providers (
                id             TEXT PRIMARY KEY,
                name           TEXT NOT NULL,
                driver_type    TEXT NOT NULL,
                base_url       TEXT,
                api_key        TEXT,
                enabled        INTEGER NOT NULL DEFAULT 1,
                custom_headers TEXT,
                timeout_ms     INTEGER NOT NULL DEFAULT 30000,
                tags           TEXT,
                created_at     INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ai_slot_bindings (
                slot_id              TEXT PRIMARY KEY,
                provider_id          TEXT NOT NULL,
                model_name           TEXT NOT NULL,
                system_prompt        TEXT,
                temperature          REAL NOT NULL DEFAULT 0.3,
                fallback_provider_id TEXT,
                updated_at           INTEGER NOT NULL
            );
            "#,
        )?;

        // Ensure tags column exists for existing databases
        let _ = conn.execute("ALTER TABLE ai_providers ADD COLUMN tags TEXT", []);

        // Default providers initialization
        let provider_count: i64 = conn.query_row("SELECT COUNT(*) FROM ai_providers", [], |r| r.get(0)).unwrap_or(0);
        if provider_count == 0 {
            let now = chrono::Utc::now().timestamp_millis();
            let _ = conn.execute(
                r#"
                INSERT INTO ai_providers (id, name, driver_type, base_url, api_key, enabled, timeout_ms, tags, created_at)
                VALUES 
                ('provider_embedded_onnx', '内置离线引擎 (ONNX)', 'embedded_onnx', NULL, NULL, 1, 30000, '["文本"]', ?1),
                ('provider_ollama_local', '本地 Ollama 服务', 'ollama', 'http://127.0.0.1:11434', NULL, 1, 60000, '["文本", "视觉"]', ?1)
                "#,
                params![now],
            );
        }

        // 清理历史版本可能残留的硬编码假数据（空的就是空的，不预置任何虚假绑定）
        let _ = conn.execute(
            "UPDATE ai_slot_bindings SET model_name = '' WHERE model_name IN ('qwen2.5:7b', 'qwen2.5-vl')",
            [],
        );

        Ok(())
    }

    /// List all configured AI providers ordered by creation time
    pub fn list_ai_providers(conn: &Connection) -> Result<Vec<AiProviderConfig>> {
        let mut stmt = conn.prepare(
            "SELECT id, name, driver_type, base_url, api_key, enabled, custom_headers, timeout_ms, tags, created_at FROM ai_providers ORDER BY created_at ASC"
        )?;
        let rows = stmt.query_map([], |row| {
            let tags_raw: Option<String> = row.get(8)?;
            Ok(AiProviderConfig {
                id: row.get(0)?,
                name: row.get(1)?,
                driver_type: row.get(2)?,
                base_url: row.get(3)?,
                api_key: row.get(4)?,
                enabled: row.get::<_, i64>(5)? != 0,
                custom_headers: row.get(6)?,
                timeout_ms: row.get::<_, i64>(7)? as u64,
                tags: parse_tags(tags_raw),
                created_at: row.get(9)?,
            })
        })?;
        let mut list = Vec::new();
        for item in rows.flatten() {
            list.push(item);
        }
        Ok(list)
    }

    /// Get a single AI provider by its unique ID
    pub fn get_ai_provider(conn: &Connection, id: &str) -> Result<Option<AiProviderConfig>> {
        let mut stmt = conn.prepare(
            "SELECT id, name, driver_type, base_url, api_key, enabled, custom_headers, timeout_ms, tags, created_at FROM ai_providers WHERE id = ?1"
        )?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let tags_raw: Option<String> = row.get(8)?;
            Ok(Some(AiProviderConfig {
                id: row.get(0)?,
                name: row.get(1)?,
                driver_type: row.get(2)?,
                base_url: row.get(3)?,
                api_key: row.get(4)?,
                enabled: row.get::<_, i64>(5)? != 0,
                custom_headers: row.get(6)?,
                timeout_ms: row.get::<_, i64>(7)? as u64,
                tags: parse_tags(tags_raw),
                created_at: row.get(9)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// Insert or update an AI provider configuration
    pub fn save_ai_provider(conn: &Connection, config: &AiProviderConfig) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        let created_at = if config.created_at > 0 { config.created_at } else { now };
        let tags_json = serde_json::to_string(&config.tags).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            r#"
            INSERT INTO ai_providers (id, name, driver_type, base_url, api_key, enabled, custom_headers, timeout_ms, tags, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                driver_type = excluded.driver_type,
                base_url = excluded.base_url,
                api_key = excluded.api_key,
                enabled = excluded.enabled,
                custom_headers = excluded.custom_headers,
                timeout_ms = excluded.timeout_ms,
                tags = excluded.tags
            "#,
            params![
                config.id,
                config.name,
                config.driver_type,
                config.base_url,
                config.api_key,
                if config.enabled { 1 } else { 0 },
                config.custom_headers,
                config.timeout_ms as i64,
                tags_json,
                created_at,
            ],
        )?;
        Ok(())
    }

    /// Delete an AI provider by ID (built-in providers cannot be deleted)
    pub fn delete_ai_provider(conn: &Connection, id: &str) -> Result<bool> {
        if id == "provider_embedded_onnx" {
            anyhow::bail!("Cannot delete built-in embedded ONNX provider");
        }
        let affected = conn.execute("DELETE FROM ai_providers WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    /// List all configured feature slot bindings
    pub fn list_ai_slot_bindings(conn: &Connection) -> Result<Vec<AiSlotBinding>> {
        let mut stmt = conn.prepare(
            "SELECT slot_id, provider_id, model_name, system_prompt, temperature, fallback_provider_id, updated_at FROM ai_slot_bindings ORDER BY slot_id ASC"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(AiSlotBinding {
                slot_id: row.get(0)?,
                provider_id: row.get(1)?,
                model_name: row.get(2)?,
                system_prompt: row.get(3)?,
                temperature: row.get::<_, f64>(4)? as f32,
                fallback_provider_id: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;
        let mut list = Vec::new();
        for item in rows.flatten() {
            list.push(item);
        }
        Ok(list)
    }

    /// Get a single slot binding by slot_id (e.g. "translation")
    pub fn get_ai_slot_binding(conn: &Connection, slot_id: &str) -> Result<Option<AiSlotBinding>> {
        let mut stmt = conn.prepare(
            "SELECT slot_id, provider_id, model_name, system_prompt, temperature, fallback_provider_id, updated_at FROM ai_slot_bindings WHERE slot_id = ?1"
        )?;
        let mut rows = stmt.query(params![slot_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(AiSlotBinding {
                slot_id: row.get(0)?,
                provider_id: row.get(1)?,
                model_name: row.get(2)?,
                system_prompt: row.get(3)?,
                temperature: row.get::<_, f64>(4)? as f32,
                fallback_provider_id: row.get(5)?,
                updated_at: row.get(6)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// Save or update a feature slot binding
    pub fn save_ai_slot_binding(conn: &Connection, binding: &AiSlotBinding) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO ai_slot_bindings (slot_id, provider_id, model_name, system_prompt, temperature, fallback_provider_id, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ON CONFLICT(slot_id) DO UPDATE SET
                provider_id = excluded.provider_id,
                model_name = excluded.model_name,
                system_prompt = excluded.system_prompt,
                temperature = excluded.temperature,
                fallback_provider_id = excluded.fallback_provider_id,
                updated_at = excluded.updated_at
            "#,
            params![
                binding.slot_id,
                binding.provider_id,
                binding.model_name,
                binding.system_prompt,
                binding.temperature as f64,
                binding.fallback_provider_id,
                now,
            ],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ai_database_operations() {
        let conn = MeshDatabase::open_in_memory().unwrap();
        
        // 1. Check default initialization
        let providers = MeshDatabase::list_ai_providers(&conn).unwrap();
        assert_eq!(providers.len(), 2);
        assert_eq!(providers[0].id, "provider_embedded_onnx");
        assert_eq!(providers[0].tags, vec!["文本"]);
        assert_eq!(providers[1].id, "provider_ollama_local");
        assert_eq!(providers[1].tags, vec!["文本", "视觉"]);

        let slots = MeshDatabase::list_ai_slot_bindings(&conn).unwrap();
        assert_eq!(slots.len(), 0); // 默认不预置废数据，初始为空

        // 2. Add / Update custom provider
        let custom = AiProviderConfig {
            id: "provider_custom_llm".to_string(),
            name: "My Local LLM".to_string(),
            driver_type: "openai_compatible".to_string(),
            base_url: Some("http://127.0.0.1:8000/v1".to_string()),
            api_key: Some("sk-test".to_string()),
            enabled: true,
            custom_headers: None,
            timeout_ms: 15000,
            tags: vec!["文本".to_string(), "视觉".to_string()],
            created_at: 0,
        };
        MeshDatabase::save_ai_provider(&conn, &custom).unwrap();
        let fetched = MeshDatabase::get_ai_provider(&conn, "provider_custom_llm").unwrap().unwrap();
        assert_eq!(fetched.name, "My Local LLM");
        assert_eq!(fetched.tags, vec!["文本", "视觉"]);

        // 3. Save and query slot binding
        let new_slot = AiSlotBinding {
            slot_id: "translation".to_string(),
            provider_id: "provider_custom_llm".to_string(),
            model_name: "llama3:8b".to_string(),
            system_prompt: Some("Translate".to_string()),
            temperature: 0.3,
            fallback_provider_id: None,
            updated_at: 0,
        };
        MeshDatabase::save_ai_slot_binding(&conn, &new_slot).unwrap();
        let updated_slot = MeshDatabase::get_ai_slot_binding(&conn, "translation").unwrap().unwrap();
        assert_eq!(updated_slot.model_name, "llama3:8b");

        // 4. Delete custom provider
        let deleted = MeshDatabase::delete_ai_provider(&conn, "provider_custom_llm").unwrap();
        assert!(deleted);
        assert!(MeshDatabase::get_ai_provider(&conn, "provider_custom_llm").unwrap().is_none());

        // 5. Cannot delete embedded onnx
        assert!(MeshDatabase::delete_ai_provider(&conn, "provider_embedded_onnx").is_err());
    }
}
