// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|a| a == "--settings").unwrap_or(false) {
        // Settings window helper process: `--settings <page|-1> <dock_hwnd> <dock_id>`.
        let page = args
            .get(2)
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|p| *p >= 0)
            .map(|p| p as usize);
        let dock_hwnd = args.get(3).and_then(|s| s.parse::<isize>().ok()).unwrap_or(0);
        let dock_id = args
            .get(4)
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|id| *id != 0);
        cedro_modern_dock_lib::run_settings(page, dock_hwnd, dock_id);
    } else {
        cedro_modern_dock_lib::run();
    }
}
