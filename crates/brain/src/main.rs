use std::process::ExitCode;

use bombers_brain::{command, stay};
use shared::Home;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let typed: Vec<String> = std::env::args().skip(1).collect();
    let done = match Home::find() {
        Err(why) => Err(why),
        Ok(home) if typed == ["stay"] => return stay::stay(&home).await,
        Ok(home) => command::run(&home, &typed).await,
    };
    match done {
        Ok(said) => {
            print!("{said}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why:#}");
            ExitCode::FAILURE
        }
    }
}
