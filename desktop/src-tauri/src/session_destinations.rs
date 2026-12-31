//! User-initiated session navigation to a fixed, package-scoped protocol
//! or the Explorer view of a local folder.

pub(crate) fn valid_thread_id(raw: &str) -> bool {
    raw.len() == 36
        && raw.bytes().enumerate().all(|(index, c)| match index {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

fn codex_link(id: &str) -> Option<String> {
    valid_thread_id(id).then(|| format!("codex://threads/{id}"))
}

#[cfg(windows)]
pub(crate) use desktop::{codex_available, open_codex, open_folder};

#[cfg(not(windows))]
pub(crate) fn codex_available() -> bool {
    false
}
#[cfg(not(windows))]
pub(crate) fn open_codex(_: &str) -> bool {
    false
}
#[cfg(not(windows))]
pub(crate) fn open_folder(_: &str) -> bool {
    false
}

#[cfg(windows)]
mod desktop {
    use std::sync::OnceLock;
    use windows::{
        core::{Result, HSTRING},
        Foundation::Uri,
        System::{LaunchQuerySupportStatus, LaunchQuerySupportType, Launcher, LauncherOptions},
        Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    };

    const CODEX_PACKAGE: &str = "OpenAI.Codex_2p2nqsd0c76g0";

    // Called from a worker. Balance even an existing apartment's S_FALSE result.
    fn with_winrt(op: impl FnOnce() -> Result<bool>) -> bool {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return false;
        }
        let result = op().unwrap_or(false);
        unsafe { RoUninitialize() };
        result
    }

    fn registered(uri: &Uri) -> Result<bool> {
        let support = Launcher::QueryUriSupportWithPackageFamilyNameAsync(
            uri,
            LaunchQuerySupportType::Uri,
            &HSTRING::from(CODEX_PACKAGE),
        )?
        .get()?;
        Ok(support == LaunchQuerySupportStatus::Available)
    }

    pub(crate) fn codex_available() -> bool {
        // Snapshot generation is frequent. Never query the OS for each row.
        static AVAILABLE: OnceLock<bool> = OnceLock::new();
        *AVAILABLE.get_or_init(|| {
            with_winrt(|| registered(&Uri::CreateUri(&HSTRING::from("codex://threads/"))?))
        })
    }

    pub(crate) fn open_codex(id: &str) -> bool {
        let Some(link) = super::codex_link(id) else {
            return false;
        };
        with_winrt(|| {
            let uri = Uri::CreateUri(&HSTRING::from(link))?;
            // Recheck on click, in case the package was removed since startup.
            if !registered(&uri)? {
                return Ok(false);
            }
            let options = LauncherOptions::new()?;
            options.SetTargetApplicationPackageFamilyName(&HSTRING::from(CODEX_PACKAGE))?;
            Launcher::LaunchUriWithOptionsAsync(&uri, &options)?.get()
        })
    }

    pub(super) fn local_folder(raw: &str) -> Option<String> {
        use std::{fs, os::windows::fs::MetadataExt, path::PathBuf};
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT};
        if !super::folder_candidate(raw) {
            return None;
        }
        let path = super::dos_path(raw).replace('/', "\\");
        let root = &path[..3];
        // WinBase.h drive types. Reject remote and unknown drives before any stat.
        const DRIVE_REMOVABLE: u32 = 2;
        const DRIVE_FIXED: u32 = 3;
        let drive = unsafe { GetDriveTypeW(&HSTRING::from(root)) };
        if !matches!(drive, DRIVE_FIXED | DRIVE_REMOVABLE) {
            return None;
        }
        // Walk from the root: a junction in any parent could redirect a seemingly
        // local path to a network resource. Never follow it to check a child.
        let mut prefix = PathBuf::from(root);
        for part in path[3..].split('\\') {
            prefix.push(part);
            let meta = fs::symlink_metadata(&prefix).ok()?;
            if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return None;
            }
        }
        Some(path)
    }

    pub(crate) fn open_folder(raw: &str) -> bool {
        use windows::{
            core::{w, PCWSTR},
            Win32::{
                System::Com::{
                    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
                    COINIT_DISABLE_OLE1DDE,
                },
                UI::{
                    Shell::{
                        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
                    },
                    WindowsAndMessaging::SW_SHOWNORMAL,
                },
            },
        };
        let Some(path) = local_folder(raw) else {
            return false;
        };
        // Shell extensions can require an STA. Use only the directory-specific
        // verb, no command line, environment expansion, or default file action.
        std::thread::Builder::new()
            .name("explore-project".into())
            .spawn(move || {
                let path = HSTRING::from(path);
                let mut info = SHELLEXECUTEINFOW {
                    cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                    fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
                    lpVerb: w!("explore"),
                    lpFile: PCWSTR(path.as_ptr()),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                unsafe {
                    if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
                        .is_err()
                    {
                        return false;
                    }
                    let opened = ShellExecuteExW(&mut info).is_ok();
                    CoUninitialize();
                    opened
                }
            })
            .is_ok_and(|worker| worker.join().unwrap_or(false))
    }
}

fn dos_path(raw: &str) -> &str {
    raw.strip_prefix(r"\\?\").unwrap_or(raw)
}

fn device_name(component: &str) -> bool {
    let name = component
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    if ["CON", "AUX", "PRN", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
    {
        return true;
    }
    name.get(..3).is_some_and(|prefix| {
        (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
            && matches!(
                &name[3..],
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
    })
}

/// Cheap shape check for agent snapshots. Filesystem checks happen only on click.
pub(crate) fn folder_candidate(raw: &str) -> bool {
    let path = dos_path(raw);
    matches!(path.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
        && path[3..]
            .trim_end_matches(['/', '\\'])
            .split(['/', '\\'])
            .all(|part| {
                !part.ends_with(['.', ' '])
                    && !part.contains(['<', '>', ':', '"', '|', '?', '*'])
                    && !part.chars().any(char::is_control)
                    && !device_name(part)
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn existing_files_and_missing_directories_cannot_be_opened_as_projects() {
        let exe = std::env::current_exe().unwrap();
        let folder = exe.parent().unwrap();
        assert!(desktop::local_folder(&exe.to_string_lossy()).is_none());
        assert!(desktop::local_folder(&exe.join("missing").to_string_lossy()).is_none());
        let local = desktop::local_folder(&folder.to_string_lossy()).unwrap();
        assert_eq!(
            local,
            desktop::local_folder(&local.replace('\\', "/")).unwrap()
        );
    }

    #[test]
    fn projects_must_be_absolute_dos_paths_without_device_names_or_other_schemes() {
        for good in [r"C:\Work\中文 项目", "d:/code/sdk/", r"\\?\D:\dev\.project"] {
            assert!(folder_candidate(good), "{good:?}");
        }
        for bad in [
            "",
            "relative",
            r"C:relative",
            r"\root",
            r"\\host\share",
            "//server/share",
            r"\\?\UNC\host\share",
            r"\\.\D:\dir",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1",
            r"D:\dir\..\secret",
            r"D:\dir\.\child",
            "file:///D:/work",
            "https://example.org",
            r"C:\aux.txt",
            r"C:\conout$",
            r"C:\LPT¹",
            r"C:\COM2 \file",
            "D:/evil\nfile",
            "D:/file\0",
            r"D:\project:other",
            r"C:\trailing.",
            r"C:\tail ",
            r"D:\*.txt",
            r#"C:\a"b"#,
            "⚠:/test",
            r"D:\dir\.\",
        ] {
            assert!(!folder_candidate(bad), "{bad:?}");
        }
    }

    #[test]
    fn codex_target_is_one_literal_thread_id() {
        let id = "01944e1b-6805-75a5-8db2-c8e09c0de334";
        assert!(valid_thread_id(id));
        assert!(valid_thread_id(&id.to_ascii_uppercase()));
        assert_eq!(
            codex_link(id).as_deref(),
            Some("codex://threads/01944e1b-6805-75a5-8db2-c8e09c0de334")
        );
        for bad in [
            "new",
            "codex://threads/new",
            "01944e1b-6805-75a5-8db2-c8e09c0de33g",
            "01944e1b_6805-75a5-8db2-c8e09c0de334",
            "01944e1b680575a58db2c8e09c0de334",
            "01944e1b-6805-75a5-8db2-c8e09c0de334?text=run",
            "01944e1b-6805-75a5-8db2-c8e09c0de334/",
            "01944e1b-6805-75a5-8db2-c8e09c0de334\0",
        ] {
            assert!(!valid_thread_id(bad), "{bad:?}");
            assert_eq!(codex_link(bad), None);
        }
    }
}
