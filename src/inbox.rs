//! Bring in chats and notes that other apps leave in a folder. It can be any
//! folder on this computer, including one that Drive, Dropbox or Obsidian
//! keeps in sync, or the address of a Git repo.

use crate::index::{slug, squash};
use crate::{map, redact::redact};
use regex::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

/// Bigger than this isn't a note.
const LONGEST: u64 = 1024 * 1024;

static APP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^https://claude\.ai/chat/([0-9a-f]{8}-[0-9a-f-]{27})$").unwrap());
static TURN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^## You\n\n").unwrap());
static DAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\d").unwrap());

type Details = BTreeMap<String, String>;

/// One thing to go in the archive.
struct Note {
    details: Details,
    name: String,
    text: String,
}

pub fn collect(source: &str, archive: &Path) -> Result<String, String> {
    let mut warning = String::new();
    let folder = if repo(source) {
        let copy = archive.join("inbox-repos").join(slug(source));
        if let Err(e) = fetch(source, &copy) {
            if !copy.exists() {
                return Err(e);
            }
            warning = format!(" {e} Used the copy from last time.");
        }
        copy
    } else {
        crate::expand(source)
    };
    if !folder.is_dir() {
        return Err(format!("There's no inbox folder at {}", folder.display()));
    }
    let (mut files, mut docs) = (Vec::new(), 0);
    find(&folder, &mut files, &mut docs);
    let (mut saved, mut removed) = (0, 0);
    for file in &files {
        let Ok(text) = fs::read_to_string(file) else { continue };
        for note in notes(&text.replace("\r\n", "\n"), file) {
            removed += save(note, archive).map_err(|e| format!("{}: {e}", archive.display()))?;
            saved += 1;
        }
    }
    if docs > 0 {
        warning +=
            &format!(" Skipped {docs} Google Docs, because only Markdown files can be read.");
    }
    Ok(format!("Saved {saved} from the inbox and removed {removed} likely secrets.{warning}"))
}

pub fn repo(source: &str) -> bool {
    ["https://", "http://", "ssh://", "git@"].iter().any(|s| source.starts_with(s))
}

/// Get a repo's latest files, using the login Git already has.
fn fetch(address: &str, copy: &Path) -> Result<(), String> {
    let mut git = Command::new("git");
    if copy.exists() {
        git.arg("-C").arg(copy).args(["pull", "--quiet", "--ff-only"]);
    } else {
        git.args(["clone", "--quiet", "--depth", "1", "--", address]).arg(copy);
    }
    git.env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null()).stdout(Stdio::null());
    let out = git.output().map_err(|e| format!("Can't run git: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    Err(format!("Git couldn't get the inbox: {}", squash(&said)))
}

fn find(folder: &Path, files: &mut Vec<PathBuf>, docs: &mut usize) {
    for path in map::list(folder) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        // Hidden folders hold settings, such as .git and .obsidian.
        if name.starts_with('.') || path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            find(&path, files, docs);
        } else if name.ends_with(".gdoc") {
            *docs += 1;
        } else if name.ends_with(".md")
            && name != "readme.md"
            && fs::metadata(&path).is_ok_and(|m| m.len() <= LONGEST)
        {
            files.push(path);
        }
    }
}

/// `key: value` lines, until one that isn't.
fn details(text: &str) -> (Details, &str) {
    let mut found = Details::new();
    let mut rest = text;
    while let Some((key, value)) = rest.lines().next().and_then(|l| l.split_once(':')) {
        if !["date", "source", "link", "quote"].contains(&key) {
            break;
        }
        found.insert(key.to_string(), value.trim().to_string());
        rest = rest.split_once('\n').map_or("", |(_, r)| r);
    }
    (found, rest)
}

/// A file is a whole chat, several summaries under their own headings, or one note.
fn notes(text: &str, file: &Path) -> Vec<Note> {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let (head, body) =
        text.strip_prefix("---\n").and_then(|t| t.split_once("\n---\n")).unwrap_or(("", text));
    let mut about: Details = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches('"').to_string()))
        .collect();
    if !about.get("date").is_some_and(|d| map::day(d).is_some()) {
        let named = DAY.find(&stem).map(|d| d.as_str().to_string());
        let day = named.filter(|d| map::day(d).is_some()).unwrap_or_else(|| {
            let time = fs::metadata(file).and_then(|m| m.modified()).ok();
            let since = time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            map::date(since.map_or(map::today(), |s| (s.as_secs() / 86_400) as i64))
        });
        about.insert("date".to_string(), day);
    }
    if TURN.is_match(body) {
        about.insert("whole".to_string(), "yes".to_string());
        let name = about.get("title").cloned().unwrap_or(stem);
        return vec![Note { details: about, name, text: body.to_string() }];
    }
    let several: Vec<Note> = format!("\n{body}")
        .split("\n## ")
        .skip(1)
        .filter_map(|part| {
            let (name, rest) = part.split_once('\n')?;
            let (own, text) = details(rest);
            if own.is_empty() || text.trim().is_empty() {
                return None;
            }
            let mut all = about.clone();
            all.extend(own);
            Some(Note { details: all, name: name.trim().to_string(), text: text.to_string() })
        })
        .collect();
    if !several.is_empty() || body.trim().is_empty() {
        return several;
    }
    let name = about.get("title").cloned().unwrap_or(stem);
    vec![Note { details: about, name, text: body.to_string() }]
}

fn save(note: Note, archive: &Path) -> std::io::Result<usize> {
    let get = |key: &str| note.details.get(key).map_or("", String::as_str);
    let (name, a) = redact(&squash(&note.name));
    let (text, b) = redact(note.text.trim());
    let (quote, c) = redact(&squash(get("quote")));
    let link = Some(get("link")).filter(|l| l.starts_with("https://") || l.starts_with("http://"));
    let day = Some(get("date")).filter(|d| map::day(d).is_some()).unwrap_or_default();
    // A Claude app chat keeps its own id, so a later export won't add it twice.
    let id = match link.and_then(|l| APP.captures(l)) {
        Some(chat) => chat[1].to_string(),
        None => {
            let own = if get("session").is_empty() { &name } else { get("session") };
            let id: String = slug(own).chars().take(80).collect();
            format!("inbox-{id}")
        }
    };
    let source = squash(get("source"));
    let source = if source.is_empty() { "Inbox" } else { &source };
    let mut page = format!("---\ntool: {source}\nsession: {id}\ndate: {day}\nlast: {day}\n");
    page += &format!("title: {name}\n");
    if let Some(link) = link {
        page += &format!("link: {}\n", squash(link));
    }
    page += "---\n\n";
    if get("whole").is_empty() {
        // Only a whole chat has turns. In a note, a heading is just text.
        let lines = text.lines().map(|l| l.trim_start_matches('#').trim_start());
        page += &format!("## Note\n\n{}\n", lines.collect::<Vec<_>>().join("\n"));
        if !quote.is_empty() {
            page += &format!("\nQuote: {quote}\n");
        }
    } else {
        page += &format!("{text}\n");
    }
    let folder = archive.join("chats").join("inbox");
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{id}.md"));
    if fs::read_to_string(&path).is_ok_and(|old| old == page) {
        return Ok(0);
    }
    fs::write(folder.join(format!("{id}.tmp")), page)?;
    fs::rename(folder.join(format!("{id}.tmp")), path)?;
    Ok(a + b + c)
}
