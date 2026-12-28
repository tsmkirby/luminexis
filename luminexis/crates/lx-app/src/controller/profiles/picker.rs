use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR,
            FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
        },
    },
    core::HSTRING,
};

pub(super) fn pick(folder: bool, owner: isize) -> Result<Vec<PathBuf>, String> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    let title = if folder {
        "Select a folder containing profiles"
    } else {
        "Select profile files"
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let _apartment = Apartment;
        let result = (|| -> windows::core::Result<Vec<PathBuf>> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let mut flags = FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST | FOS_ALLOWMULTISELECT;
            if folder {
                flags |= FOS_PICKFOLDERS;
            } else {
                flags |= FOS_FILEMUSTEXIST;
            }
            dialog.SetOptions(flags)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            let owner = (owner != 0).then_some(HWND(owner as *mut _));
            if let Err(error) = dialog.Show(owner) {
                if error.code().0 as u32 == 0x800704c7 {
                    return Ok(Vec::new());
                }
                return Err(error);
            }
            let results = dialog.GetResults()?;
            let mut paths = Vec::new();
            for index in 0..results.GetCount()? {
                let item = results.GetItemAt(index)?;
                let value = item.GetDisplayName(SIGDN_FILESYSPATH)?;
                paths.push(PathBuf::from(OsString::from_wide(value.as_wide())));
                CoTaskMemFree(Some(value.0.cast()));
            }
            Ok(paths)
        })();
        result.map_err(|e| e.to_string())
    }
}