// Release builds are GUI apps on Windows (no console window behind the UI).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    wave_app::ensure_c_numeric_locale();
    // a plugin running in a process of its own ("Run in a separate process"): serves the
    // StinStudio that started it and exits
    wave_app::plugin_host::run_if_requested();
    // a plugin safety check (the app re-invokes itself to try a plugin before loading it)
    if wave_app::plugin_probe::run_if_requested() {
        return std::process::ExitCode::SUCCESS;
    }
    // a VST3 / CLAP scan worker (the app re-invokes itself to read unknown plugins safely)
    wave_plugin_scan::run_worker_if_requested(&[wave_vst3::worker_handler(), wave_clap::worker_handler()]);
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `StinStudio --cli …` is the `wave` command (see cli_shim): same binary, no window.
    if args.first().map(String::as_str) == Some("--cli") {
        attach_console();
        return wave_app::cli_main(args[1..].to_vec());
    }
    wave_app::run(args.first().map(String::as_str));
    std::process::ExitCode::SUCCESS
}

/// A GUI-subsystem exe has no console; borrow the terminal it was started from
/// so the CLI prints there (pipes and redirects work without this).
#[cfg(windows)]
fn attach_console() {
    extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_console() {}
