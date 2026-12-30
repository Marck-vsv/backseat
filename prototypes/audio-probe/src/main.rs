#![allow(dead_code)]
mod analysis;
mod mixer;
mod process_tree;
mod report;
mod selection;
mod win;

use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use selection::{Rules, normalize_name};

type Result<T> = std::result::Result<T, String>;

/// Protótipo que grava o som do PC sem o Discord e sem eco.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Mostra os programas com sessão de som e se cada um entra ou fica de fora
    Listar(Filter),
}

#[derive(Args)]
struct Filter {
    /// Tira um programa e os filhos dele (pode repetir)
    #[arg(long, value_name = "NOME.EXE")]
    excluir: Vec<String>,
    /// Só este programa e os filhos dele, como no som de uma janela (pode repetir)
    #[arg(long, value_name = "NOME.EXE")]
    somente: Vec<String>,
}

impl Filter {
    fn rules(&self) -> Rules {
        let mut rules = Rules::new(std::process::id());
        rules.excluded = self.excluir.iter().map(|n| normalize_name(n)).collect();
        rules.only = self.somente.iter().map(|n| normalize_name(n)).collect();
        rules
    }
}

fn main() -> ExitCode {
    let result = win::init_com()
        .map_err(|error| error.to_string())
        .and_then(|()| match Cli::parse().command {
            Command::Listar(filter) => list(&filter.rules()),
        });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("erro: {error}");
            ExitCode::FAILURE
        }
    }
}

fn list(rules: &Rules) -> Result<()> {
    let sessions = win::sessions::list().map_err(|e| format!("ao listar as sessões: {e}"))?;
    let tree = win::processes::snapshot().map_err(|e| format!("ao listar os processos: {e}"))?;
    let mut devices: BTreeMap<_, BTreeSet<String>> = BTreeMap::new();
    for session in &sessions.list {
        let state = if session.playing { "tocando" } else { "parado" };
        let text = format!("{}, {state}", session.device);
        devices.entry(session.pid).or_default().insert(text);
    }
    let decisions = selection::select(&tree, &devices.keys().copied().collect(), rules);
    for (pid, decision) in &decisions {
        println!("{}", report::program(&tree, *pid));
        println!("  {}", report::decision(&tree, decision));
        for device in &devices[pid] {
            println!("  {device}");
        }
    }
    if decisions.is_empty() {
        println!("Nenhum programa com sessão de som.");
    }
    if sessions.errors.is_empty() {
        Ok(())
    } else {
        Err(sessions.errors.join("; "))
    }
}
