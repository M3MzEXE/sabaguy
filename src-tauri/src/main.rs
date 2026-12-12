#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if sabaguy_lib::cli::run_if_requested() {
        return;
    }
    sabaguy_lib::run()
}
