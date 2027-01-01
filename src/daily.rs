//! Add new chats with nobody watching. Claude gets the chats and no tools, and
//! only sends back words, so nothing in an old chat can make it act.

use crate::{chats, detach, expand, index, map};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Set while Claude Code runs for Interchange, so its hooks leave that run alone.
pub const OURS: &str = "INTERCHANGE_DAILY";
/// When it last ran, and what went wrong if anything did.
const NOTE: &str = "daily.json";
const LOCK: &str = "interchange-daily.lock";
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// A run of 10 chats costs well under this at API prices.
const BUDGET: &str = "2";

/// How to write a stop is said once, in the skill.
fn rules() -> String {
    let skill = include_str!("../skills/index/SKILL.md").replace("\r\n", "\n");
    let stops = skill.split("\n## 4. ").nth(1).and_then(|s| s.split("\n## 5. ").next());
    let stops = stops.expect("the skill has a step 4");
    format!("{}## {stops}", include_str!("daily.md"))
}

fn note(folder: &Path) -> Value {
    let text = fs::read_to_string(folder.join(NOTE)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// What to tell the user if the last run failed.
pub fn problem(folder: &Path) -> Option<String> {
    let note = note(folder);
    let error = note["error"].as_str().filter(|e| !e.is_empty())?;
    Some(format!("New chats weren't added on {}: {error}", note["ran"].as_str().unwrap_or("?")))
}

/// Claude Code's SessionStart hook. Starts a run in the background if the user
/// asked for them and one is due.
pub fn hook() {
    let option = |name: &str| {
        let value = std::env::var(format!("CLAUDE_PLUGIN_OPTION_{name}")).unwrap_or_default();
        Some(value.trim().to_string()).filter(|v| !v.is_empty() && !v.starts_with("${"))
    };
    let days = option("INDEX_DAYS").and_then(|d| d.parse::<f64>().ok()).filter(|d| *d >= 1.0);
    let (None, Some(days), Some(folder), Some(archive)) =
        (std::env::var_os(OURS), days, option("MAP_DIR"), chats::archive())
    else {
        return;
    };
    let (folder, archive) = (expand(&folder), expand(archive.trim()));
    if let Some(problem) = problem(&folder) {
        println!("{}", json!({"systemMessage": format!("Interchange: {problem}")}));
    }
    let ran = note(&folder)["ran"].as_str().and_then(map::day);
    if ran.is_some_and(|ran| ((map::today() - ran) as f64) < days) {
        return;
    }
    let Ok(program) = std::env::current_exe() else { return };
    let mut command = Command::new(program);
    command.arg("daily").arg(folder).arg(archive);
    if let Some(inbox) = option("INBOX") {
        command.arg("--inbox").arg(inbox);
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut command);
    let _ = command.spawn();
}

/// Only one run at a time. Removed when it ends.
struct Lock(PathBuf);

impl Lock {
    fn take(folder: &Path) -> Result<Lock, String> {
        let path = folder.join(LOCK);
        let age =
            fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|age| age > LONGEST * 4) {
            let _ = fs::remove_file(&path); // Left behind by a run that was cut off.
        }
        match fs::File::create_new(&path) {
            Ok(_) => Ok(Lock(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                Err("Interchange is already adding chats to this map.".to_string())
            }
            Err(e) => Err(format!("Can't write in {}: {e}", folder.display())),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn run(folder: &Path, archive: &Path, inbox: &str, limit: usize) -> Result<(), String> {
    if !folder.join("map.json").exists() {
        return Err("There's no map yet. Make one with /interchange:index first.".to_string());
    }
    let lock = Lock::take(folder)?;
    let brought =
        if inbox.is_empty() { Ok(String::new()) } else { crate::inbox::collect(inbox, archive) };
    // A broken inbox shouldn't stop chats that are already saved.
    let done = add(folder, archive, limit).and_then(|said| brought.map(|_| said));
    let note = json!({"ran": map::date(map::today()), "error": done.as_ref().err()});
    let _ = fs::write(folder.join(NOTE), note.to_string() + "\n");
    // Show what's new, or what went wrong, the next time the map is opened.
    if let Ok(map) = map::build(folder) {
        let _ = fs::write(folder.join("map.html"), map.page);
    }
    drop(lock);
    println!("{}", done?);
    Ok(())
}

fn add(folder: &Path, archive: &Path, limit: usize) -> Result<String, String> {
    let (ids, text) = index::fresh(folder, archive, limit)?;
    if ids.is_empty() {
        return Ok("There are no new chats.".to_string());
    }
    let ask = format!("# The map so far\n\n{}\n# The chats\n\n{text}", map::outline(folder)?);
    let (first, mut cost) = claude(folder, &ask)?;
    let draft = tidy(&first, &ids);
    let Err(problems) = index::put(folder, archive, &draft) else {
        return Ok(finished(&ids, cost));
    };
    let again = format!(
        "{ask}\n# Your last reply\n\n{first}\n\n# What was wrong with it\n\n{problems}\n\nSend the whole object again, with these fixed."
    );
    let (second, more) = claude(folder, &again)?;
    cost += more;
    let mut draft = tidy(&second, &ids);
    let Err(problems) = index::put(folder, archive, &draft) else {
        return Ok(finished(&ids, cost));
    };
    // Keep what's right. Ask the user about the rest next time, so it isn't paid for every day.
    let bad = |id: &str| problems.lines().any(|l| l.contains(id));
    if let Some(stops) = draft["stops"].as_array_mut() {
        stops.retain(|s| s["chat"].as_str().is_some_and(|id| !bad(id)));
    }
    index::put(folder, archive, &tidy(&draft.to_string(), &ids))?;
    Ok(finished(&ids, cost))
}

fn finished(ids: &[String], cost: f64) -> String {
    let n = ids.len();
    format!("Read {n} new chats and updated the map. At API prices, that's about ${cost:.2}.")
}

/// Claude's reply as a draft. One new station at most, and every chat is accounted for.
fn tidy(reply: &str, ids: &[String]) -> Value {
    let json = reply.find('{').zip(reply.rfind('}')).and_then(|(a, b)| reply.get(a..=b));
    let reply: Value = json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
    let items = |key: &str| reply[key].as_array().cloned().unwrap_or_default();
    let mine = |id: &Value| ids.iter().any(|i| id == i);
    let stops: Vec<Value> = items("stops").into_iter().filter(|s| mine(&s["chat"])).collect();
    let skip: Vec<Value> = items("skip").into_iter().filter(mine).collect();
    let placed =
        |id: &String| stops.iter().any(|s| s["chat"] == *id) || skip.iter().any(|s| s == id);
    let unsure: Vec<&String> = ids.iter().filter(|id| !placed(id)).collect();
    // A station nobody uses would only be clutter.
    let used = |s: &Value| stops.iter().any(|t| t["station"] == s["id"]);
    let stations: Vec<Value> = items("stations").into_iter().filter(used).take(1).collect();
    json!({"stations": stations, "stops": stops, "skip": skip, "unsure": unsure})
}

/// Ask Claude Code once, using the user's own login.
fn claude(folder: &Path, ask: &str) -> Result<(String, f64), String> {
    let program = std::env::var_os("CLAUDE_CODE_EXECPATH").unwrap_or("claude".into());
    let mut command = Command::new(program);
    command
        .args(["-p", "--tools", "", "--strict-mcp-config", "--no-session-persistence"])
        .args(["--output-format", "json", "--max-budget-usd", BUDGET, "--system-prompt"])
        .arg(rules())
        .current_dir(folder)
        .env(OURS, "1")
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|e| format!("Can't start Claude Code: {e}"))?;
    let (mut to, mut from) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let ask = ask.to_string();
    thread::spawn(move || to.write_all(ask.as_bytes()));
    let reader = thread::spawn(move || {
        let mut text = String::new();
        let _ = from.read_to_string(&mut text);
        text
    });
    let began = Instant::now();
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if began.elapsed() > LONGEST {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Claude Code took too long.".to_string());
        }
        thread::sleep(Duration::from_millis(100));
    }
    let reply: Value = serde_json::from_str(&reader.join().unwrap_or_default()).unwrap_or_default();
    match reply["result"].as_str() {
        Some(text) if reply["is_error"] != true => {
            Ok((text.to_string(), reply["total_cost_usd"].as_f64().unwrap_or(0.0)))
        }
        Some(text) => Err(format!("Claude Code said: {}", text.trim())),
        None => Err("Claude Code stopped without an answer.".to_string()),
    }
}
