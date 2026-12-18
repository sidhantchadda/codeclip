use clap::Parser;
use codeclip_core::cli::{LocalArgs, emit_event};

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let args = LocalArgs::parse();
    let json = args.json;
    match args.run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if json {
                emit_event(
                    serde_json::json!({"type":"error","code":"command_failed","message":format!("{error:#}")}),
                );
            }
            eprintln!("Generation failed. {error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
