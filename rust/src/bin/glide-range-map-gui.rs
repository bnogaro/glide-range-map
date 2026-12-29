//! The window.

// On Windows, no console opens beside it.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    glide_range_map::window::main()
}
