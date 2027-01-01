//! Changes the user makes from the map itself: move, archive, restore and undo.

use crate::index::{self, detail};
use crate::map;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// What each changed file held before and after, or None for no file.
pub type Undo = Vec<(PathBuf, Option<String>, Option<String>)>;

const CHANGED: &str = "Your files have changed since this page opened. Reload it and try again.";

/// A branch file: its details, then each stop.
struct Parts {
    head: String,
    stops: Vec<String>,
    windows: bool,
}

impl Parts {
    fn read(path: &Path) -> Result<Parts, String> {
        let text = fs::read_to_string(path).map_err(|_| CHANGED)?;
        let windows = text.contains("\r\n");
        let text = text.replace("\r\n", "\n");
        let end = text.find("\n---").map_or(0, |n| n + 1);
        let mut starts: Vec<usize> =
            text[end..].match_indices("\n## ").map(|(n, _)| end + n + 1).collect();
        let head = text[..*starts.first().unwrap_or(&text.len())].trim_end().to_string();
        starts.push(text.len());
        let stops = starts.windows(2).map(|w| text[w[0]..w[1]].trim_end().to_string()).collect();
        Ok(Parts { head, stops, windows })
    }

    fn text(&self) -> String {
        let all: Vec<&str> =
            [&self.head].into_iter().chain(&self.stops).map(String::as_str).collect();
        ending(all.join("\n\n") + "\n", self.windows)
    }

    /// The stop the page means, if it's still where the page thinks it is.
    fn stop(&self, n: &Value, name: &Value) -> Result<usize, String> {
        let n = n.as_u64().unwrap_or(u64::MAX) as usize;
        let same = self.stops.get(n).is_some_and(|s| {
            s.lines().next().and_then(|l| l.strip_prefix("## ")).map(str::trim) == name.as_str()
        });
        if same { Ok(n) } else { Err(CHANGED.to_string()) }
    }
}

fn ending(text: String, windows: bool) -> String {
    if windows { text.replace('\n', "\r\n") } else { text }
}

/// A name that can only be a file inside the folder.
fn safe(v: &Value) -> Result<&str, String> {
    let name = v.as_str().unwrap_or_default();
    let fine = !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':', '\0']);
    if fine { Ok(name) } else { Err("That isn't a place on the map.".to_string()) }
}

/// Make one change, then check the whole map. Nothing changes if the check fails.
pub fn apply(folder: &Path, ask: &Value) -> Result<Undo, String> {
    let mut files: BTreeMap<PathBuf, Option<String>> = BTreeMap::new();
    let id = safe(&ask["station"])?;
    let archive = match ask["do"].as_str() {
        Some("archive") => true,
        Some("restore") => false,
        Some("move") => {
            shift(folder, ask, id, &mut files)?;
            return save(folder, files);
        }
        _ => return Err("Interchange doesn't know that change.".to_string()),
    };
    if ask["branch"].is_null() {
        let path = folder.join("stations").join(format!("{id}.md"));
        let text = fs::read_to_string(&path).map_err(|_| CHANGED)?;
        let windows = text.contains("\r\n");
        let text = text.replace("\r\n", "\n");
        let mut text = without(&text, text.find("\n---").unwrap_or(0));
        if archive {
            let end = text.find("\n---").ok_or(CHANGED)? + 1;
            text.insert_str(end, &format!("archived: {}\n", map::date(map::today())));
        }
        files.insert(path, Some(ending(text, windows)));
    } else {
        let path = branch(folder, id, safe(&ask["branch"])?);
        let mut parts = Parts::read(&path)?;
        let n = parts.stop(&ask["n"], &ask["name"])?;
        let stop = &parts.stops[n];
        let mut stop = without(stop, stop.find("\n\n").unwrap_or(stop.len()));
        if archive {
            let end = stop.find('\n').map_or(stop.len(), |n| n + 1);
            stop.insert_str(end, &format!("archived: {}\n", map::date(map::today())));
        }
        parts.stops[n] = stop;
        files.insert(path, Some(parts.text()));
    }
    save(folder, files)
}

/// The text without an `archived:` line in its first `end` bytes.
fn without(text: &str, end: usize) -> String {
    let (head, rest) = text.split_at(end);
    let keep = head.split_inclusive('\n').filter(|l| !l.starts_with("archived:"));
    keep.collect::<String>() + rest
}

fn branch(folder: &Path, station: &str, name: &str) -> PathBuf {
    folder.join("branches").join(station).join(format!("{name}.md"))
}

/// Move a stop to another branch, or to a new one.
fn shift(
    folder: &Path,
    ask: &Value,
    id: &str,
    files: &mut BTreeMap<PathBuf, Option<String>>,
) -> Result<(), String> {
    let from = branch(folder, id, safe(&ask["branch"])?);
    let mut parts = Parts::read(&from)?;
    let n = parts.stop(&ask["n"], &ask["name"])?;
    let to = safe(&ask["to"])?;
    let station = fs::read_to_string(folder.join("stations").join(format!("{to}.md")));
    if detail(&station.map_err(|_| CHANGED)?, "archived").is_some() {
        return Err("That station is archived.".to_string());
    }
    let stop = parts.stops.remove(n);
    let last = parts.stops.is_empty();
    let day = stop
        .lines()
        .skip(1)
        .take_while(|l| l.contains(':'))
        .find_map(|l| l.strip_prefix("date:"))
        .map_or(String::new(), |d| d.trim().to_string());

    if !ask["toBranch"].is_null() {
        let path = branch(folder, to, safe(&ask["toBranch"])?);
        if path == from {
            return Err("It's already on that branch.".to_string());
        }
        let text = fs::read_to_string(&path).map_err(|_| CHANGED)?;
        let windows = text.contains("\r\n");
        let text = index::insert(&text.replace("\r\n", "\n"), &(stop + "\n"), &day);
        files.insert(path, Some(ending(text, windows)));
    } else {
        let taken: Vec<String> = map::list(&folder.join("branches").join(to))
            .iter()
            .filter_map(|p| fs::read_to_string(p).ok())
            .filter_map(|t| detail(&t, "name").map(str::to_lowercase))
            .collect();
        // Keep the old branch's name, unless that station already has it.
        let old = detail(&parts.head, "name").unwrap_or_default().to_string();
        let name = [old.as_str(), ask["name"].as_str().unwrap_or_default()]
            .into_iter()
            .find(|n| !n.is_empty() && !taken.contains(&n.to_lowercase()))
            .ok_or("There's already a branch with that name. Choose it from the list instead.")?;
        let path = index::free(&folder.join("branches").join(to), name, |p| !p.exists());
        // A branch that moves with its only stop keeps its details.
        let head = if last && name == old {
            parts.head.clone()
        } else {
            format!("---\nname: {name}\n---")
        };
        let new = Parts { head, stops: vec![stop], windows: parts.windows };
        files.insert(path, Some(new.text()));
    }
    files.insert(from, if last { None } else { Some(parts.text()) });
    Ok(())
}

fn write(path: &Path, text: &Option<String>) -> Result<(), String> {
    let done = match text {
        Some(text) => {
            fs::create_dir_all(path.parent().unwrap_or(path)).and_then(|()| fs::write(path, text))
        }
        None if path.exists() => fs::remove_file(path),
        None => Ok(()),
    };
    done.map_err(|e| format!("Can't change {}: {e}", path.display()))
}

fn save(folder: &Path, files: BTreeMap<PathBuf, Option<String>>) -> Result<Undo, String> {
    let undo: Undo = files
        .into_iter()
        .map(|(path, text)| (path.clone(), fs::read_to_string(path).ok(), text))
        .collect();
    let all = || -> Result<(), String> {
        undo.iter().try_for_each(|(path, _, text)| write(path, text))?;
        match map::build(folder)?.stations {
            0 => Err("That's the last station on the map, so it has to stay.".to_string()),
            _ => Ok(()),
        }
    };
    all().inspect_err(|_| {
        for (path, old, _) in &undo {
            let _ = write(path, old);
        }
    })?;
    Ok(undo)
}

/// Put back what the last change did, unless something else has changed since.
pub fn undo(last: &Undo) -> Result<(), String> {
    if last.iter().any(|(path, _, now)| fs::read_to_string(path).ok() != *now) {
        return Err(CHANGED.to_string());
    }
    last.iter().try_for_each(|(path, old, _)| write(path, old))
}
