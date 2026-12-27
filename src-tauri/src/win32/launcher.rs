//! Launching programs, folders and built-in Windows modules. Programs use
//! `CreateProcess`, handle Squirrel-installed Discord via `Update.exe`, and
//! retry with the `runas` verb when elevation is required (error 740). A
//! failed launch never crashes the dock.

use super::util::wide;
use std::path::Path;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ELEVATION_REQUIRED};
use windows::Win32::System::Threading::{CreateProcessW, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHQueryRecycleBinW, SHQUERYRBINFO, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

/// Direct port of the Java LaunchCommand record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchCommand {
    pub executable_path: String,
    pub arguments: Vec<String>,
    pub raw_arguments: String,
    pub working_directory: Option<String>,
}

fn is_discord_executable(executable_path: &str) -> bool {
    let path = Path::new(executable_path);
    let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
        return false;
    };
    let Some(version_dir) = path.parent() else { return false };
    let Some(install_dir) = version_dir.parent() else { return false };
    let version_name = version_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let install_name = install_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    file_name.eq_ignore_ascii_case("Discord.exe")
        && version_name.len() >= 4
        && version_name[..4].eq_ignore_ascii_case("app-")
        && install_name.eq_ignore_ascii_case("Discord")
}

/// Resolves the actual launch command for an executable, handling Discord's
/// Squirrel installer pattern (the app runs via `Update.exe --processStart`).
pub fn resolve_launch_command(executable_path: &str, arguments: &str, working_directory: Option<&str>) -> LaunchCommand {
    let normalized = std::path::absolute(executable_path)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| executable_path.to_string());
    if is_discord_executable(&normalized) {
        let version_dir = Path::new(&normalized).parent();
        let install_dir = version_dir.and_then(|v| v.parent());
        if let Some(install_dir) = install_dir {
            let update_exe = install_dir.join("Update.exe");
            if update_exe.is_file() {
                let file_name = Path::new(&normalized)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let mut updater_arguments = vec!["--processStart".to_string(), file_name];
                if !arguments.is_empty() {
                    updater_arguments.push("--process-start-args".to_string());
                    updater_arguments.push(arguments.to_string());
                }
                return LaunchCommand {
                    executable_path: update_exe.to_string_lossy().to_string(),
                    arguments: updater_arguments,
                    raw_arguments: String::new(),
                    working_directory: working_directory.map(str::to_string),
                };
            }
        }
    }
    LaunchCommand {
        executable_path: normalized,
        arguments: Vec::new(),
        raw_arguments: arguments.to_string(),
        working_directory: working_directory.map(str::to_string),
    }
}

/// Quotes one argument using the MSVC command-line rules (same result as
/// `ProcessStartInfo.ArgumentList`).
pub fn quote_argument(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"' || c == '\n' || c == '\x0B') {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat('\\').take(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            other => {
                out.extend(std::iter::repeat('\\').take(backslashes));
                out.push(other);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat('\\').take(backslashes * 2));
    out.push('"');
    out
}

fn build_command_line(command: &LaunchCommand) -> String {
    let mut line = format!("\"{}\"", command.executable_path);
    if !command.raw_arguments.is_empty() {
        line.push(' ');
        line.push_str(&command.raw_arguments);
    } else {
        for arg in &command.arguments {
            line.push(' ');
            line.push_str(&quote_argument(arg));
        }
    }
    line
}

fn arguments_part(command: &LaunchCommand) -> String {
    if !command.raw_arguments.is_empty() {
        command.raw_arguments.clone()
    } else {
        command.arguments.iter().map(|a| quote_argument(a)).collect::<Vec<_>>().join(" ")
    }
}

/// Launches the program. Returns true when the launch was attempted
/// successfully, false when the executable could not be launched.
pub fn launch_program(executable_path: &str, _label: &str, arguments: &str, working_directory: Option<&str>) -> bool {
    if executable_path.trim().is_empty() {
        return false;
    }
    let command = resolve_launch_command(executable_path, arguments, working_directory);
    if !Path::new(&command.executable_path).is_file() {
        return false;
    }
    match create_process(&command) {
        Ok(()) => true,
        Err(code) if code == ERROR_ELEVATION_REQUIRED.0 => {
            // Standard execution needs elevation: retry through the shell.
            shell_execute_elevated(&command)
        }
        Err(_) => false,
    }
}

fn create_process(command: &LaunchCommand) -> Result<(), u32> {
    unsafe {
        let mut cmdline: Vec<u16> = build_command_line(command).encode_utf16().chain(std::iter::once(0)).collect();
        let exe = wide(&command.executable_path);
        let cwd = command
            .working_directory
            .as_ref()
            .filter(|d| !d.trim().is_empty())
            .map(|d| wide(d));
        let mut si = STARTUPINFOW::default();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi = PROCESS_INFORMATION::default();
        let ok = CreateProcessW(
            PCWSTR(exe.as_ptr()),
            Some(PWSTR(cmdline.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_UNICODE_ENVIRONMENT,
            None,
            cstr_opt(&cwd),
            &si,
            &mut pi,
        );
        if ok.is_err() {
            let code = GetLastError().0;
            return Err(code);
        }
        if !pi.hProcess.0.is_null() {
            let _ = windows::Win32::Foundation::CloseHandle(pi.hProcess);
        }
        if !pi.hThread.0.is_null() {
            let _ = windows::Win32::Foundation::CloseHandle(pi.hThread);
        }
        Ok(())
    }
}

fn cstr_opt(buf: &Option<Vec<u16>>) -> PCWSTR {
    match buf {
        Some(v) => PCWSTR(v.as_ptr()),
        None => PCWSTR(std::ptr::null()),
    }
}

fn shell_execute_elevated(command: &LaunchCommand) -> bool {
    let verb = wide("runas");
    let file = wide(&command.executable_path);
    let params = wide(&arguments_part(command));
    let cwd = command
        .working_directory
        .as_ref()
        .filter(|d| !d.trim().is_empty())
        .map(|d| wide(d));
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            cstr_opt(&cwd),
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}

/// Opens a folder in File Explorer.
pub fn launch_folder(folder_path: &str, _label: &str) {
    if folder_path.trim().is_empty() || !Path::new(folder_path).is_dir() {
        return;
    }
    let verb = wide("open");
    let file = wide("explorer.exe");
    let params = wide(&format!("\"{folder_path}\""));
    unsafe {
        ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(file.as_ptr()), PCWSTR(params.as_ptr()), PCWSTR(std::ptr::null()), SW_SHOWNORMAL);
    }
}

/// Opens Explorer at a folder, or selects a file inside its folder.
pub fn reveal_path_in_explorer(path: &str) {
    let verb = wide("open");
    let file = wide("explorer.exe");
    let params = if Path::new(path).is_dir() {
        wide(&format!("\"{path}\""))
    } else if Path::new(path).is_file() {
        wide(&format!("/select,\"{path}\""))
    } else {
        return;
    };
    unsafe {
        ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(file.as_ptr()), PCWSTR(params.as_ptr()), PCWSTR(std::ptr::null()), SW_SHOWNORMAL);
    }
}

/// Opens a built-in Windows surface: start, mypc, trash, ctrlpnl, pconfig.
pub fn launch_windows_module(module: &str, _label: &str) -> Result<(), String> {
    let run = |file: &str, params: &str, show: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD| -> bool {
        let verb = wide("open");
        let f = wide(file);
        let p = wide(params);
        let r = unsafe { ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(f.as_ptr()), PCWSTR(p.as_ptr()), PCWSTR(std::ptr::null()), show) };
        r.0 as isize > 32
    };
    match module {
        "start" => {
            if !send_windows_key_press() {
                return Err("Failed to send the Windows key for the Start menu.".to_string());
            }
            Ok(())
        }
        "mypc" => {
            if run("explorer.exe", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", SW_SHOWNORMAL) {
                Ok(())
            } else {
                Err("Failed to launch Windows module 'mypc'".to_string())
            }
        }
        "trash" => {
            if run("explorer.exe", "::{645FF040-5081-101B-9F08-00AA002F954E}", SW_SHOWNORMAL) {
                Ok(())
            } else {
                Err("Failed to launch Windows module 'trash'".to_string())
            }
        }
        "ctrlpnl" => {
            if run("control.exe", "", SW_SHOWNORMAL) {
                Ok(())
            } else {
                Err("Failed to launch Windows module 'ctrlpnl'".to_string())
            }
        }
        "pconfig" => {
            // Start ms-settings: hidden, like `cmd /c start ms-settings:` with no window.
            if run("cmd.exe", "/c start ms-settings:", SW_HIDE) {
                Ok(())
            } else {
                Err("Failed to launch Windows module 'pconfig'".to_string())
            }
        }
        _ => Ok(()),
    }
}

/// Opens the native shell confirmation and progress UI to empty the Recycle Bin.
/// Passing no flags keeps the standard Windows confirmation, progress and sound.
pub fn empty_recycle_bin() -> Result<(), String> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let result = unsafe { SHEmptyRecycleBinW(None, PCWSTR(std::ptr::null()), 0) }.map_err(|e| e.to_string());
    if com_initialized {
        unsafe { CoUninitialize() };
    }
    result
}

/// Returns whether the Recycle Bin is empty across all drives.
/// A failed shell query falls back to false (show the full icon, as before).
///
/// Call from a COM-initialized thread where possible: an STA thread makes the
/// all-drives query roughly 4x faster on multi-drive machines.
pub fn recycle_bin_is_empty() -> bool {
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe { SHQueryRecycleBinW(PCWSTR(std::ptr::null()), &mut info) }.is_ok();
    ok && info.i64NumItems <= 0
}

/// Cached variant for callers that build UI snapshots repeatedly (Settings).
pub fn recycle_bin_is_empty_cached(max_age: std::time::Duration) -> bool {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(std::time::Instant, bool)>>> = std::sync::OnceLock::new();
    let mutex = CACHE.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some((checked_at, empty)) = *guard
        && checked_at.elapsed() < max_age
    {
        return empty;
    }
    let empty = recycle_bin_is_empty();
    *guard = Some((std::time::Instant::now(), empty));
    empty
}

/// Sends the left-Windows key using several strategies so the Start menu
/// opens from a no-activate dock window: scan-code SendInput, virtual-key
/// SendInput, then `keybd_event`.
pub fn send_windows_key_press() -> bool {
    const VK_LWIN: u16 = 0x5B;
    let scan = unsafe { MapVirtualKeyW(VK_LWIN as u32, MAPVK_VK_TO_VSC) } as u16;

    if scan != 0 {
        let down = key_input(0, scan, KEYEVENTF_SCANCODE);
        let up = key_input(0, scan, KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP);
        if send_inputs(&[down, up]) {
            return true;
        }
    }
    let down = key_input(VK_LWIN, 0, KEYBD_EVENT_FLAGS(0));
    let up = key_input(VK_LWIN, 0, KEYEVENTF_KEYUP);
    if send_inputs(&[down, up]) {
        return true;
    }
    unsafe {
        keybd_event(VK_LWIN as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(VK_LWIN as u8, 0, KEYEVENTF_KEYUP, 0);
    }
    true
}

fn key_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_inputs(inputs: &[INPUT]) -> bool {
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

/// Creates a hidden process (used by module launching helpers/tests).
#[allow(dead_code)]
pub fn spawn_hidden(exe: &str, args: &str) -> bool {
    unsafe {
        let mut cmdline: Vec<u16> = format!("\"{exe}\" {args}").encode_utf16().chain(std::iter::once(0)).collect();
        let exe_w = wide(exe);
        let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        let ok = CreateProcessW(
            PCWSTR(exe_w.as_ptr()),
            Some(PWSTR(cmdline.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            None,
            &si,
            &mut pi,
        )
        .is_ok();
        if ok {
            let _ = windows::Win32::Foundation::CloseHandle(pi.hProcess);
            let _ = windows::Win32::Foundation::CloseHandle(pi.hThread);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_program_keeps_raw_arguments() {
        let cmd = resolve_launch_command(r"C:\tools\Editor.exe", r#"--profile="P 2" "a b""#, Some(r"C:\wd"));
        assert!(cmd.executable_path.ends_with(r"C:\tools\Editor.exe"));
        assert_eq!(cmd.raw_arguments, r#"--profile="P 2" "a b""#);
        assert!(cmd.arguments.is_empty());
        assert_eq!(cmd.working_directory.as_deref(), Some(r"C:\wd"));
    }

    #[test]
    fn discord_squirrel_command_uses_update_exe() {
        let dir = std::env::temp_dir().join(format!("CedroRustDiscordTest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = dir.join("Discord").join("app-1.0.9003");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(dir.join("Discord").join("Update.exe"), "").unwrap();
        let exe = app.join("Discord.exe");
        std::fs::write(&exe, "").unwrap();
        let cmd = resolve_launch_command(exe.to_str().unwrap(), "--foo", None);
        assert!(cmd.executable_path.ends_with("Update.exe"));
        assert_eq!(cmd.arguments, vec!["--processStart", "Discord.exe", "--process-start-args", "--foo"]);
        assert!(cmd.raw_arguments.is_empty());
        let cmd2 = resolve_launch_command(exe.to_str().unwrap(), "", None);
        assert_eq!(cmd2.arguments, vec!["--processStart", "Discord.exe"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn argument_quoting_matches_msvc_rules() {
        assert_eq!(quote_argument("plain"), "plain");
        assert_eq!(quote_argument("a b"), "\"a b\"");
        assert_eq!(quote_argument(""), "\"\"");
        assert_eq!(quote_argument(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_argument(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quote_argument(r"a b\"), r#""a b\\""#);
        assert_eq!(
            build_command_line(&LaunchCommand {
                executable_path: r"C:\Program Files\App\app.exe".into(),
                arguments: vec!["--x".into(), "two words".into()],
                raw_arguments: String::new(),
                working_directory: None,
            }),
            r#""C:\Program Files\App\app.exe" --x "two words""#
        );
    }

    #[test]
    fn missing_executable_returns_false() {
        assert!(!launch_program(r"C:\does\not\exist\nope.exe", "nope", "", None));
        assert!(!launch_program("", "nope", "", None));
        assert!(launch_windows_module("unknown", "x").is_ok());
    }
}
