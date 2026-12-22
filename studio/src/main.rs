use std::process::exit;

const USAGE: &str = "usage: sarissio app [--ssh user@server] [--ssh-key file] [--port 25602] [--open]
       sarissio serve --listen address:port [--name host:port]    the web app, on the server
       sarissio sync --server http://address:port [--new-key] [--once]  send chats to it
       sarissio reset-account   forgotten password: run on the machine with the app
       sarissio mcp      the history search tool, over stdin and stdout";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("app") => sarissio::app::run(&args[1..]),
        Some("serve") => sarissio::app::serve(&args[1..]),
        Some("sync") => sarissio::sync::run(&args[1..]),
        Some("sync-admin") => sarissio::app::sync_admin(&args[1..]),
        Some("reset-account") => sarissio::app::reset_account(),
        Some("mcp") => {
            sarissio::history::serve(std::io::stdin().lock(), std::io::stdout().lock())
                .map_err(|e| e.to_string())
        }
        _ => Err(USAGE.to_owned()),
    };
    if let Err(message) = done {
        eprintln!("{message}");
        exit(1);
    }
}
