//! Thin terminal adapter for the island-dev library.
use island_dev::{Job, Server};
use island_sdk::Activity;
use std::{
    env,
    ffi::OsString,
    process::{self, Command},
};

const HELP: &str = "Windows Island developer tools

  island-dev build [--id KEY] [--title LABEL] -- PROGRAM [ARGS...]
  island-dev test  [--id KEY] [--title LABEL] -- PROGRAM [ARGS...]
  island-dev serve PORT [--id KEY] [--title LABEL] [--once]

Examples
  island-dev build --title \"Web build\" -- cargo build
  island-dev test --id api.tests -- cargo test --workspace
  island-dev serve 5173 --title \"Preview\"

Build and test run the specified executable directly and return its exit code.
Serve watches an existing TCP listener on 127.0.0.1 until Ctrl+C. Use --once
to check once and exit with 0 for listening or 1 for unavailable.
IDs use letters, digits, dot, dash and underscore. Reuse an ID to update a row.";

enum Action {
    Help,
    Run(Job, Vec<OsString>),
    Serve(Server, bool),
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Action, String> {
    let Some(command) = args.next() else {
        return Ok(Action::Help);
    };
    let mode = command.to_str().unwrap_or_default();
    let port = match mode {
        "-h" | "--help" | "help" => return Ok(Action::Help),
        "build" | "test" => None,
        "serve" => Some(
            args.next()
                .and_then(|v| v.to_str()?.parse::<u16>().ok())
                .filter(|&p| p > 0)
                .ok_or("provide a TCP port from 1 to 65535 after serve")?,
        ),
        _ => return Err("expected build, test or serve".into()),
    };
    let mut title = None;
    let mut id = None;
    let mut once = false;
    let mut program = Vec::new();
    while let Some(opt) = args.next() {
        match opt.to_str() {
            Some("-h" | "--help") => return Ok(Action::Help),
            Some("--once") if port.is_some() => once = true,
            Some("--id" | "--title") => {
                let value = args
                    .next()
                    .and_then(|v| v.into_string().ok())
                    .filter(|s| !s.starts_with("--"))
                    .ok_or_else(|| format!("expected a value after {}", opt.to_string_lossy()))?;
                if opt == "--id" {
                    id = Some(value)
                } else {
                    title = Some(value)
                }
            }
            Some("--") if port.is_none() => {
                program.extend(args);
                break;
            }
            _ => {
                return Err(
                    "unknown option. Place -- before the program and its arguments".to_string(),
                )
            }
        }
    }
    if let Some(port) = port {
        let server = Server::new(
            id.unwrap_or_else(|| format!("server.{port}")),
            title.unwrap_or_else(|| format!("Local server {port}")),
            port,
        )
        .map_err(|err| err.to_string())?;
        return Ok(Action::Serve(server, once));
    }
    if program.first().is_none_or(|s| s.is_empty()) {
        return Err("expected -- PROGRAM [ARGS...]".into());
    }
    let id = id.unwrap_or_else(|| format!("{mode}.{}", process::id()));
    let title = title.unwrap_or_else(|| {
        let name = if mode == "test" { "Tests" } else { "Build" };
        let Some(dir) = env::current_dir().ok() else {
            return name.to_string();
        };
        let Some(folder) = dir.file_name() else {
            return name.to_string();
        };
        format!("{name} · {}", folder.to_string_lossy())
            .chars()
            .filter(|c| !c.is_control())
            .take(96)
            .collect()
    });
    let job = if mode == "test" {
        Job::test(id, title)
    } else {
        Job::build(id, title)
    };
    job.validate().map_err(|err| err.to_string())?;
    Ok(Action::Run(job, program))
}

fn main() {
    let mut warned = false;
    let mut report = |a: &Activity| match a.publish() {
        Ok(()) => warned = false,
        Err(err) if !warned => {
            eprintln!("island-dev: status unavailable ({err}). Continuing locally.");
            warned = true;
        }
        Err(_) => {}
    };
    let code = match parse(env::args_os().skip(1)) {
        Ok(Action::Help) => {
            println!("{HELP}");
            0
        }
        Err(err) => {
            eprintln!("island-dev: {err}\n\n{HELP}");
            2
        }
        Ok(Action::Run(job, program)) => {
            match job.run_with(Command::new(&program[0]).args(&program[1..]), report) {
                Ok(status) => status.code().unwrap_or(1),
                Err(err) => {
                    eprintln!("island-dev: {err}");
                    1
                }
            }
        }
        Ok(Action::Serve(mut server, once)) => {
            let mut previous = None;
            let listener = |a: &Activity| {
                if previous != Some(a.state) {
                    println!("{}  {:?}  {}", a.title, a.state, a.detail);
                    previous = Some(a.state);
                }
                report(a);
            };
            if once {
                i32::from(!server.poll_with(listener))
            } else {
                server.watch_with(listener)
            }
        }
    };
    process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(values: &[&str]) -> Result<Action, String> {
        parse(values.iter().map(OsString::from))
    }
    #[test]
    fn child_options_survive() {
        let Action::Run(_, cmd) = args(&[
            "test",
            "--title",
            "My tests",
            "--",
            "cargo",
            "test",
            "--",
            "--title",
            "two words",
        ])
        .unwrap() else {
            panic!("expected job")
        };
        assert_eq!(
            cmd,
            ["cargo", "test", "--", "--title", "two words"].map(OsString::from)
        );
    }
    #[test]
    fn validate_early() {
        assert!(args(&["serve", "0"]).is_err());
        assert!(args(&["serve", "host:80"]).is_err());
        assert!(args(&["serve", "3000", "--once"]).is_ok());
        assert!(args(&["build", "--title", "missing program"]).is_err());
        assert!(args(&["test", "--id", "invalid key", "--", "cargo", "test"]).is_err());
    }
}
