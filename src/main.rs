mod chats;
mod index;
mod map;
mod redact;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
Interchange: turn a folder of Markdown ideas into a transit-style map you can travel.

  interchange build FOLDER [-o map.html]    check the folder, then write the map
  interchange open FOLDER                   write the map and open it in your browser
  interchange print FOLDER                  print the ideas as text, to read or paste into a chat
  interchange check FOLDER                  only check it
  interchange collect SOURCE --to ARCHIVE   save Claude Code transcripts as clean Markdown
  interchange collect conversations.json --to ARCHIVE
                                            save the chats from a Claude app export
  interchange todo FOLDER ARCHIVE [--limit 40]
                                            list saved chats that aren't on the map yet
  interchange read ARCHIVE CHAT...          print chats in short form
  interchange add FOLDER ARCHIVE            add what's in FOLDER/interchange-draft.json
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
        ["open", folder] => open(folder),
        ["print", folder] => map::text(Path::new(folder)).map(|t| print!("{t}")),
        ["check", folder] => {
            map::build(Path::new(folder)).map(|m| println!("All good: {}.", m.summary))
        }
        ["collect", source, "--to", archive] | ["collect", "--to", archive, source] => {
            collect(source, archive)
        }
        ["todo", folder, archive] => todo(folder, archive, "40"),
        ["todo", folder, archive, "--limit", limit] => todo(folder, archive, limit),
        ["read", archive, ids @ ..] if !ids.is_empty() => {
            index::read(&expand(archive), ids).map(|t| print!("{t}"))
        }
        ["add", folder, archive] => {
            index::add(&expand(folder), &expand(archive)).map(|t| print!("{t}"))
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

fn open(folder: &str) -> Result<(), String> {
    let folder = expand(folder);
    let file = folder.join("map.html");
    let file = std::path::absolute(&file).unwrap_or(file);
    build(&folder.to_string_lossy(), &file)?;
    if browse(&file) {
        println!("Opened it in your browser.");
    } else {
        println!("There's no browser to open here. Open this file yourself: {}", file.display());
    }
    Ok(())
}

/// Open a file in the default browser. Over SSH, or with no screen, there isn't one.
fn browse(file: &Path) -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if set("SSH_CONNECTION")
        || (cfg!(target_os = "linux") && !set("DISPLAY") && !set("WAYLAND_DISPLAY"))
    {
        return false;
    }
    let mut command = std::process::Command::new(match std::env::consts::OS {
        "macos" => "open",
        "windows" => "explorer",
        _ => "xdg-open",
    });
    command.arg(file).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if cfg!(windows) {
        return command.spawn().is_ok(); // explorer reports failure even when it works
    }
    command.status().is_ok_and(|s| s.success())
}

fn todo(folder: &str, archive: &str, limit: &str) -> Result<(), String> {
    let limit = limit.parse().map_err(|_| "--limit should be a number")?;
    index::todo(&expand(folder), &expand(archive), limit).map(|t| print!("{t}"))
}

fn collect(source: &str, archive: &str) -> Result<(), String> {
    let (source, archive) = (expand(source), expand(archive));
    if !source.exists() {
        return Err(format!("{} doesn't exist", source.display()));
    }
    if source.is_file() && source.extension().is_some_and(|e| e == "json") {
        let (saved, removed) = chats::import(&source, &archive)?;
        println!("Saved {saved} chats and removed {removed} likely secrets.");
        return Ok(());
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
