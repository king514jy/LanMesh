use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputeInput {
    pub file_hash: String,
    pub file_path: Option<String>,
    pub data_bytes: Option<Vec<u8>>,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputeOutput {
    pub success: bool,
    pub result: serde_json::Value,
    pub elapsed_ms: u64,
}

/// Abstract trait for modular compute operators (e.g. VLM captioning, OCR, face encoding)
pub trait ComputeOperator: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;

    fn execute<'a>(
        &'a self,
        input: ComputeInput,
    ) -> Pin<Box<dyn Future<Output = Result<ComputeOutput>> + Send + 'a>>;
}

#[derive(Default, Clone)]
pub struct OperatorRegistry {
    operators: Arc<HashMap<String, Arc<dyn ComputeOperator>>>,
}

impl OperatorRegistry {
    pub fn new() -> Self {
        Self {
            operators: Arc::new(HashMap::new()),
        }
    }

    pub fn register(&mut self, op: Arc<dyn ComputeOperator>) {
        if let Some(map) = Arc::get_mut(&mut self.operators) {
            map.insert(op.id().to_string(), op);
        } else {
            let mut map = (*self.operators).clone();
            map.insert(op.id().to_string(), op);
            self.operators = Arc::new(map);
        }
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn ComputeOperator>> {
        self.operators.get(id).cloned()
    }

    pub fn list_ids(&self) -> Vec<String> {
        self.operators.keys().cloned().collect()
    }
}
