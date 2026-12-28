use std::process::ExitCode;

use aftermath::cli::{execute_cli, Cli};
use aftermath::error::AppExitCode;
use clap::Parser;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json_mode = cli.json;
    match execute_cli(cli) {
        Ok(code) => code.to_exit_code(),
        Err(err) => {
            if json_mode {
                let payload = serde_json::json!({
                    "schema": 1,
                    "error": {
                        "code": err.code.as_u8(),
                        "message": aftermath::policy::strip_terminal_controls(&err.message),
                        "hint": err.hint.as_deref().map(aftermath::policy::strip_terminal_controls),
                    }
                });
                println!("{payload}");
            } else {
                eprintln!(
                    "error: {}",
                    aftermath::policy::strip_terminal_controls(&err.to_string())
                );
            }
            if err.code == AppExitCode::Success {
                AppExitCode::RunnerOrStorage.to_exit_code()
            } else {
                err.code.to_exit_code()
            }
        }
    }
}
