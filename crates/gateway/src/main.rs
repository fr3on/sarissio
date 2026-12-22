use std::net::TcpListener;
use std::process::ExitCode;

use sarissio_gateway::config::{Config, USAGE};
use sarissio_gateway::Gateway;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let config = match Config::from_args(args.into_iter()) {
        Ok(config) => config,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let listener = match TcpListener::bind(&config.listen) {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("cannot listen on {}: {e}", config.listen);
            return ExitCode::FAILURE;
        }
    };
    eprintln!(
        "listening on {}, forwarding to {}, {}",
        config.listen,
        config.upstream,
        if config.key.is_some() {
            "password on"
        } else {
            "no password"
        }
    );
    Gateway::new(config).serve(listener);
    ExitCode::SUCCESS
}
