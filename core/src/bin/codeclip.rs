use clap::Parser;
use codeclip_core::cli::{GenerateArgs, emit_event};

/// Turn a question about a repository into a narrated HTML video.
#[derive(Parser)]
#[command(name = "codeclip", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Generate a clip locally with your own provider keys.
    Generate(GenerateArgs),
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let Command::Generate(args) = codeclip_core::cli::parse_cli(|args| Cli {
        command: Command::Generate(args),
    })
    .command;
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
