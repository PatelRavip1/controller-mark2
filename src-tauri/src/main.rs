#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--elevated-op") {
        if let Some(b64) = args.get(pos + 1) {
            let code = controller_mark2::system::handle_elevated_cli_arg(b64);
            std::process::exit(code);
        }
        std::process::exit(2);
    }

    let start_minimized = args.iter().any(|a| a == "--minimized");
    controller_mark2::run(start_minimized);
}
