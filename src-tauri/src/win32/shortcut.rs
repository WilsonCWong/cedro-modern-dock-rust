//! Resolves dropped programs and preserves shortcut launch details (.lnk
//! targets, arguments and working directory), including MSI "advertised"
//! shortcuts whose target comes from Windows Installer.

use super::util::{from_wide, wide};
use std::path::Path;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::System::ApplicationInstallationAndServicing::{
    MsiGetComponentPathW, MsiGetShortcutTargetW, INSTALLSTATE_LOCAL,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM,
};
use windows::Win32::Storage::FileSystem::GetLongPathNameW;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedShortcut {
    pub executable_path: String,
    pub arguments: String,
    pub working_directory: Option<String>,
}

/// Returns the .exe path for an .exe file or an .lnk shortcut pointing to an
/// existing .exe; None for anything else (documents, .url links, broken links).
pub fn resolve_executable(path: &str) -> Option<String> {
    resolve(path).map(|s| s.executable_path)
}

pub fn resolve(path: &str) -> Option<ResolvedShortcut> {
    let p = Path::new(path);
    if !p.is_file() {
        return None;
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ext == "exe" {
        return Some(ResolvedShortcut {
            executable_path: path.to_string(),
            arguments: String::new(),
            working_directory: None,
        });
    }
    if ext != "lnk" {
        return None;
    }

    // MSI "advertised" shortcuts (e.g. VLC, Office) point to an icon in
    // C:\Windows\Installer; the real target comes from Windows Installer.
    let msi_target = resolve_msi_shortcut(path);

    match read_shell_link(path) {
        Some((target_raw, arguments, dir_raw)) => {
            let target = match &msi_target {
                Some(t) => t.clone(),
                None => to_long_path(&expand_environment_variables(&target_raw)),
            };
            let directory = to_long_path(&expand_environment_variables(&dir_raw));
            let target_lower = target.to_ascii_lowercase();
            if target_lower.ends_with(".exe") && Path::new(&target).is_file() {
                Some(ResolvedShortcut {
                    executable_path: target,
                    arguments,
                    working_directory: if directory.trim().is_empty() { None } else { Some(directory) },
                })
            } else {
                None
            }
        }
        None => msi_target.map(|t| ResolvedShortcut {
            executable_path: t,
            arguments: String::new(),
            working_directory: None,
        }),
    }
}

fn read_shell_link(path: &str) -> Option<(String, String, String)> {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let initialized = hr.is_ok();
        let result = (|| -> Option<(String, String, String)> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            let wpath = wide(path);
            persist.Load(PCWSTR(wpath.as_ptr()), STGM(0)).ok()?;

            let mut path_buf = [0u16; 1024];
            link.GetPath(&mut path_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
            let mut args_buf = [0u16; 4096];
            let _ = link.GetArguments(&mut args_buf);
            let mut dir_buf = [0u16; 1024];
            let _ = link.GetWorkingDirectory(&mut dir_buf);
            Some((from_wide(&path_buf), from_wide(&args_buf), from_wide(&dir_buf)))
        })();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

fn expand_environment_variables(value: &str) -> String {
    if value.is_empty() || !value.contains('%') {
        return value.to_string();
    }
    let w = wide(value);
    unsafe {
        let needed = ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), None);
        if needed == 0 {
            return value.to_string();
        }
        let mut buf = vec![0u16; needed as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), Some(&mut buf));
        if written == 0 {
            return value.to_string();
        }
        from_wide(&buf)
    }
}

/// Converts an 8.3 short path (which `SLGP_RAWPATH` can return on systems
/// with short names enabled, e.g. Windows CI runners) to its long form.
/// Unknown or missing paths are returned unchanged.
fn to_long_path(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    let w = wide(value);
    unsafe {
        let needed = GetLongPathNameW(PCWSTR(w.as_ptr()), None);
        if needed == 0 {
            return value.to_string();
        }
        let mut buf = vec![0u16; needed as usize];
        let written = GetLongPathNameW(PCWSTR(w.as_ptr()), Some(&mut buf));
        if written == 0 {
            return value.to_string();
        }
        from_wide(&buf[..written as usize])
    }
}

fn resolve_msi_shortcut(lnk_path: &str) -> Option<String> {
    let w = wide(lnk_path);
    let mut product = [0u16; 39];
    let mut feature = [0u16; 39];
    let mut component = [0u16; 39];
    let r = unsafe {
        MsiGetShortcutTargetW(
            PCWSTR(w.as_ptr()),
            Some(PWSTR(product.as_mut_ptr())),
            Some(PWSTR(feature.as_mut_ptr())),
            Some(PWSTR(component.as_mut_ptr())),
        )
    };
    if r != 0 {
        return None; // not an advertised shortcut
    }
    let mut len: u32 = 1024;
    let mut buffer = [0u16; 1024];
    let state = unsafe {
        MsiGetComponentPathW(
            PCWSTR(product.as_ptr()),
            PCWSTR(component.as_ptr()),
            Some(PWSTR(buffer.as_mut_ptr())),
            Some(&mut len),
        )
    };
    if state != INSTALLSTATE_LOCAL {
        return None;
    }
    let target = from_wide(&buffer[..(len as usize).min(buffer.len())]);
    if target.to_ascii_lowercase().ends_with(".exe") && Path::new(&target).is_file() {
        Some(target)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("CedroRustShortcutTest_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn exe_is_returned_and_other_files_are_rejected() {
        let dir = temp_dir("exe");
        let exe = dir.join("tool.exe");
        std::fs::write(&exe, "").unwrap();
        assert_eq!(resolve_executable(exe.to_str().unwrap()), Some(exe.to_string_lossy().to_string()));
        let doc = dir.join("notes.txt");
        std::fs::write(&doc, "").unwrap();
        assert_eq!(resolve_executable(doc.to_str().unwrap()), None);
        assert_eq!(resolve_executable(r"C:\does\not\exist\tool.exe"), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Creates a .lnk via the WScript.Shell COM object (through PowerShell),
    /// then resolves it with our IShellLink reader.
    #[test]
    fn resolves_shortcut_arguments_and_working_directory() {
        let dir = temp_dir("lnk");
        let exe = dir.join("test tool.exe");
        let link = dir.join("profile.lnk");
        std::fs::write(&exe, "").unwrap();
        let arguments = r#"--profile-directory="Profile 2" "a file.txt" """#;
        let script = format!(
            "$s = New-Object -ComObject WScript.Shell; $l = $s.CreateShortcut('{}'); $l.TargetPath = '{}'; $l.Arguments = '{}'; $l.WorkingDirectory = '{}'; $l.Save()",
            link.to_string_lossy().replace('\'', "''"),
            exe.to_string_lossy().replace('\'', "''"),
            arguments.replace('\'', "''"),
            dir.to_string_lossy().replace('\'', "''"),
        );
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            eprintln!("skipping lnk test: could not create shortcut via PowerShell");
            let _ = std::fs::remove_dir_all(dir);
            return;
        }
        let resolved = resolve(link.to_str().unwrap()).expect("shortcut should resolve");
        let expected_exe = to_long_path(&exe.to_string_lossy());
        let expected_dir = to_long_path(&dir.to_string_lossy());
        assert_eq!(resolved.executable_path.to_lowercase(), expected_exe.to_lowercase());
        assert_eq!(resolved.arguments, arguments);
        assert_eq!(resolved.working_directory.as_deref().map(str::to_lowercase), Some(expected_dir.to_lowercase()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
