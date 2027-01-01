mod chats;
mod daily;
mod fix;
mod inbox;
mod index;
mod map;
mod redact;
mod serve;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const HELP: &str = "\
Interchange: turn a folder of Markdown ideas into a transit-style map you can travel.

  interchange build FOLDER [-o map.html]    check the folder, then write the map
  interchange open FOLDER                   write the map and open it in your browser
  interchange print FOLDER                  print the ideas as text, to read or paste into a chat
  interchange check FOLDER                  only check it
  interchange collect SOURCE --to ARCHIVE   save Claude Code transcripts as clean Markdown
  interchange collect conversations.json --to ARCHIVE
                                            save the chats from a Claude app export
  interchange collect --inbox PLACE --to ARCHIVE
                                            save notes from a folder, or from a Git repo's address
  interchange todo FOLDER ARCHIVE [--limit 40]
                                            list saved chats that aren't on the map yet
  interchange read ARCHIVE CHAT...          print chats in short form
  interchange add FOLDER ARCHIVE            add what's in FOLDER/interchange-draft.json
  interchange daily FOLDER ARCHIVE [--inbox PLACE] [--limit 10]
                                            have Claude Code add new chats, with nobody watching
  interchange hook                          save one chat when Claude Code ends a session

It only uses the network for `daily`, through Claude Code, and for an inbox in a Git repo.";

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
        ["collect", "--inbox", source, "--to", archive] => {
            inbox::collect(source, &expand(archive)).map(|t| println!("{t}"))
        }
        ["daily", folder, archive, more @ ..] if more.len().is_multiple_of(2) => {
            daily(folder, archive, more)
        }
        ["serve", folder] => serve::run(Path::new(folder)),
        ["hook"] => {
            chats::hook();
            Ok(())
        }
        ["hook", "--start"] => {
            daily::hook();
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
    if !screen() {
        println!("There's no browser to open here. Open this file yourself: {}", file.display());
        return Ok(());
    }
    // Without the server the map still works, but can't be changed.
    let folder = std::path::absolute(&folder).unwrap_or(folder);
    let address = serve::start(&folder);
    let target = address.as_deref().map_or(file.as_os_str(), std::ffi::OsStr::new);
    if browse(target) {
        println!("Opened it in your browser.");
    } else {
        println!("Couldn't open your browser. Open this yourself: {}", target.to_string_lossy());
    }
    Ok(())
}

/// Over SSH, or with no screen, there's no browser to open.
fn screen() -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    set("BROWSER")
        || !set("SSH_CONNECTION")
            && (cfg!(not(target_os = "linux")) || set("DISPLAY") || set("WAYLAND_DISPLAY"))
}

/// Open a file or address in the default browser.
fn browse(target: &std::ffi::OsStr) -> bool {
    let chosen = std::env::var_os("BROWSER").filter(|b| !b.is_empty());
    let usual = match std::env::consts::OS {
        "macos" => "open",
        "windows" => "explorer",
        _ => "xdg-open",
    };
    let mine = chosen.is_some();
    let mut command = Command::new(chosen.unwrap_or(usual.into()));
    command.arg(target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if cfg!(windows) && !mine {
        return command.spawn().is_ok(); // explorer reports failure even when it works
    }
    command.status().is_ok_and(|s| s.success())
}

fn todo(folder: &str, archive: &str, limit: &str) -> Result<(), String> {
    let limit = number(limit)?;
    index::todo(&expand(folder), &expand(archive), limit).map(|t| print!("{t}"))
}

fn daily(folder: &str, archive: &str, more: &[&str]) -> Result<(), String> {
    let (mut inbox, mut limit) = ("", 10);
    for pair in more.chunks(2) {
        match pair {
            ["--inbox", source] => inbox = source,
            ["--limit", n] => limit = number(n)?,
            _ => return Err(format!("Interchange doesn't know {}", pair[0])),
        }
    }
    daily::run(&expand(folder), &expand(archive), inbox, limit)
}

fn number(limit: &str) -> Result<usize, String> {
    limit.parse().map_err(|_| "--limit should be a number".to_string())
}

/// Windows passes this program's output on to every process it starts. Whoever
/// is reading it would then wait for the new process to end as well.
#[cfg(windows)]
fn keep_output() {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetHandleInformation(handle: RawHandle, mask: u32, flags: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 1;
    let handles = [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ];
    for handle in handles {
        // SAFETY: these handles belong to this program. Without one, the call fails harmlessly.
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    }
}

/// Let a process carry on after this one ends.
pub fn detach(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        keep_output();
        std::os::windows::process::CommandExt::creation_flags(
            command,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
    }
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
