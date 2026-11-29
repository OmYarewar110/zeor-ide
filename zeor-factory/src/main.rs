use std::process::ExitCode;
use zeor_factory::cli::{help_text, parse_args, CliCommand};
use zeor_factory::pipeline::run_factory_pipeline;
use zeor_factory::pipeline::stage5_package::validate_tasks_directory;

#[tokio::main]
async fn main() -> ExitCode {
    let cmd = match parse_args(std::env::args()) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(2);
        }
    };

    match cmd {
        CliCommand::Help => {
            println!("{}", help_text());
            ExitCode::SUCCESS
        }
        CliCommand::Version => {
            println!("zeor-factory {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        CliCommand::Generate(args) => match run_factory_pipeline(&args).await {
            Ok(report) => {
                println!(
                    "zeor-factory generated {} compliant Harbor 0.25.x tasks in '{}' (max Jaccard similarity: {:.3}).",
                    report.tasks.len(),
                    report.out_dir,
                    report.max_pairwise_similarity
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("zeor-factory generate failed: {err}");
                ExitCode::from(1)
            }
        },
        CliCommand::Validate(args) => match validate_tasks_directory(
            &args.tasks_dir,
            args.expected_repo_type,
            args.expected_base_commit.as_deref(),
        ) {
            Ok(summary) => {
                println!(
                    "Validated {} Harbor 0.25.x tasks in '{}' (max Jaccard similarity: {:.3}).",
                    summary.task_count,
                    args.tasks_dir.display(),
                    summary.max_pairwise_similarity
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("zeor-factory validate failed: {err}");
                ExitCode::from(1)
            }
        },
    }
}
