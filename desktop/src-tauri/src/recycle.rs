use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use windows::{
    core::{implement, HRESULT, HSTRING},
    Win32::{
        Foundation::E_ABORT,
        Storage::FileSystem::GetVolumeNameForVolumeMountPointW,
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

pub fn available(path: &Path) -> Result<u64, String> {
    let root = path.ancestors().last().ok_or("无法识别盘符")?;
    let root = HSTRING::from(root.as_os_str());
    let mut volume = [0u16; 128];
    unsafe { GetVolumeNameForVolumeMountPointW(&root, &mut volume) }
        .map_err(|_| "无法识别本地卷")?;
    let name = String::from_utf16_lossy(&volume);
    let guid = name
        .get(name.find('{').ok_or("卷无效")?..=name.find('}').ok_or("卷无效")?)
        .ok_or("卷无效")?;
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{guid}"
        ))
        .map_err(|_| "未找到回收站配额")?;
    let enabled: u32 = key
        .get_value("NukeOnDelete")
        .map_err(|_| "无法核实回收站设置")?;
    if enabled != 0 {
        return Err("该盘未启用回收站".into());
    }
    let mb: u32 = key
        .get_value("MaxCapacity")
        .map_err(|_| "无法读取回收站容量")?;
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    unsafe { SHQueryRecycleBinW(&root, &mut info) }.map_err(|_| "无法查询回收站使用量")?;
    let used = u64::try_from(info.i64Size).map_err(|_| "回收站使用量无效")?;
    Ok((u64::from(mb) * 1024 * 1024).saturating_sub(used))
}

#[implement(IFileOperationProgressSink)]
struct RecycleOnly(Arc<AtomicBool>);

#[allow(non_snake_case, unused_variables)]
impl IFileOperationProgressSink_Impl for RecycleOnly_Impl {
    fn PreDeleteItem(&self, flags: u32, _item: Option<&IShellItem>) -> windows_core::Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _flags: u32,
        _item: Option<&IShellItem>,
        hr: HRESULT,
        new: Option<&IShellItem>,
    ) -> windows_core::Result<()> {
        hr.ok()?;
        self.0.store(new.is_some(), Ordering::Release);
        Ok(())
    }
    fn StartOperations(&self) -> windows_core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, hrresult: windows_core::HRESULT) -> windows_core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(
        &self,
        dwflags: u32,
        psiitem: Option<&IShellItem>,
        psznewname: &windows_core::PCWSTR,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        dwflags: u32,
        psiitem: Option<&IShellItem>,
        psznewname: &windows_core::PCWSTR,
        hrrename: windows_core::HRESULT,
        psinewlycreated: Option<&IShellItem>,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        dwflags: u32,
        psiitem: Option<&IShellItem>,
        psidestinationfolder: Option<&IShellItem>,
        psznewname: &windows_core::PCWSTR,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        dwflags: u32,
        psiitem: Option<&IShellItem>,
        psidestinationfolder: Option<&IShellItem>,
        psznewname: &windows_core::PCWSTR,
        hrmove: windows_core::HRESULT,
        psinewlycreated: Option<&IShellItem>,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        dwflags: u32,
        psiitem: Option<&IShellItem>,
        psidestinationfolder: Option<&IShellItem>,
        psznewname: &windows_core::PCWSTR,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        dwflags: u32,
        psiitem: Option<&IShellItem>,
        psidestinationfolder: Option<&IShellItem>,
        psznewname: &windows_core::PCWSTR,
        hrcopy: windows_core::HRESULT,
        psinewlycreated: Option<&IShellItem>,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn PreNewItem(
        &self,
        dwflags: u32,
        psidestinationfolder: Option<&IShellItem>,
        psznewname: &windows_core::PCWSTR,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        dwflags: u32,
        psidestinationfolder: Option<&IShellItem>,
        psznewname: &windows_core::PCWSTR,
        psztemplatename: &windows_core::PCWSTR,
        dwfileattributes: u32,
        hrnew: windows_core::HRESULT,
        psinewitem: Option<&IShellItem>,
    ) -> windows_core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, iworktotal: u32, iworksofar: u32) -> windows_core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows_core::Result<()> {
        Ok(())
    }
}

// Keep COM initialization and the shell operation on a dedicated STA.
pub fn send(path: &Path) -> Result<(), String> {
    let path = path.to_owned();
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let result = send_sta(&path);
        CoUninitialize();
        result.map_err(|e| format!("系统未确认回收，已停止：{e}"))
    })
    .join()
    .map_err(|_| "回收线程异常")?
}
unsafe fn send_sta(path: &Path) -> windows_core::Result<()> {
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
    op.SetOperationFlags(
        FOFX_RECYCLEONDELETE
            | FOF_ALLOWUNDO
            | FOF_WANTNUKEWARNING
            | FOF_NOERRORUI
            | FOFX_EARLYFAILURE
            | FOF_SILENT,
    )?;
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
    let ok = Arc::new(AtomicBool::new(false));
    let sink: IFileOperationProgressSink = RecycleOnly(ok.clone()).into();
    op.DeleteItem(&item, &sink)?;
    op.PerformOperations()?;
    if op.GetAnyOperationsAborted()?.as_bool()
        || !ok.load(Ordering::Acquire)
        || path.try_exists().unwrap_or(true)
    {
        return Err(E_ABORT.into());
    }
    Ok(())
}

pub fn confirm(paths: &str) -> bool {
    let body = HSTRING::from(format!(
        "以下开发目录及全部内容将永久删除，无法从回收站恢复。\n\n{paths}\n\n确定永久删除？"
    ));
    unsafe {
        MessageBoxW(
            None,
            &body,
            &HSTRING::from("灵动岛 · 最终确认"),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
        ) == IDYES
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn veto_non_recycled_operations() {
        let sink: IFileOperationProgressSink = RecycleOnly(Arc::new(AtomicBool::new(false))).into();
        unsafe {
            assert!(sink.PreDeleteItem(0, None).is_err());
            assert!(sink.PreDeleteItem(128, None).is_ok());
        }
    }
    #[test]
    #[ignore = "only recycles a newly created disposable fixture"]
    fn recycle_fixture() {
        let root =
            std::env::temp_dir().join(format!("island-recycle-test-{}", crate::state::now_ms()));
        std::fs::create_dir(&root).unwrap();
        for n in 0..1000 {
            std::fs::write(root.join(n.to_string()), b"fixture").unwrap();
        }
        assert!(available(&root).unwrap() > 4096000);
        let start = std::time::Instant::now();
        send(&root).unwrap();
        println!("1000 files: {:?}, {:?}", start.elapsed(), root);
    }
}
