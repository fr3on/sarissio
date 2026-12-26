use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("app") => sarissio::app::run(&args[1..]),
        Some("pull") => sarissio::pull::run(&args[1..]),
        Some("show") => sarissio::pull::show(&args[1..]),
        Some("serve") => sarissio::app::serve(&args[1..]),
        Some("sync") => sarissio::sync::run(&args[1..]),
        Some("import") => sarissio::sync::import(&args[1..]),
        Some("bench") => sarissio::bench::run(&args[1..]),
        Some("open") => sarissio::open::run(&args[1..]),
        Some("config") => sarissio::open::config(&args[1..]),
        Some("update") => sarissio::update::run(&args[1..]),
        Some("sync-admin") => sarissio::app::sync_admin(&args[1..]),
        Some("reset-account") => sarissio::app::reset_account(),
        Some("mcp") if args[1..].iter().all(|a| a == "--web") => {
            let web = args.len() > 1;
            sarissio::mcp::serve(std::io::stdin().lock(), std::io::stdout().lock(), web).map_err(|e| e.to_string())
        }
        None => sarissio::home::run(),
        Some("help" | "--help" | "-h") => {
            sarissio::home::help();
            Ok(())
        }
        Some(other) => Err(sarissio::home::unknown(other)),
    };
    if let Err(message) = done {
        sarissio::ui::failure(&message);
        exit(1);
    }
}
