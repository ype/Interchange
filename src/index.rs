//! Put saved chats on the map. Claude writes the words; this decides which
//! chats are waiting, checks what Claude wrote, and never changes a file the
//! user has edited beyond adding to it.

use crate::map;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Remembers every chat that was looked at, so a stop the user deletes stays deleted.
const LEDGER: &str = "indexed.json";
const MAX_LINES: usize = 8;
const MAX_STATIONS: usize = 40;
/// What Claude wrote, until it's safely on the map.
const DRAFT: &str = "interchange-draft.json";
/// Claude Code cuts off longer output than this.
const PRINT: usize = 28_000;
/// Older chats to name when planning a new map.
const NAMES: usize = 400;
/// Longest shortened chat, in characters.
const READ: usize = 12_000;

static TURN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^## (You|Claude|Note)\n\n").unwrap());

pub struct Chat {
    details: BTreeMap<String, String>,
    messages: Vec<(bool, String)>,
    /// Someone's summary or note, not the chat itself.
    note: bool,
}

impl Chat {
    fn parse(text: &str) -> Option<Chat> {
        let text = text.replace("\r\n", "\n");
        let (head, body) = text.strip_prefix("---\n")?.split_once("\n---\n")?;
        let details: BTreeMap<String, String> = head
            .lines()
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        details.get("session").filter(|s| !s.is_empty())?;
        let turns: Vec<_> = TURN.captures_iter(body).collect();
        let messages = turns
            .iter()
            .enumerate()
            .map(|(n, turn)| {
                let whole = turn.get(0).unwrap();
                let end = turns.get(n + 1).map_or(body.len(), |t| t.get(0).unwrap().start());
                (&turn[1] == "You", squash(&body[whole.end()..end]))
            })
            .collect();
        let note = turns.first().is_some_and(|t| &t[1] == "Note");
        Some(Chat { details, messages, note })
    }

    fn get(&self, key: &str) -> &str {
        self.details.get(key).map_or("", String::as_str)
    }

    fn id(&self) -> &str {
        self.get("session")
    }

    /// The day of the last message.
    fn day(&self) -> &str {
        let day = if self.get("last").is_empty() { self.get("date") } else { self.get("last") };
        if map::day(day).is_some() { day } else { "" }
    }

    fn source(&self) -> String {
        let tool = match self.get("tool") {
            "claude-code" => "Claude Code",
            "claude" => "Claude chat",
            other => other,
        };
        match self.get("title") {
            "" => tool.to_string(),
            title => format!("{tool}: {title}"),
        }
    }

    /// The short form, under its id.
    fn page(&self) -> String {
        format!("===== {}\n{}, {}\n\n{}\n\n", self.id(), self.day(), self.source(), self.short())
    }

    /// The chat, short enough to read cheaply. The user's words are kept for longest.
    fn short(&self) -> String {
        if self.note {
            return format!("Summary: {}", ends(&self.messages[0].1, 4000));
        }
        let last = self.messages.iter().rposition(|(user, _)| !user);
        let mut parts = Vec::new();
        for (yours, claudes) in [(800, 400), (500, 200), (300, 0)] {
            parts = self
                .messages
                .iter()
                .enumerate()
                .filter_map(|(n, (user, text))| match user {
                    true => Some(format!("You: {}", clip(text, yours))),
                    false if Some(n) == last => Some(format!("Claude: {}", ends(text, 1800))),
                    false if claudes > 0 => Some(format!("Claude: {}", clip(text, claudes))),
                    false => None,
                })
                .collect();
            if size(&parts) <= READ {
                return parts.join("\n\n");
            }
        }
        // Still too long, so leave out the middle.
        let mut middle = parts.len() / 2;
        let mut gone = 0;
        while size(&parts) > READ && parts.len() > 2 {
            parts.remove(middle);
            gone += 1;
            middle = parts.len() / 2;
        }
        parts.insert(middle, format!("[{gone} messages left out]"));
        parts.join("\n\n")
    }
}

fn size(parts: &[String]) -> usize {
    parts.iter().map(|p| p.chars().count()).sum()
}

pub fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(text: &str, longest: usize) -> String {
    match text.char_indices().nth(longest) {
        Some((end, _)) => format!("{} […]", &text[..end]),
        None => text.to_string(),
    }
}

/// The start and the end of a long text.
fn ends(text: &str, longest: usize) -> String {
    let count = text.chars().count();
    if count <= longest {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - longest / 2).collect();
    format!("{} {tail}", clip(text, longest / 2))
}

/// Every chat in the archive, newest first.
fn chats(archive: &Path) -> Result<Vec<Chat>, String> {
    let root = archive.join("chats");
    let mut found: Vec<Chat> = map::list(&root)
        .iter()
        .flat_map(|tool| map::list(tool))
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .filter_map(|p| Chat::parse(&fs::read_to_string(p).ok()?))
        .filter(|c| {
            // Leave out chats that only ran one of Interchange's own commands.
            let first = c.messages.iter().find(|(user, _)| *user);
            c.note
                || first.is_some_and(|(_, text)| {
                    !text.starts_with("/interchange:")
                        && !text.contains("<command-name>/interchange:")
                })
        })
        .collect();
    if found.is_empty() {
        return Err(format!(
            "There are no saved chats in {}. Save some first with: interchange collect",
            root.display()
        ));
    }
    found.sort_by(|a, b| b.day().cmp(a.day()).then(a.id().cmp(b.id())));
    // The same chat can be saved twice, if it was moved. Keep the fuller copy.
    let mut best: BTreeMap<String, usize> = BTreeMap::new();
    for (n, chat) in found.iter().enumerate() {
        let kept = best.entry(chat.id().to_string()).or_insert(n);
        if found[*kept].messages.len() < chat.messages.len() {
            *kept = n;
        }
    }
    let keep: BTreeSet<usize> = best.into_values().collect();
    let mut n = 0;
    found.retain(|_| (keep.contains(&n), n += 1).0);
    Ok(found)
}

fn ledger(folder: &Path) -> Result<Map<String, Value>, String> {
    let Ok(text) = fs::read_to_string(folder.join(LEDGER)) else { return Ok(Map::new()) };
    serde_json::from_str(&text).map_err(|e| format!("{LEDGER} isn't valid JSON: {e}"))
}

/// Every branch file and its text.
fn branches(folder: &Path) -> Vec<(PathBuf, String)> {
    map::list(&folder.join("branches"))
        .iter()
        .flat_map(|station| map::list(station))
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .filter_map(|p| Some((p.clone(), fs::read_to_string(p).ok()?)))
        .collect()
}

#[derive(PartialEq)]
pub enum State {
    Waiting,
    /// Already looked at, but the chat went on afterwards.
    Continued,
    /// A daily run couldn't tell what it was about, so the user needs to be asked.
    Unsure,
    Settled,
}

pub fn state(chat: &Chat, ledger: &Map<String, Value>, files: &[(PathBuf, String)]) -> State {
    let Some(entry) = ledger.get(chat.id()) else {
        // A stop written by hand can name its chat too.
        let line = format!("\nchat: {}\n", chat.id());
        let link = format!("\nlink: {}\n", chat.get("link"));
        let by_hand = |t: &str| t.contains(&line) || link.len() > 8 && t.contains(&link);
        let known = files.iter().any(|(_, t)| by_hand(t));
        return if known { State::Settled } else { State::Waiting };
    };
    if entry["unsure"] == true {
        return State::Unsure;
    }
    let grown = chat.messages.len() as u64 > entry["messages"].as_u64().unwrap_or(0);
    // A stop that was edited or deleted belongs to the user now.
    let untouched = entry["stop"].as_str().is_none_or(|s| files.iter().any(|(_, t)| t.contains(s)));
    if grown && untouched { State::Continued } else { State::Settled }
}

/// List the chats that aren't on the map yet, with enough of each to judge it.
pub fn todo(folder: &Path, archive: &Path, limit: usize) -> Result<String, String> {
    let (chats, ledger, files) = (chats(archive)?, ledger(folder)?, branches(folder));
    let waiting: Vec<(&Chat, State)> = chats
        .iter()
        .map(|c| (c, state(c, &ledger, &files)))
        .filter(|(_, s)| *s != State::Settled)
        .collect();
    let shown = waiting.len().min(limit);
    let words: usize =
        waiting[..shown].iter().map(|(c, _)| c.short().split_whitespace().count()).sum();
    let mut out = format!(
        "{} of {} saved chats aren't on the map yet. Showing the newest {shown}.\n\
         Reading all {shown} in short form is about {} words.\n",
        waiting.len(),
        chats.len(),
        words.div_ceil(1000) * 1000,
    );
    for (chat, state) in &waiting[..shown] {
        let mut yours = chat.messages.iter().filter(|(user, _)| *user).map(|(_, t)| t);
        let first = match yours.next() {
            Some(text) => text,
            None => chat.messages.first().map_or("", |(_, t)| t),
        };
        let again = match state {
            State::Continued => ", continued since last time",
            State::Unsure => ", a daily run wasn't sure about this one",
            _ => "",
        };
        out += &format!(
            "\n{}\n  {}, {} messages, {}{again}\n  Starts: {}\n",
            chat.id(),
            chat.day(),
            chat.messages.len(),
            chat.source(),
            clip(first, 240)
        );
        if let Some(last) = yours.next_back() {
            out += &format!("  Last asked: {}\n", clip(last, 140));
        }
    }
    out += &match folder.join("map.json").exists() {
        true => format!("\nThe map so far:\n{}", map::outline(folder)?),
        false => "\nThere's no map yet.\n".to_string(),
    };
    let older = &waiting[shown..];
    if !folder.join("map.json").exists() && !older.is_empty() {
        out += "\nOlder chats, only to help plan the map:\n";
        for (chat, _) in older.iter().take(NAMES) {
            let first = chat.messages.iter().find(|(user, _)| *user).map_or("", |(_, t)| t);
            let name = if chat.get("title").is_empty() { first } else { chat.get("title") };
            out += &format!("- {}\n", clip(name, 70));
        }
    }
    Ok(out)
}

/// Print chats in short form, as many as fit.
pub fn read(archive: &Path, ids: &[&str]) -> Result<String, String> {
    let chats = chats(archive)?;
    let mut out = String::new();
    for (n, id) in ids.iter().enumerate() {
        let chat =
            chats.iter().find(|c| c.id() == *id).ok_or_else(|| format!("No saved chat {id}"))?;
        let page = chat.page();
        if n > 0 && out.len() + page.len() > PRINT {
            out += &format!("===== No room for these, so read them next: {}\n", ids[n..].join(" "));
            break;
        }
        out += &page;
    }
    Ok(out)
}

/// Text that fits on one line of a Markdown file.
fn line(v: &Value) -> String {
    squash(v.as_str().unwrap_or_default()).trim_start_matches(['#', ' ']).to_string()
}

/// A few paragraphs, with nothing that could start another stop.
fn paragraphs(v: &Value) -> String {
    v.as_str()
        .unwrap_or_default()
        .split("\n\n")
        .map(|p| squash(p).trim_start_matches(['#', ' ']).to_string())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// For comparing a quote with its chat.
fn plain(text: &str) -> String {
    squash(text).replace(['‘', '’'], "'").replace(['“', '”'], "\"").to_lowercase()
}

pub fn slug(name: &str) -> String {
    let dashed: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    match dashed.split_whitespace().collect::<Vec<_>>().join("-") {
        s if s.is_empty() => "branch".to_string(),
        s => s,
    }
}

/// The value of a detail such as `name:` in the top part of a file.
pub fn detail<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .skip(1)
        .take_while(|l| !l.starts_with("---"))
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
        .map(str::trim)
}

/// Add a stop in date order. Everything already in the file stays as it was.
pub fn insert(text: &str, stop: &str, day: &str) -> String {
    let later = text.match_indices("\n## ").map(|(n, _)| n + 1).find(|&n| {
        let stop = &text[n..];
        let date = stop.lines().skip(1).take_while(|l| l.contains(':'));
        date.filter_map(|l| l.strip_prefix("date:")).any(|d| d.trim() > day)
    });
    match later {
        Some(n) => format!("{}{stop}\n{}", &text[..n], &text[n..]),
        None => format!("{}\n\n{stop}", text.trim_end()),
    }
}

/// Files waiting to be written, so nothing is saved unless all of it is right.
struct Draft {
    files: BTreeMap<PathBuf, String>,
    problems: Vec<String>,
}

impl Draft {
    fn read(&self, path: &Path) -> Option<String> {
        self.files.get(path).cloned().or_else(|| fs::read_to_string(path).ok())
    }

    fn limit(&mut self, what: &str, text: &str, longest: usize) {
        let n = text.chars().count();
        if n == 0 {
            self.problems.push(format!("{what} is missing"));
        } else if n > longest {
            self.problems.push(format!("{what} is {n} characters long, and the most is {longest}"));
        }
    }

    /// Write everything, then check the whole map. Put it all back if the check fails.
    fn save(self, folder: &Path) -> Result<String, String> {
        if !self.problems.is_empty() {
            return Err(format!("Nothing was added.\n{}", self.problems.join("\n")));
        }
        let before: Vec<(&PathBuf, Option<Vec<u8>>)> =
            self.files.keys().map(|p| (p, fs::read(p).ok())).collect();
        let write = || -> Result<String, String> {
            for (path, text) in &self.files {
                fs::create_dir_all(path.parent().unwrap_or(folder))
                    .and_then(|()| fs::write(path, text))
                    .map_err(|e| format!("Can't write {}: {e}", path.display()))?;
            }
            map::build(folder).map(|m| m.summary)
        };
        write().map_err(|e| {
            for (path, old) in before {
                let _ = match old {
                    Some(old) => fs::write(path, old),
                    None => fs::remove_file(path),
                };
            }
            format!("Nothing was added.\n{e}")
        })
    }
}

/// Chats for a daily run: the newest that aren't on the map, and their text.
pub fn fresh(folder: &Path, archive: &Path, limit: usize) -> Result<(Vec<String>, String), String> {
    let (chats, ledger, files) = (chats(archive)?, ledger(folder)?, branches(folder));
    let new = chats
        .iter()
        .filter(|c| matches!(state(c, &ledger, &files), State::Waiting | State::Continued));
    Ok(new.take(limit).map(|c| (c.id().to_string(), c.page())).unzip())
}

/// A file name for a branch that nothing uses yet.
pub fn free(inside: &Path, name: &str, unused: impl Fn(&PathBuf) -> bool) -> PathBuf {
    (1..)
        .map(|n| if n == 1 { String::new() } else { format!("-{n}") })
        .map(|n| inside.join(format!("{}{n}.md", slug(name))))
        .find(unused)
        .expect("some number is free")
}

/// Add the draft Claude wrote, then delete it.
pub fn add(folder: &Path, archive: &Path) -> Result<String, String> {
    let draft = folder.join(DRAFT);
    let input = fs::read_to_string(&draft).map_err(|e| format!("{}: {e}", draft.display()))?;
    let input: Value =
        serde_json::from_str(&input).map_err(|e| format!("{DRAFT} isn't valid JSON: {e}"))?;
    let out = put(folder, archive, &input)?;
    let _ = fs::remove_file(draft);
    Ok(out)
}

/// Add lines, stations, stops and walks.
pub fn put(folder: &Path, archive: &Path, input: &Value) -> Result<String, String> {
    let (chats, mut ledger, files) = (chats(archive)?, ledger(folder)?, branches(folder));
    let today = map::date(map::today());
    let items = |key: &str| input[key].as_array().cloned().unwrap_or_default();
    let mut d = Draft { files: BTreeMap::new(), problems: Vec::new() };
    let config = folder.join("map.json");
    let new_map = !config.exists();
    if !new_map {
        map::build(folder).map_err(|e| format!("Fix the map first:\n{e}"))?;
    }
    let station = |id: &str| folder.join("stations").join(format!("{id}.md"));

    // Lines and stations.
    if new_map || !items("lines").is_empty() || !items("stations").is_empty() {
        let mut map: Value = match fs::read_to_string(&config) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string())?,
            Err(_) => json!({"title": "Idea map", "lines": []}),
        };
        let mut lines = map["lines"].as_array().cloned().unwrap_or_default();
        for l in items("lines") {
            let name = line(&l["name"]);
            d.limit("A line's name", &name, 20);
            d.limit(&format!("The question for the {name} line"), &line(&l["question"]), 80);
            if lines.iter().any(|old| line(&old["name"]) == name) {
                d.problems.push(format!("There's already a line called {name}"));
            }
            let question = line(&l["question"]);
            lines.push(json!({"name": name, "question": question, "stations": []}));
        }
        if lines.len() > MAX_LINES {
            d.problems.push(format!("A map can have {MAX_LINES} lines at most"));
        }
        for s in items("stations") {
            let (id, name) = (line(&s["id"]), line(&s["name"]));
            d.limit(&format!("The name of station '{id}'"), &name, 28);
            d.limit(&format!("The claim of station '{id}'"), &line(&s["claim"]), 100);
            if id != slug(&id) {
                d.problems.push(format!("Station id '{id}' can only use a-z, 0-9 and -"));
                continue;
            }
            if d.read(&station(&id)).is_some() {
                d.problems.push(format!("There's already a station '{id}'"));
                continue;
            }
            // One line, or a list of them for a place to change.
            let on = match &s["line"] {
                Value::Array(list) => list.iter().map(line).collect(),
                one => vec![line(one)],
            };
            for on in on {
                match lines.iter_mut().find(|l| line(&l["name"]) == on) {
                    Some(l) => match l["stations"].as_array_mut() {
                        Some(list) => list.push(json!(id)),
                        None => l["stations"] = json!([id]),
                    },
                    None => {
                        d.problems.push(format!("Station '{id}': there's no line called '{on}'"));
                    }
                }
            }
            let claim = line(&s["claim"]);
            let text = format!(
                "---\nname: {name}\nclaim: {claim}\nstatus: planned\nadded: {today}\n---\n"
            );
            d.files.insert(station(&id), text);
        }
        let ids: BTreeSet<String> = lines
            .iter()
            .flat_map(|l| l["stations"].as_array().into_iter().flatten().map(line))
            .collect();
        if ids.len() > MAX_STATIONS {
            d.problems.push(format!(
                "A map can have {MAX_STATIONS} stations at most, so use the closest one instead"
            ));
        }
        map["lines"] = json!(lines);
        let text = serde_json::to_string_pretty(&map).unwrap_or_default() + "\n";
        d.files.insert(config, text);
    }

    // Stops, one for each chat.
    let (mut added, mut updated, mut skipped) = (0, 0, 0);
    let (mut kept, mut used) = (Vec::new(), BTreeSet::new());
    for s in items("stops") {
        let id = line(&s["chat"]);
        let Some(chat) = chats.iter().find(|c| c.id() == id) else {
            d.problems.push(format!("There's no saved chat '{id}'"));
            continue;
        };
        if !used.insert(id.clone()) {
            d.problems.push(format!("{id}: use one stop for each chat"));
            continue;
        }
        let was = state(chat, &ledger, &files);
        if was == State::Settled {
            d.problems
                .push(format!("{id}: this chat is already on the map, or was removed from it"));
            continue;
        }
        let (name, claim, about) = (line(&s["name"]), line(&s["claim"]), paragraphs(&s["about"]));
        d.limit(&format!("{id}: 'name'"), &name, 40);
        d.limit(&format!("{id}: 'claim'"), &claim, 140);
        d.limit(&format!("{id}: 'about'"), &about, 550);
        let quote = line(&s["quote"]);
        d.limit(&format!("{id}: 'quote'"), &quote, 200);
        let said = |user: bool| {
            chat.messages.iter().any(|(u, t)| *u == user && plain(t).contains(&plain(&quote)))
        };
        if quote.chars().count() < 12 || !(said(true) || said(false)) {
            d.problems.push(format!("{id}: that quote isn't in the chat, word for word"));
        }
        let who = match said(true) {
            _ if chat.note => "Summary",
            true => "You",
            false => "Claude",
        };
        let mut stop = format!("## {name}\n");
        for (key, value) in [
            ("date", chat.day()),
            ("source", &chat.source()),
            ("link", chat.get("link")),
            ("chat", &id),
            ("added", &today),
            ("quote", &format!("{who}: {quote}")),
        ] {
            if !value.is_empty() {
                stop += &format!("{key}: {value}\n");
            }
        }
        stop += &format!("\n{claim}\n\n{about}\n");

        // A chat that went on keeps its place. Its old stop is replaced.
        let old = ledger.get(&id).and_then(|e| e["stop"].as_str()).map(str::to_string);
        let place = old.as_ref().and_then(|old| {
            let (path, _) = files.iter().find(|(_, t)| t.contains(old.as_str()))?;
            let text = d.read(path)?.replacen(old.as_str(), "", 1);
            Some((path.clone(), text))
        });
        let (path, text) = if let Some((path, text)) = place {
            updated += 1;
            // Leave one blank line where the old stop was.
            (path, text.replace("\n\n\n", "\n\n"))
        } else {
            added += 1;
            let (at, branch) = (line(&s["station"]), line(&s["branch"]));
            d.limit(&format!("{id}: 'branch'"), &branch, 32);
            if at != slug(&at) || d.read(&station(&at)).is_none() {
                d.problems.push(format!("{id}: there's no station '{at}'"));
                continue;
            }
            if detail(&d.read(&station(&at)).unwrap_or_default(), "archived").is_some() {
                d.problems.push(format!("{id}: the user archived station '{at}'"));
                continue;
            }
            let inside = folder.join("branches").join(&at);
            let mut paths = map::list(&inside);
            paths.extend(d.files.keys().filter(|p| p.starts_with(&inside)).cloned());
            let same = paths.into_iter().find(|p| {
                let text = d.read(p).unwrap_or_default();
                detail(&text, "name").is_some_and(|n| n.eq_ignore_ascii_case(&branch))
            });
            match same {
                Some(path) => {
                    let text = d.read(&path).unwrap_or_default();
                    (path, text)
                }
                None => {
                    let path = free(&inside, &branch, |p| d.read(p).is_none());
                    (path, format!("---\nname: {branch}\n---\n"))
                }
            }
        };
        // Fill in what the branch doesn't say yet. What it does say might be the user's own.
        let mut text = text;
        for key in ["status", "stuck", "next"] {
            let value = line(&s[key]);
            if value.is_empty() || detail(&text, key) == Some(&value) {
                continue;
            }
            match detail(&text, key) {
                Some(now) if !now.is_empty() => kept.push(format!(
                    "{} already says \"{key}: {now}\", so it wasn't changed to \"{value}\"",
                    path.strip_prefix(folder).unwrap_or(&path).display()
                )),
                _ => {
                    let first = text.find('\n').map_or(0, |n| n + 1);
                    let end = first + text[first..].find("---").unwrap_or(0);
                    text.insert_str(end, &format!("{key}: {value}\n"));
                }
            }
        }
        d.files.insert(path, insert(&text, &stop, chat.day()));
        ledger.insert(id, json!({"messages": chat.messages.len(), "stop": stop}));
    }

    let asides = ["skip", "unsure"].map(|k| items(k).into_iter().map(move |v| (k, v)));
    for (why, id) in asides.into_iter().flatten().map(|(k, v)| (k, line(&v))) {
        let Some(chat) = chats.iter().find(|c| c.id() == id) else {
            d.problems.push(format!("There's no saved chat '{id}'"));
            continue;
        };
        if !used.insert(id.clone()) {
            d.problems.push(format!("{id}: is listed twice"));
            continue;
        }
        skipped += usize::from(why == "skip");
        // A chat that's already on the map stays there.
        let stop = ledger.get(&id).map_or(Value::Null, |e| e["stop"].clone());
        let mut entry = json!({"messages": chat.messages.len(), "stop": stop});
        if why == "unsure" && stop.is_null() {
            entry["unsure"] = json!(true);
        }
        ledger.insert(id, entry);
    }

    for w in items("walks") {
        let (from, to, why) = (line(&w["from"]), line(&w["to"]), line(&w["why"]));
        d.limit(&format!("The reason to walk from '{from}' to '{to}'"), &why, 100);
        let path = station(&from);
        match d.read(&path).filter(|_| from == slug(&from)) {
            Some(text) => {
                let first = text.find('\n').map_or(0, |n| n + 1);
                let end = first + text[first..].find("---").unwrap_or(0);
                let text = format!("{}walk: {to} | {why}\n{}", &text[..end], &text[end..]);
                d.files.insert(path, text);
            }
            None => d.problems.push(format!("A walk starts at '{from}', which isn't a station")),
        }
    }

    let text = serde_json::to_string_pretty(&ledger).unwrap_or_default() + "\n";
    d.files.insert(folder.join(LEDGER), text);
    let summary = d.save(folder)?;
    let mut out = format!(
        "Added {added} stops, updated {updated} and skipped {skipped} chats. The map now has {summary}.\n"
    );
    for note in kept {
        out += &format!("Kept: {note}.\n");
    }
    Ok(out)
}
