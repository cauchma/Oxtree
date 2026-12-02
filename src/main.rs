//! Oxtree: git history viewer.

// Release builds on Windows are GUI apps: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use oxtree::{app, i18n, settings};

fn usage() -> &'static str {
    i18n::tr(
        "\
oxtree — Git client with history graph: commit, fetch, pull, push, pull request

Usage: oxtree [PATH]

  PATH            repository folder or any subfolder (default: current folder,
                  or the last opened repository)
  -h, --help      show this help
  -V, --version   show version

Shortcuts: ↑/↓ select, Ctrl+F search, Ctrl+B branches & tags,
Enter / Shift+Enter next / previous result, Esc clear or go back.",
        "\
oxtree — client git avec historique en graphe : commit, fetch, pull, push, pull request

Usage : oxtree [CHEMIN]

  CHEMIN          dossier du dépôt ou un de ses sous-dossiers (défaut : dossier
                  courant, sinon le dernier dépôt ouvert)
  -h, --help      affiche cette aide
  -V, --version   affiche la version

Raccourcis : ↑/↓ sélection, Ctrl+F recherche, Ctrl+B branches & tags,
Entrée / Maj+Entrée résultat suivant / précédent, Échap effacer ou revenir.",
    )
}

enum Cli {
    /// `None`: no folder given (shortcut, menu).
    Run(Option<PathBuf>),
    Help,
    Version,
    Invalid(String),
}

fn parse_args(args: impl IntoIterator<Item = std::ffi::OsString>) -> Cli {
    let mut path: Option<PathBuf> = None;
    for arg in args {
        match arg.to_str() {
            Some("-h" | "--help") => return Cli::Help,
            Some("-V" | "--version") => return Cli::Version,
            Some(s) if s.starts_with('-') && s.len() > 1 => {
                return Cli::Invalid(format!(
                    "{}: {s}",
                    i18n::tr("unknown option", "option inconnue")
                ));
            }
            _ => {
                if path.is_some() {
                    return Cli::Invalid(
                        i18n::tr("only one path is accepted", "un seul chemin est accepté")
                            .to_string(),
                    );
                }
                path = Some(PathBuf::from(arg));
            }
        }
    }
    Cli::Run(path)
}

fn main() -> ExitCode {
    i18n::set_lang(settings::load().lang);
    match parse_args(std::env::args_os().skip(1)) {
        Cli::Help => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Cli::Version => {
            println!("oxtree {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Cli::Invalid(msg) => {
            eprintln!("oxtree: {msg}\n\n{}", usage());
            ExitCode::from(2)
        }
        Cli::Run(path) => match app::run(path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!(
                    "oxtree: {}: {err}",
                    i18n::tr("could not open window", "impossible d'ouvrir la fenêtre")
                );
                ExitCode::FAILURE
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        parse_args(args.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn cli_parsing() {
        assert!(matches!(parse(&[]), Cli::Run(None)));
        assert!(matches!(parse(&["repo"]), Cli::Run(Some(p)) if p.as_os_str() == "repo"));
        assert!(matches!(parse(&["--help"]), Cli::Help));
        assert!(matches!(parse(&["-V"]), Cli::Version));
        assert!(matches!(parse(&["--nope"]), Cli::Invalid(_)));
        assert!(matches!(parse(&["a", "b"]), Cli::Invalid(_)));
        assert!(matches!(parse(&["-"]), Cli::Run(Some(_))));
    }
}
