use anyhow::Result;
use std::path::Path;
use tracing::{error, info};
use windows::core::implement;
use windows::Win32::Foundation::{BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK,
    DROPEFFECT_MOVE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};

#[implement(IDropSource)]
pub struct LanMeshDropSource;

impl IDropSource_Impl for LanMeshDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> windows::core::HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        // 关键：同时检测 OLE 键状态与物理硬件按键，杜绝任何瞬时误判
        let lbutton_down = (grfkeystate.0 & 0x0001) != 0
            || (unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x01) } as u16 & 0x8000) != 0;
        if !lbutton_down {
            return DRAGDROP_S_DROP;
        }
        windows::Win32::Foundation::S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> windows::core::HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

pub struct WindowsDragDrop;

impl WindowsDragDrop {
    /// 阻塞式向外部应用程序（微信、QQ、桌面、文件管理器等）启动 OLE 文件拖拽操作
    pub fn start_file_drag(file_path: &Path) -> Result<()> {
        info!("启动 OLE 文件拖拽到外部应用: {:?}", file_path);

        unsafe {
            let abs_path = std::fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
            let path_str = abs_path.to_string_lossy().to_string();
            // 去除 Windows UNC 前缀 "\\?\" 并规范为反斜杠，确保微信、QQ 等第三方软件识别
            let clean_path = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str).replace('/', "\\");
            let path_w: Vec<u16> = clean_path.encode_utf16().chain(std::iter::once(0)).collect();

            // 1. 使用 Windows Shell API 从路径生成原生的 IShellItem
            let shell_item: IShellItem = match SHCreateItemFromParsingName(
                windows::core::PCWSTR(path_w.as_ptr()),
                None,
            ) {
                Ok(item) => item,
                Err(e) => {
                    error!("创建 ShellItem 失败: {:?}", e);
                    return Err(anyhow::anyhow!("创建 ShellItem 失败: {:?}", e));
                }
            };

            // 2. 从 ShellItem 绑定获取原生且完备的 IDataObject（自带 CF_HDROP 数据源）
            let data_object: IDataObject = match shell_item.BindToHandler(None, &BHID_DataObject) {
                Ok(obj) => obj,
                Err(e) => {
                    error!("绑定 IDataObject 失败: {:?}", e);
                    return Err(anyhow::anyhow!("绑定 IDataObject 失败: {:?}", e));
                }
            };

            // 3. 构建 DropSource
            let drop_source: IDropSource = LanMeshDropSource.into();

            // 4. 调用系统级 DoDragDrop（微信、QQ 窗口捕获到后会显示加号并接收发送）
            let mut final_effect = DROPEFFECT(0);
            let ok_effects = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;

            info!("开始进入 DoDragDrop 模态拖拽循环...");
            let hr = DoDragDrop(&data_object, &drop_source, ok_effects, &mut final_effect);
            info!("OLE 拖放操作结束: hr={:?}, effect={:?}", hr, final_effect);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};

    #[test]
    fn test_create_shell_item_and_data_object() {
        let temp = std::env::temp_dir().join("lanmesh_test_drag.txt");
        let _ = std::fs::write(&temp, "test");
        unsafe {
            let _ = OleInitialize(None);
            let abs_path = std::fs::canonicalize(&temp).unwrap();
            let path_str = abs_path.to_string_lossy().to_string();
            let clean_path = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str);
            let path_w: Vec<u16> = clean_path.encode_utf16().chain(std::iter::once(0)).collect();

            let shell_item: Result<IShellItem, _> = SHCreateItemFromParsingName(
                windows::core::PCWSTR(path_w.as_ptr()),
                None,
            );
            assert!(shell_item.is_ok(), "SHCreateItemFromParsingName failed: {:?}", shell_item.err());
            let shell_item = shell_item.unwrap();
            let data_obj: Result<IDataObject, _> = shell_item.BindToHandler(None, &BHID_DataObject);
            println!("BindToHandler result: {:?}", data_obj.is_ok());
            assert!(data_obj.is_ok(), "BindToHandler failed: {:?}", data_obj.err());
            OleUninitialize();
        }
        let _ = std::fs::remove_file(temp);
    }
}
