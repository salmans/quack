//! quack: one interactive review session in the terminal, run by a skill component and an agent.

mod app;
mod arrangement;
mod check;
mod clipboard;
mod closing;
mod component;
mod config;
mod core;
mod editor;
mod failure;
mod follow;
mod gist;
mod highlight;
mod invocation;
mod notes;
mod settings;
mod shell;
mod standing;
mod store;
mod talk;
mod terms;
mod xdg;

#[cfg(test)]
mod tests;

use std::process::ExitCode;

use crate::core::Parting;

#[tokio::main]
async fn main() -> ExitCode {
    let args = std::env::args_os().skip(1);
    match app::run(args.map(|arg| arg.to_string_lossy().into_owned())).await {
        Ok(Parting::Plain(text)) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Ok(Parting::Failure(text)) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
        Err(failure) => {
            eprintln!("{failure}");
            ExitCode::FAILURE
        }
    }
}
