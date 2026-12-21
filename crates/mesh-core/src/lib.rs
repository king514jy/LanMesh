pub mod clipboard;
pub mod config;
pub mod db;
pub mod db_ai;
pub mod discovery;
pub mod hash;
pub mod net;
pub mod nickname;
pub mod notification;
pub mod thumbnail;
pub mod watcher;
pub mod streaming_archive;
pub mod music;
pub mod photo;
pub mod media;
pub mod db_storage;
pub mod storage_provider;
pub mod webdav;
pub mod baidu;
pub mod aliyun;
pub mod psd_helper;
pub mod plugin;
pub mod filter;
pub mod hardware_probe;
pub mod db_compute;
pub mod document;
pub mod db_kb;
pub mod jev_intent;
pub mod firewall;
pub mod kb_organizer;
pub mod window_helper;
pub mod kb_mcp;
pub mod kb_manifest;
pub mod ignore_engine;
pub mod media_visual;
pub mod face;
pub mod face_downloader;
pub mod tools_manager;
pub mod quick_index;

pub use kb_mcp::*;
pub use kb_manifest::*;
pub use ignore_engine::*;
pub use media_visual::*;
pub use face::*;
pub use face_downloader::*;
pub use tools_manager::*;
pub use quick_index::*;

pub use clipboard::*;
pub use config::*;
pub use db::*;
pub use discovery::*;
pub use hash::*;
pub use net::*;
pub use nickname::*;
pub use notification::*;
pub use thumbnail::*;
pub use watcher::*;
pub use streaming_archive::*;
pub use music::*;
pub use photo::*;
pub use db_storage::*;
pub use storage_provider::*;
pub use webdav::*;
pub use baidu::*;
pub use aliyun::*;
pub use psd_helper::*;
pub use plugin::*;
pub use filter::*;
pub use hardware_probe::*;
pub use document::*;
pub use db_kb::*;
pub use window_helper::*;
pub use jev_intent::*;
pub use firewall::*;
pub use kb_organizer::*;

/// 将当前后台工作线程的操作系统优先级设置为「低于常规 (Below Normal)」，保证前台与日常办公绝不卡顿
pub fn set_current_thread_priority_below_normal() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
