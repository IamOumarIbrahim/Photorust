//! Reads one JSON command per line on stdin and answers each with one JSON line.
use std::io::{BufRead, Write};
use std::path::PathBuf;

use photorust::command::Session;
use photorust::config::ConfigStore;
use photorust::engine::RustEngine;
use photorust::projects::ProjectsStore;
use serde_json::json;

fn main() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let engine = match args.as_slice() {
        [] => RustEngine::with_defaults(),
        [flag, dir] if flag == "--data-dir" => {
            let dir = PathBuf::from(dir);
            RustEngine::new(ProjectsStore::new(dir.clone()), ConfigStore::new(dir.join("config.toml")))
        }
        _ => {
            eprintln!("usage: photorust-headless [--data-dir DIR]");
            std::process::exit(2);
        }
    };
    let mut session = Session::new(engine);
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match session.execute_json(&line) {
            Ok(result) => json!({ "ok": true, "result": result }),
            Err(error) => json!({ "ok": false, "error": error }),
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}
