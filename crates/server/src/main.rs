//! `takes-server serve | migrate | admin create | invite | provider add | price set | route set | drive connect|status|disconnect`:
//! settings come from `TAKES_*` environment variables.

use std::process::ExitCode;

use clap::Parser;
use takes_server::cli::{self, Cli, Command};

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    takes_server::init_logging();
    let result = match takes_server::Config::from_env(&|name| std::env::var(name).ok()) {
        Err(e) => Err(e),
        Ok(cfg) => match cli.command.unwrap_or(Command::Serve) {
            Command::Serve => takes_server::serve(cfg).await,
            command => {
                let variable = cli::secret_variable(&command).unwrap_or("TAKES_ADMIN_PASSWORD");
                let password = || cli::read_secret(variable, std::env::var(variable).ok(), &mut std::io::stdin().lock());
                cli::run(command, cfg, password).await.map(|line| println!("{line}"))
            }
        },
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("takes-server: {e}");
            ExitCode::FAILURE
        }
    }
}
