use std::process::exit;

const USAGE: &str = "usage: sarissio app [--ssh user@server] [--ssh-key file] [--port 25602] [--open]
       sarissio pull [model]    on the server: list the models, or download one
       sarissio show [model]    on the server: what is known about a model
       sarissio serve --listen address:port [--name host:port]    the web app, on the server
       sarissio sync --server http[s]://address:port [--new-key] [--once]  send chats to it
                              with --install: in the background, from login on
       sarissio sync --status | --uninstall    the background sync
       sarissio open claude [--model name]    Claude Code on your own server
       sarissio config [set name value]       what `open` remembers: server, model, key, ca
       sarissio bench [--server url] [--compare url]   how fast a server reads and writes
       sarissio update [--install]   on the server: look for a new version
       sarissio reset-account   forgotten password: run on the machine with the app
       sarissio mcp [--web]   history search for agents over stdin and stdout; with --web also
                              error search on Stack Overflow and GitHub";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("app") => sarissio::app::run(&args[1..]),
        Some("pull") => sarissio::pull::run(&args[1..]),
        Some("show") => sarissio::pull::show(&args[1..]),
        Some("serve") => sarissio::app::serve(&args[1..]),
        Some("sync") => sarissio::sync::run(&args[1..]),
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
        _ => Err(USAGE.to_owned()),
    };
    if let Err(message) = done {
        eprintln!("{message}");
        exit(1);
    }
}
