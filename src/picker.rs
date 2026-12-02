//! Native "choose a folder" dialog, without a dependency:
//! - Windows: the Explorer dialog (`IFileOpenDialog` in folder mode), called
//!   through COM by hand;
//! - elsewhere: `zenity` or `kdialog` when installed.
//!
//! Blocking: run it off the UI thread. `Ok(None)`: the user cancelled.

use std::path::{Path, PathBuf};

use crate::i18n;

/// Asks for a folder, starting in `start` when given.
pub fn pick_folder(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        win::pick_folder(title, start)
    }
    #[cfg(not(windows))]
    {
        external(title, start)
    }
}

/// Linux and others: the desktop's own dialog through its command-line tool.
// Compiled on Windows too (unused there), so that a Windows build checks it.
#[cfg_attr(windows, allow(dead_code))]
fn external(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let start = start.map(|p| p.to_string_lossy().into_owned());
    let tools: [(&str, Vec<String>); 2] = [
        ("zenity", {
            let mut a = vec![
                "--file-selection".to_string(),
                "--directory".to_string(),
                format!("--title={title}"),
            ];
            if let Some(s) = &start {
                a.push(format!("--filename={s}/"));
            }
            a
        }),
        ("kdialog", {
            let mut a = vec!["--getexistingdirectory".to_string()];
            a.push(start.clone().unwrap_or_else(|| ".".to_string()));
            a.push("--title".to_string());
            a.push(title.to_string());
            a
        }),
    ];
    let mut failure = None;
    for (program, args) in tools {
        match std::process::Command::new(program).args(&args).output() {
            Ok(out) if out.status.success() => {
                let chosen = String::from_utf8_lossy(&out.stdout)
                    .trim_end_matches(['\n', '\r'])
                    .to_string();
                return Ok((!chosen.is_empty()).then(|| PathBuf::from(chosen)));
            }
            // Both tools exit with 1 on "Cancel"; anything else is a failure
            // (no display…): the next tool may work.
            Ok(out) if out.status.code() == Some(1) => return Ok(None),
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                failure = Some(format!("{program} : {}", err.trim()));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => failure = Some(format!("{program} : {e}")),
        }
    }
    Err(failure.unwrap_or_else(|| {
        i18n::tr(
            "no folder picker found (zenity or kdialog): paste the repository path",
            "aucun sélecteur de dossier (zenity ou kdialog) : collez le chemin du dépôt",
        )
        .to_string()
    }))
}

#[cfg(windows)]
mod win {
    //! `IFileOpenDialog` by hand: the few COM calls needed, through the
    //! vtables (method order of `ShObjIdl_core.h`).

    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use crate::i18n;
    use std::ptr::null_mut;

    type Hresult = i32;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    const CLSID_FILE_OPEN_DIALOG: Guid = Guid(
        0xDC1C_5A9C,
        0xE88A,
        0x4DDE,
        [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
    );
    const IID_IFILE_OPEN_DIALOG: Guid = Guid(
        0xD57C_7288,
        0xD4AD,
        0x4768,
        [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60],
    );
    const IID_ISHELL_ITEM: Guid = Guid(
        0x4382_6D1E,
        0xE718,
        0x42EE,
        [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE],
    );
    const CLSCTX_INPROC_SERVER: u32 = 0x1;
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const FOS_PICKFOLDERS: u32 = 0x20;
    const FOS_FORCEFILESYSTEM: u32 = 0x40;
    const FOS_PATHMUSTEXIST: u32 = 0x800;
    const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
    /// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`: the user closed the dialog.
    const ERROR_CANCELLED: Hresult = 0x8007_04C7_u32.cast_signed();

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> Hresult;
        fn CoUninitialize();
        fn CoCreateInstance(
            clsid: *const Guid,
            outer: *mut c_void,
            context: u32,
            iid: *const Guid,
            out: *mut *mut c_void,
        ) -> Hresult;
        fn CoTaskMemFree(p: *mut c_void);
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(window: *mut c_void, process: *mut u32) -> u32;
    }

    /// Oxtree's window when it is in front (the click that asked for the
    /// dialog was just made in it): the dialog is then modal to it, on top
    /// and centred. Never another program's window.
    fn owner() -> *mut c_void {
        // SAFETY: plain queries; the handle is only used if it is ours.
        unsafe {
            let window = GetForegroundWindow();
            let mut process = 0;
            if window.is_null() || GetWindowThreadProcessId(window, &mut process) == 0 {
                return null_mut();
            }
            if process == std::process::id() {
                window
            } else {
                null_mut()
            }
        }
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHCreateItemFromParsingName(
            path: *const u16,
            bind: *mut c_void,
            iid: *const Guid,
            out: *mut *mut c_void,
        ) -> Hresult;
    }

    type Release = unsafe extern "system" fn(*mut c_void) -> u32;

    #[repr(C)]
    struct UnknownVtbl {
        query_interface: usize,
        add_ref: usize,
        release: Release,
    }

    /// `IFileOpenDialog` up to `GetResult` (unused slots: `usize`).
    #[repr(C)]
    struct DialogVtbl {
        query_interface: usize,
        add_ref: usize,
        release: Release,
        show: unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hresult,
        set_file_types: usize,
        set_file_type_index: usize,
        get_file_type_index: usize,
        advise: usize,
        unadvise: usize,
        set_options: unsafe extern "system" fn(*mut c_void, u32) -> Hresult,
        get_options: unsafe extern "system" fn(*mut c_void, *mut u32) -> Hresult,
        set_default_folder: usize,
        set_folder: unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hresult,
        get_folder: usize,
        get_current_selection: usize,
        set_file_name: usize,
        get_file_name: usize,
        set_title: unsafe extern "system" fn(*mut c_void, *const u16) -> Hresult,
        set_ok_button_label: usize,
        set_file_name_label: usize,
        get_result: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult,
    }

    /// `IShellItem` up to `GetDisplayName`.
    #[repr(C)]
    struct ItemVtbl {
        query_interface: usize,
        add_ref: usize,
        release: Release,
        bind_to_handler: usize,
        get_parent: usize,
        get_display_name: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> Hresult,
    }

    /// A COM interface pointer, released when dropped.
    struct Com<V: 'static>(*mut c_void, std::marker::PhantomData<&'static V>);

    impl<V> Com<V> {
        /// # Safety
        /// `ptr` is a live interface whose vtable starts like `V`.
        unsafe fn new(ptr: *mut c_void) -> Option<Self> {
            (!ptr.is_null()).then_some(Com(ptr, std::marker::PhantomData))
        }

        fn vtbl(&self) -> &V {
            // SAFETY: a COM object starts with its vtable pointer (see `new`).
            unsafe { &**self.0.cast::<*const V>() }
        }
    }

    impl<V> Drop for Com<V> {
        fn drop(&mut self) {
            // SAFETY: every COM vtable starts with IUnknown's three methods.
            unsafe {
                let unknown = &**self.0.cast::<*const UnknownVtbl>();
                (unknown.release)(self.0);
            }
        }
    }

    fn check(hr: Hresult, what: &str) -> Result<(), String> {
        if hr >= 0 {
            Ok(())
        } else {
            Err(format!(
                "{}: {what} (0x{:08X})",
                crate::i18n::tr("folder picker", "sélecteur de dossier"),
                hr.cast_unsigned()
            ))
        }
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }

    pub fn pick_folder(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
        // SAFETY: fresh background thread; balanced by CoUninitialize below.
        let init = unsafe {
            CoInitializeEx(
                null_mut(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
        };
        check(init, "CoInitializeEx")?;
        let result = show(title, start);
        // SAFETY: CoInitializeEx succeeded on this thread.
        unsafe { CoUninitialize() };
        result
    }

    fn show(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
        let mut raw = null_mut();
        // SAFETY: valid GUIDs and out pointer.
        let hr = unsafe {
            CoCreateInstance(
                &CLSID_FILE_OPEN_DIALOG,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IFILE_OPEN_DIALOG,
                &mut raw,
            )
        };
        check(hr, "CoCreateInstance")?;
        // SAFETY: CoCreateInstance returned an IFileOpenDialog.
        let dialog = unsafe { Com::<DialogVtbl>::new(raw) }
            .ok_or_else(|| crate::i18n::tr("dialog unavailable", "dialogue indisponible"))?;
        let vt = dialog.vtbl();
        let mut options = 0;
        // SAFETY: calls on a live IFileOpenDialog with valid arguments.
        unsafe {
            check((vt.get_options)(dialog.0, &mut options), "GetOptions")?;
            check(
                (vt.set_options)(
                    dialog.0,
                    options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
                ),
                "SetOptions",
            )?;
            let title = wide(std::ffi::OsStr::new(title));
            (vt.set_title)(dialog.0, title.as_ptr());
            if let Some(start) = start {
                let path = wide(start.as_os_str());
                let mut item = null_mut();
                let hr = SHCreateItemFromParsingName(
                    path.as_ptr(),
                    null_mut(),
                    &IID_ISHELL_ITEM,
                    &mut item,
                );
                // A start folder that no longer exists: the dialog's default.
                if hr >= 0
                    && let Some(folder) = Com::<ItemVtbl>::new(item)
                {
                    (vt.set_folder)(dialog.0, folder.0);
                }
            }
            let hr = (vt.show)(dialog.0, owner());
            if hr == ERROR_CANCELLED {
                return Ok(None);
            }
            check(hr, "Show")?;
            let mut raw_item = null_mut();
            check((vt.get_result)(dialog.0, &mut raw_item), "GetResult")?;
            let item = Com::<ItemVtbl>::new(raw_item)
                .ok_or_else(|| crate::i18n::tr("no folder selected", "aucun dossier choisi"))?;
            let mut name: *mut u16 = null_mut();
            check(
                (item.vtbl().get_display_name)(item.0, SIGDN_FILESYSPATH, &mut name),
                "GetDisplayName",
            )?;
            if name.is_null() {
                return Ok(None);
            }
            let len = (0..).take_while(|&i| *name.add(i) != 0).count();
            let path = OsString::from_wide(std::slice::from_raw_parts(name, len));
            CoTaskMemFree(name.cast());
            Ok(Some(PathBuf::from(path)))
        }
    }
}
