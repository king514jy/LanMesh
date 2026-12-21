use serde::{Deserialize, Serialize};

/// Node capability information declaring what roles this peer supports
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeInfo {
    pub node_id: String,
    pub name: String,
    pub ip: String,
    #[serde(default)]
    pub candidate_ips: Vec<String>,
    pub port: u16,
    pub mac_address: String,
    pub version: String,
    pub os: String,
    pub capabilities: NodeCapabilities,
    pub last_seen_unix_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct NodeCapabilities {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_provider: Option<StorageCapability>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compute_worker: Option<ComputeCapability>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinator: Option<CoordinatorCapability>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lan_tools: Option<LanToolsCapability>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StorageCapability {
    pub enabled: bool,
    pub shares: Vec<String>,
    pub free_space_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct HardwareSpec {
    pub cpu_cores: usize,
    pub total_memory_mb: u64,
    pub available_memory_mb: u64,
    pub has_gpu: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vram_mb: Option<u64>,
    #[serde(default)]
    pub os_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComputeCapability {
    pub enabled: bool,
    pub device_type: String, // "cpu", "metal_gpu", "cuda_gpu", "directx_gpu", "npu"
    pub concurrency: u32,
    pub battery_saver: bool,
    pub supported_operators: Vec<String>, // ["pure_text_chunking", "ocr_light", "vlm_doc_parse", "llm_inference"]

    #[serde(default)]
    pub hardware: HardwareSpec,

    #[serde(default = "default_workload_status")]
    pub workload_status: String, // "idle_ready" | "busy_self" | "disabled"

    #[serde(default)]
    pub active_jobs: usize,

    #[serde(default)]
    pub installed_models: Vec<String>, // e.g. ["qwen2.5:7b", "minicpm-v"]
}

fn default_workload_status() -> String {
    "idle_ready".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CoordinatorCapability {
    pub enabled: bool,
    pub priority: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LanToolsCapability {
    pub clipboard_sync: bool,
    pub file_transfer: bool,
    pub kvm_input: bool,
}
