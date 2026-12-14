//! Headless Rust backend process used by the C# WinUI desktop shell.
//! Protocol: one JSON request/response per UTF-8 line over redirected stdio.
use std::io::{self, BufRead, Write};
use std::time::Duration;

fn main() {
    let app = match flowget_desktop::App::persistent() {
        Ok(app) => app,
        Err(error) => {
            eprintln!("flowget-backend: could not open persistent application state: {error}");
            std::process::exit(1);
        }
    };
    if !app.start_ticker() {
        eprintln!("flowget-backend: could not start the transfer reconciler");
        std::process::exit(1);
    }

    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        match line {
            Ok(line) => {
                let response = flowget_desktop::stdio::handle_line(&app, &line);
                if writeln!(stdout, "{response}").and_then(|_| stdout.flush()).is_err() {
                    break;
                }
            }
            Err(error) => {
                eprintln!("flowget-backend: request read failed: {error}");
                break;
            }
        }
    }

    app.shutdown(Duration::from_secs(5));
    if let Err(error) = app.store.persist() {
        eprintln!("flowget-backend: could not persist final application state: {error}");
    }
}
