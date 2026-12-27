mod chats;
mod map;
mod redact;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
Interchange: turn a folder of Markdown ideas into a transit-style map you can travel.

  interchange build FOLDER [-o map.html]    check the folder, then write the map
  interchange check FOLDER                  only check it
  interchange collect SOURCE --to ARCHIVE   save Claude Code transcripts as clean Markdown
  interchange hook                          save one chat when Claude Code ends a session

It never uses the network.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["build", folder] => build(folder, &Path::new(folder).join("map.html")),
        ["build", folder, "-o" | "--out", out] | ["build", "-o" | "--out", out, folder] => {
            build(folder, Path::new(out))
        }
        ["check", folder] => {
            map::build(Path::new(folder)).map(|m| println!("All good: {}.", m.summary))
        }
        ["collect", source, "--to", archive] | ["collect", "--to", archive, source] => {
            collect(source, archive)
        }
        ["hook"] => {
            chats::hook();
            Ok(())
        }
        ["hook", "--work", transcript, archive] => {
            chats::work(Path::new(transcript), Path::new(archive));
            Ok(())
        }
        ["--version" | "-V"] => {
            println!("interchange {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h" | "help"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => {
            eprintln!("{HELP}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn build(folder: &str, out: &Path) -> Result<(), String> {
    let map = map::build(Path::new(folder))?;
    std::fs::write(out, map.page).map_err(|e| format!("Can't write {}: {e}", out.display()))?;
    println!("Wrote {}: {}.", out.display(), map.summary);
    Ok(())
}

fn collect(source: &str, archive: &str) -> Result<(), String> {
    let (source, archive) = (expand(source), expand(archive));
    if !source.exists() {
        return Err(format!("{} doesn't exist", source.display()));
    }
    let mut files = Vec::new();
    chats::find(&source, &mut files);
    files.sort();
    let (mut saved, mut removed) = (0, 0);
    for file in &files {
        match chats::save(file, &archive) {
            Ok(Some(n)) => {
                saved += 1;
                removed += n;
            }
            Ok(None) => {}
            Err(e) => return Err(format!("{}: {e}", file.display())),
        }
    }
    println!("Saved {saved} chats and removed {removed} likely secrets.");
    Ok(())
}

/// Turn a leading `~` into the home folder, for shells that don't.
pub fn expand(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with(['/', '\\']))
        && let Some(home) = std::env::home_dir()
    {
        return home.join(rest.trim_start_matches(['/', '\\']));
    }
    PathBuf::from(path)
}
