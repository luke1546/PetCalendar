//! Windows' dialogs for choosing files and folders, and opening web pages.
use crate::text::wide;
use std::path::PathBuf;
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub type Kinds<'a> = &'a [(&'a str, &'a str)];

fn choose(dialog: &IFileDialog, kinds: Kinds, options: FILEOPENDIALOGOPTIONS) -> Option<PathBuf> {
    let names: Vec<(HSTRING, HSTRING)> = kinds.iter().map(|k| (k.0.into(), k.1.into())).collect();
    let specs: Vec<COMDLG_FILTERSPEC> =
        names.iter().map(|k| COMDLG_FILTERSPEC { pszName: PCWSTR(k.0.as_ptr()), pszSpec: PCWSTR(k.1.as_ptr()) }).collect();
    unsafe {
        if !specs.is_empty() {
            dialog.SetFileTypes(&specs).ok()?;
        }
        dialog.SetOptions(dialog.GetOptions().ok()? | options | FOS_FORCEFILESYSTEM).ok()?;
        dialog.Show(Some(crate::host::window())).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text.map(PathBuf::from)
    }
}

pub fn open(kinds: Kinds) -> Option<PathBuf> {
    let dialog: IFileOpenDialog = unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.ok()?;
    choose(&dialog.cast().ok()?, kinds, FOS_FILEMUSTEXIST)
}

pub fn save(name: &str, extension: &str, kinds: Kinds) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetFileName(&HSTRING::from(name)).ok()?;
        dialog.SetDefaultExtension(&HSTRING::from(extension)).ok()?;
        choose(&dialog.cast().ok()?, kinds, FOS_OVERWRITEPROMPT)
    }
}

pub fn folder(title: &str) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetTitle(&HSTRING::from(title)).ok()?;
        choose(&dialog.cast().ok()?, &[], FOS_PICKFOLDERS)
    }
}

/// Opens an address in the browser. False when Windows could not.
pub fn browse(address: &str) -> bool {
    let address = wide(address);
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(address.as_ptr()), None, None, SW_SHOWNORMAL) }.0 as usize > 32
}
