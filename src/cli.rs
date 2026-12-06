//! The command line of FlowGet.
//!
//! The app can be driven without its window, which is what a server needs:
//! the download is added from a script, from a cron job or from another
//! machine that reaches the app through a tunnel.
//!
//! ```text
//! flowget add https://site.com/file.zip --name file.zip --folder C:\Downloads
//! flowget list
//! flowget status
//! flowget pause 12
//! flowget resume 12
//! flowget remove 12
//! ```
//!
//! Every command is sent to the running instance over the local socket, so
//! the window and the list stay in one place. When the app is not running,
//! the command says so and stops.

use serde_json::{json, Value};

/// What the user asked for on the command line.
#[derive(Debug, PartialEq)]
pub enum Command {
    /// Adds a download.
    Add {
        url: String,
        name: String,
        folder: String,
        mirrors: Vec<String>,
        /// The SHA-256 the file must have (`--checksum`), in any of the three
        /// shapes the app reads (hex, base64 or a `sha-256=…` line).
        checksum: String,
        /// Put the date of the server on the finished file (`--remote-time`).
        remote_time: bool,
    },
    /// Shows the list of the downloads.
    List,
    /// Shows the state of the app.
    Status,
    /// Pauses a download.
    Pause(u64),
    /// Resumes a download.
    Resume(u64),
    /// Approves a download that waits for approval.
    Approve(u64),
    /// Rejects a download that waits for approval.
    Reject(u64),
    /// Removes a download from the list.
    Remove(u64),
    /// Opens the folder of a download.
    Open(u64),
    /// Prints the token the local API asks for.
    Token,
    /// Shows the help.
    Help,
    /// The app was started with these options.
    Run,
}

/// The text of the help.
pub const HELP: &str = "\
FlowGet — the download manager

Usage:
  flowget add <url> [options]     Adds a download to the running app
  flowget list                    Shows the downloads of the app
  flowget status                  Shows the state of the app
  flowget pause <id>              Pauses a download
  flowget resume <id>             Resumes a download
  flowget approve <id>            Starts a capture that waits for your approval
  flowget reject <id>             Throws a capture away; the browser keeps the file
  flowget approve all             Approves every capture that waits
  flowget reject all              Throws every waiting capture away
  flowget remove <id>             Removes a download from the list
  flowget open <id>               Opens the folder of a download
  flowget token                   Prints the token the local API asks for
  flowget help                    Shows this text

Options of \"add\":
  --name <name>        The name of the file
  --folder <folder>    The folder the file goes to
  --mirror <url>       Another address of the same file (can be repeated)
  --checksum <hash>    The SHA-256 the file must have (hex, base64 or sha-256=…)
  --remote-time        Puts the date of the server on the finished file

Other options of the app:
  --show                Shows the window
  --portable            Keeps the data beside the program (portable mode)
  --api-port <port>    The port of the local API (1004 by default)
";

/// Reads the arguments of the command line.
///
/// The arguments of the app (`--show`, `--dialog`, ...) are not commands:
/// they are left to the window.
pub fn parse(args: &[String]) -> Command {
    let mut index = 0;
    while index < args.len() {
        let word = args[index].as_str();
        match word {
            "add" => {
                let mut url = String::new();
                let mut name = String::new();
                let mut folder = String::new();
                let mut mirrors: Vec<String> = Vec::new();
                let mut checksum = String::new();
                let mut remote_time = false;
                let mut cursor = index + 1;
                while cursor < args.len() {
                    let current = args[cursor].as_str();
                    match current {
                        "--name" | "-n" => {
                            if let Some(value) = args.get(cursor + 1) {
                                name = value.clone();
                                cursor += 1;
                            }
                        }
                        "--folder" | "-f" => {
                            if let Some(value) = args.get(cursor + 1) {
                                folder = value.clone();
                                cursor += 1;
                            }
                        }
                        "--mirror" | "-m" => {
                            if let Some(value) = args.get(cursor + 1) {
                                if !value.trim().is_empty() {
                                    mirrors.push(value.trim().to_string());
                                }
                                cursor += 1;
                            }
                        }
                        "--checksum" | "-C" => {
                            if let Some(value) = args.get(cursor + 1) {
                                checksum = value.trim().to_string();
                                cursor += 1;
                            }
                        }
                        "--remote-time" => {
                            remote_time = true;
                        }
                        _ => {
                            if url.is_empty() && !current.starts_with('-') {
                                url = current.to_string();
                            }
                        }
                    }
                    cursor += 1;
                }
                return Command::Add {
                    url,
                    name,
                    folder,
                    mirrors,
                    checksum,
                    remote_time,
                };
            }
            "list" | "ls" => return Command::List,
            "status" => return Command::Status,
            "token" => return Command::Token,
            "pause" => {
                if let Some(id) = args.get(index + 1).and_then(|v| v.parse::<u64>().ok()) {
                    return Command::Pause(id);
                }
                return Command::Help;
            }
            "resume" => {
                if let Some(id) = args.get(index + 1).and_then(|v| v.parse::<u64>().ok()) {
                    return Command::Resume(id);
                }
                return Command::Help;
            }
            "approve" => {
                if args.get(index + 1).map(|v| v.as_str()) == Some("all") {
                    return Command::Approve(0);
                }
                if let Some(id) = args.get(index + 1).and_then(|v| v.parse::<u64>().ok()) {
                    return Command::Approve(id);
                }
                return Command::Help;
            }
            "reject" => {
                if args.get(index + 1).map(|v| v.as_str()) == Some("all") {
                    return Command::Reject(0);
                }
                if let Some(id) = args.get(index + 1).and_then(|v| v.parse::<u64>().ok()) {
                    return Command::Reject(id);
                }
                return Command::Help;
            }
            "remove" | "rm" | "delete" => {
                if let Some(id) = args.get(index + 1).and_then(|v| v.parse::<u64>().ok()) {
                    return Command::Remove(id);
                }
                return Command::Help;
            }
            "open" => {
                if let Some(id) = args.get(index + 1).and_then(|v| v.parse::<u64>().ok()) {
                    return Command::Open(id);
                }
                return Command::Help;
            }
            "help" | "--help" | "-h" => return Command::Help,
            _ => {}
        }
        index += 1;
    }
    Command::Run
}

/// Runs a command and prints what it answers.
///
/// It returns the exit code of the program: 0 when everything went well.
pub fn run(command: &Command) -> i32 {
    match command {
        Command::Help => {
            println!("{HELP}");
            0
        }
        Command::Run => {
            println!("{HELP}");
            0
        }
        Command::Token => {
            // A closed pipe (a shell pipeline) must not panic the program.
            use std::io::Write;
            let _ = writeln!(std::io::stdout(), "{}", crate::model::bridge_token());
            0
        }
        Command::Add {
            url,
            name,
            folder,
            mirrors,
            checksum,
            remote_time,
        } => {
            if url.trim().is_empty() {
                eprintln!("flowget: the address of the file is missing.");
                eprintln!(
                    "Usage: flowget add <url> [--name <name>] [--folder <folder>] [--mirror <url>] [--checksum <hash>] [--remote-time]"
                );
                return 2;
            }
            let mut payload = json!({ "action": "download", "url": url.trim() });
            if !name.trim().is_empty() {
                payload["filename"] = json!(name.trim());
            }
            if !folder.trim().is_empty() {
                payload["folder"] = json!(folder.trim());
            }
            if !mirrors.is_empty() {
                payload["mirrors"] = json!(mirrors);
            }
            if !checksum.trim().is_empty() {
                payload["checksum"] = json!(checksum.trim());
            }
            // The match is on `&Command`, so the flag arrives by reference.
            if *remote_time {
                payload["remote_time"] = json!(true);
            }
            match send(&payload) {
                Ok(answer) => {
                    print_answer(&answer);
                    if answer.get("status").and_then(|v| v.as_str()) == Some("ok") {
                        0
                    } else {
                        1
                    }
                }
                Err(message) => {
                    eprintln!("flowget: {message}");
                    1
                }
            }
        }
        Command::List => match send(&json!({ "action": "list" })) {
            Ok(answer) => {
                print_answer(&answer);
                0
            }
            Err(message) => {
                eprintln!("flowget: {message}");
                1
            }
        },
        Command::Status => match send(&json!({ "action": "status" })) {
            Ok(answer) => {
                print_answer(&answer);
                0
            }
            Err(message) => {
                eprintln!("flowget: {message}");
                1
            }
        },
        Command::Pause(id) => simple(&json!({ "action": "pause", "id": id })),
        Command::Resume(id) => simple(&json!({ "action": "resume", "id": id })),
        // `0` is "all of them" for approve and reject, the same word the menu
        // uses; a real download never has the number 0.
        Command::Approve(id) => simple(&json!({ "action": "approve", "id": id })),
        Command::Reject(id) => simple(&json!({ "action": "reject", "id": id })),
        Command::Remove(id) => simple(&json!({ "action": "remove", "id": id })),
        Command::Open(id) => simple(&json!({ "action": "open", "id": id })),
    }
}

/// Sends a command that only needs an answer of "ok" or "error".
fn simple(payload: &Value) -> i32 {
    match send(payload) {
        Ok(answer) => {
            print_answer(&answer);
            if answer.get("status").and_then(|v| v.as_str()) == Some("ok") {
                0
            } else {
                1
            }
        }
        Err(message) => {
            eprintln!("flowget: {message}");
            1
        }
    }
}

/// Sends the command to the running app.
fn send(payload: &Value) -> Result<Value, String> {
    match crate::ipc::send_to_app(payload) {
        Ok(Some(answer)) => Ok(answer),
        Ok(None) => Err("FlowGet is not running. Start it first.".to_string()),
        Err(error) => Err(format!("the app did not answer: {error}")),
    }
}

/// Prints the answer of the app in a way that is easy to read.
fn print_answer(answer: &Value) {
    // The list is printed as a table, so it can be read by a person.
    if let Some(items) = answer.get("downloads").and_then(|v| v.as_array()) {
        if items.is_empty() {
            println!("the list is empty");
            return;
        }
        println!("{:>4}  {:<10}  {:<8}  NAME", "ID", "STATUS", "SIZE");
        for item in items {
            let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
            let status = item.get("status").and_then(|v| v.as_str()).unwrap_or("");
            let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            let name = item.get("filename").and_then(|v| v.as_str()).unwrap_or("");
            println!(
                "{:>4}  {:<10}  {:<8}  {}",
                id,
                status,
                crate::model::format_bytes(size),
                name
            );
        }
        return;
    }
    if let Some(text) = answer.get("message").and_then(|v| v.as_str()) {
        println!("{text}");
        return;
    }
    println!(
        "{}",
        serde_json::to_string_pretty(answer).unwrap_or_default()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_download_is_read_with_its_options() {
        let command = parse(&args(&[
            "add",
            "https://site.com/file.zip",
            "--name",
            "file.zip",
            "--folder",
            "C:\\Downloads",
        ]));
        assert_eq!(
            command,
            Command::Add {
                url: "https://site.com/file.zip".to_string(),
                name: "file.zip".to_string(),
                folder: "C:\\Downloads".to_string(),
                mirrors: Vec::new(),
                checksum: String::new(),
                remote_time: false
            }
        );
    }

    #[test]
    fn the_mirrors_are_read() {
        let command = parse(&args(&[
            "add",
            "https://a.test/f.zip",
            "--mirror",
            "https://b.test/f.zip",
            "--mirror",
            "https://c.test/f.zip",
        ]));
        match command {
            Command::Add { mirrors, .. } => {
                assert_eq!(mirrors.len(), 2);
                assert_eq!(mirrors[1], "https://c.test/f.zip");
            }
            other => panic!("wrong command: {other:?}"),
        }
    }

    #[test]
    fn the_checksum_and_the_date_are_read() {
        let command = parse(&args(&[
            "add",
            "https://a.test/f.iso",
            "--checksum",
            "LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=",
            "--remote-time",
        ]));
        match command {
            Command::Add {
                checksum,
                remote_time,
                ..
            } => {
                assert_eq!(checksum, "LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=");
                assert!(remote_time);
            }
            other => panic!("wrong command: {other:?}"),
        }
    }

    #[test]
    fn approve_and_reject_take_a_number_or_all() {
        assert_eq!(parse(&args(&["approve", "12"])), Command::Approve(12));
        assert_eq!(parse(&args(&["approve", "all"])), Command::Approve(0));
        assert_eq!(parse(&args(&["reject", "7"])), Command::Reject(7));
        assert_eq!(parse(&args(&["reject", "all"])), Command::Reject(0));
        // A missing or broken number is the help, not a command that guesses.
        assert_eq!(parse(&args(&["approve"])), Command::Help);
        assert_eq!(parse(&args(&["reject", "soon"])), Command::Help);
    }

    #[test]
    fn the_simple_commands_are_read() {
        assert_eq!(parse(&args(&["list"])), Command::List);
        assert_eq!(parse(&args(&["status"])), Command::Status);
        assert_eq!(parse(&args(&["token"])), Command::Token);
        assert_eq!(parse(&args(&["pause", "7"])), Command::Pause(7));
        assert_eq!(parse(&args(&["resume", "8"])), Command::Resume(8));
        assert_eq!(parse(&args(&["remove", "9"])), Command::Remove(9));
        assert_eq!(parse(&args(&["open", "10"])), Command::Open(10));
        assert_eq!(parse(&args(&["help"])), Command::Help);
    }

    #[test]
    fn a_number_that_is_not_a_number_shows_the_help() {
        assert_eq!(parse(&args(&["pause", "abc"])), Command::Help);
    }

    #[test]
    fn the_options_of_the_window_are_not_commands() {
        // The app is started with these: they must not be read as a command.
        assert_eq!(parse(&args(&["--show"])), Command::Run);
        assert_eq!(parse(&args(&["--dialog", "preferences"])), Command::Run);
    }
}
