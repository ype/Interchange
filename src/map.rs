//! Read a folder of ideas, check it, and draw it as a map.

use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const TEMPLATE: &str = include_str!("../template.html");
const MAX_WALKS: usize = 2;
/// An unfinished branch with no chats for this many days has gone quiet.
const QUIET_AFTER: u64 = 30;
/// Line colours, for light and dark pages.
const PALETTE: [[&str; 2]; 8] = [
    ["#e5a3a3", "#e8adad"], // rose
    ["#93c4a0", "#9fcfab"], // sage
    ["#93bbe0", "#a0c4e6"], // sky
    ["#e6c77f", "#ebd193"], // butter
    ["#bba7dc", "#c6b5e4"], // lavender
    ["#ebb48f", "#eebd9c"], // peach
    ["#86c7c1", "#94d0ca"], // seafoam
    ["#aeb6c4", "#b8c0ce"], // mist
];

pub struct Map {
    pub page: String,
    pub stations: usize,
    pub summary: String,
}

#[derive(Default)]
struct Station {
    details: BTreeMap<String, String>,
    about: String,
    at: Option<(f64, f64)>,
    walks: Vec<(String, String)>,
    /// Each time this came up: where, what was tried, and a link to the chat.
    seen: Vec<[String; 3]>,
    lines: Vec<usize>,
    branches: Vec<Branch>,
}

/// One attempt at something: a project, or a run of chats that led somewhere.
struct Branch {
    details: BTreeMap<String, String>,
    stops: Vec<Stop>,
    /// The name of its file, without .md.
    file: String,
}

/// An idea from one chat.
#[derive(Default)]
struct Stop {
    details: BTreeMap<String, String>,
    claim: String,
    about: String,
    /// Its place in the file, counting archived ones.
    n: usize,
}

impl Branch {
    /// A branch file starts like a station. Then each `## Name` is a stop.
    fn parse(text: &str) -> Result<Branch, String> {
        let Station { details, about, .. } = Station::parse(text)?;
        let mut stops = Vec::new();
        for part in format!("\n{about}").split("\n## ").skip(1) {
            let mut lines = part.lines().peekable();
            let mut stop = Stop { n: stops.len(), ..Default::default() };
            let name = lines.next().unwrap_or_default().trim().to_string();
            stop.details.insert("name".to_string(), name);
            while let Some((key, value)) = lines.peek().and_then(|l| l.split_once(':')) {
                if !["date", "source", "link", "chat", "added", "quote", "archived"].contains(&key)
                {
                    break;
                }
                stop.details.insert(key.to_string(), value.trim().to_string());
                lines.next();
            }
            let body = lines.collect::<Vec<_>>().join("\n");
            let (claim, about) = body.trim().split_once("\n\n").unwrap_or((body.trim(), ""));
            stop.claim = claim.replace('\n', " ").trim().to_string();
            stop.about = about.trim().to_string();
            stops.push(stop);
        }
        Ok(Branch { details, stops, file: String::new() })
    }

    fn check(&self, lines: &[Line]) -> Vec<String> {
        let mut problems = Vec::new();
        if get(&self.details, "name").is_empty() {
            problems.push("missing 'name'".to_string());
        }
        if !["", "open", "parked", "done"].contains(&get(&self.details, "status")) {
            problems.push("'status' can be open, parked or done".to_string());
        }
        let line = get(&self.details, "line");
        if !line.is_empty() && !lines.iter().any(|l| l.name == line) {
            problems.push(format!("there's no line called '{line}'"));
        }
        if self.stops.is_empty() {
            problems.push("needs at least one idea, starting with ## and its name".to_string());
        }
        for stop in &self.stops {
            let name = get(&stop.details, "name");
            if name.is_empty() || stop.claim.is_empty() {
                problems.push(format!("the idea '{name}' needs a name and a sentence under it"));
            }
            if !web(get(&stop.details, "link")) {
                problems.push(LINK.to_string());
            }
            for date in [get(&stop.details, "date"), get(&stop.details, "added")] {
                if !date.is_empty() && day(date).is_none() {
                    problems.push("a date should look like 2026-03-14".to_string());
                }
            }
        }
        problems
    }

    /// The day of the latest chat, if any stop has a date.
    fn last(&self) -> Option<&str> {
        self.stops.iter().map(|s| get(&s.details, "date")).filter(|d| !d.is_empty()).max()
    }

    /// Only the file can say parked or done. Everything else is still open.
    fn status(&self) -> &str {
        match get(&self.details, "status") {
            "" => "open",
            status => status,
        }
    }
}

const LINK: &str = "a link must start with http:// or https://";

fn web(link: &str) -> bool {
    link.is_empty() || link.starts_with("https://") || link.starts_with("http://")
}

fn get<'a>(details: &'a BTreeMap<String, String>, key: &str) -> &'a str {
    details.get(key).map_or("", String::as_str)
}

/// Days since 1970 for a date like 2026-03-14.
pub fn day(date: &str) -> Option<i64> {
    let parts: Vec<i64> = date.split('-').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let &[y, m, d] = parts.as_slice() else { return None };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let longest = match m {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if date.len() != 10 || !(1970..=9999).contains(&y) || !(1..=longest).contains(&d) {
        return None;
    }
    // Count from March, so a leap day falls at the end of the year.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    Some(y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468)
}

pub fn today() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| (t.as_secs() / 86_400) as i64)
}

/// The opposite of `day`.
pub fn date(day: i64) -> String {
    let days = day + 719_468;
    let era = days / 146_097;
    let d = days % 146_097;
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let d = d - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let (year, month) = if m < 10 { (y, m + 3) } else { (y + 1, m - 9) };
    format!("{:04}-{month:02}-{:02}", year + era * 400, d - (153 * m + 2) / 5 + 1)
}

impl Station {
    fn get(&self, key: &str) -> &str {
        get(&self.details, key)
    }

    /// Read `key: value` lines between --- markers, then the body.
    fn parse(text: &str) -> Result<Station, String> {
        let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        let (head, body) = text
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---"))
            .filter(|(_, body)| body.is_empty() || body.starts_with('\n'))
            .ok_or("must start with details between two --- lines")?;
        let mut s = Station { about: body.trim().to_string(), ..Default::default() };
        for line in head.lines().filter(|l| !l.trim().is_empty()) {
            let (key, value) =
                line.split_once(':').ok_or_else(|| format!("can't read the line \"{line}\""))?;
            let (key, value) = (key.trim(), value.trim());
            match key {
                "walk" => {
                    let (to, why) = value.split_once('|').unwrap_or((value, ""));
                    s.walks.push((to.trim().to_string(), why.trim().to_string()));
                }
                "seen" => {
                    let mut parts = value.splitn(3, '|').map(|p| p.trim().to_string());
                    s.seen.push(std::array::from_fn(|_| parts.next().unwrap_or_default()));
                }
                "at" => {
                    let number =
                        |t: &str| t.trim().parse().ok().filter(|n: &f64| *n >= 0.0 && *n < 1000.0);
                    let at =
                        value.split_once(',').and_then(|(c, r)| Some((number(c)?, number(r)?)));
                    s.at = Some(at.ok_or("'at' should look like 2,1")?);
                }
                _ => {
                    s.details.insert(key.to_string(), value.to_string());
                }
            }
        }
        Ok(s)
    }
}

struct Line {
    name: String,
    question: String,
    color: Value,
    stations: Vec<String>,
}

/// Everything in a folder, in name order. Empty if there's no such folder.
pub fn list(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> =
        fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    paths.sort();
    paths
}

fn markdown(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "md")
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// The last is everything archived, for the page to find and restore.
type Ideas = (Value, Vec<Line>, BTreeMap<String, Station>, Vec<Value>);

/// Read and check a folder. A planned station has no chats yet, so it's left out unless `all`.
fn load(folder: &Path, all: bool) -> Result<Ideas, String> {
    let config = fs::read_to_string(folder.join("map.json"))
        .map_err(|_| format!("No map.json in {}", folder.display()))?;
    let config: Value =
        serde_json::from_str(&config).map_err(|e| format!("map.json isn't valid JSON: {e}"))?;
    let mut problems = Vec::new();

    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut lines: Vec<Line> = config["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(n, l)| Line {
            name: text(&l["name"]),
            question: text(&l["question"]),
            color: match &l["color"] {
                Value::Array(c) if c.len() == 2 => l["color"].clone(),
                Value::String(c) => json!([c, c]),
                _ => json!(PALETTE[n % PALETTE.len()]),
            },
            stations: l["stations"].as_array().into_iter().flatten().map(text).collect(),
        })
        .collect();
    if !config["quiet_after"].is_null() && config["quiet_after"].as_u64().is_none() {
        problems.push("map.json: 'quiet_after' should be a number of days".to_string());
    }
    if lines.is_empty() {
        problems.push("map.json has no lines".to_string());
    }

    let mut stations = BTreeMap::new();
    for path in list(&folder.join("stations")).iter().filter(|p| markdown(p)) {
        let id = stem(path);
        let read = fs::read_to_string(path).map_err(|e| e.to_string());
        match read.and_then(|t| Station::parse(&t)) {
            Ok(s) => {
                stations.insert(id, s);
            }
            Err(e) => problems.push(format!("{id}.md: {e}")),
        }
    }
    for inner in list(&folder.join("branches")).iter().filter(|p| p.is_dir()) {
        let id = stem(inner);
        for path in list(inner).iter().filter(|p| markdown(p)) {
            let file = format!("branches/{id}/{}.md", stem(path));
            let Some(station) = stations.get_mut(&id) else {
                problems.push(format!("{file}: there's no file stations/{id}.md"));
                continue;
            };
            let read = fs::read_to_string(path).map_err(|e| e.to_string());
            match read.and_then(|t| Branch::parse(&t)) {
                Ok(mut b) => {
                    b.file = stem(path);
                    problems.extend(b.check(&lines).iter().map(|p| format!("{file}: {p}")));
                    station.branches.push(b);
                }
                Err(e) => problems.push(format!("{file}: {e}")),
            }
        }
    }

    let mut archived = Vec::new();
    for (id, s) in &mut stations {
        let gone = !s.get("archived").is_empty();
        if gone {
            archived.push(json!({"station": id, "name": s.get("name"), "claim": s.get("claim"),
                "about": s.about, "ideas": s.branches.iter().map(|b| b.stops.len()).sum::<usize>()}));
        }
        let name = s.get("name").to_string();
        for b in &mut s.branches {
            b.stops.retain(|t| {
                let stays = get(&t.details, "archived").is_empty();
                if !stays && !gone {
                    archived.push(json!({"station": id, "branch": b.file, "n": t.n, "in": name,
                        "name": get(&t.details, "name"), "claim": t.claim, "about": t.about}));
                }
                stays
            });
        }
        s.branches.retain(|b| !b.stops.is_empty());
    }

    // Archived stations, and planned ones with no chats yet, aren't drawn.
    let planned: Vec<String> = stations
        .iter()
        .filter(|(_, s)| {
            !all && (!s.get("archived").is_empty()
                || s.get("status") == "planned" && s.branches.is_empty())
        })
        .map(|(id, _)| id.clone())
        .collect();
    stations.retain(|id, _| !planned.contains(id));
    for s in stations.values_mut() {
        s.walks.retain(|(to, _)| !planned.contains(to));
    }
    lines.retain_mut(|l| {
        let before = l.stations.len();
        l.stations.retain(|id| !planned.contains(id));
        l.stations.len() == before || !l.stations.is_empty()
    });

    for (id, s) in &mut stations {
        if !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            problems.push(format!("{id}.md: use only a-z, 0-9 and - in file names"));
        }
        for key in ["name", "claim"] {
            if s.get(key).is_empty() {
                problems.push(format!("{id}.md: missing '{key}'"));
            }
        }
        let links = s.seen.iter().map(|[_, _, link]| link.as_str()).chain([s.get("link")]);
        for link in links.filter(|l| !l.is_empty()) {
            if !web(link) {
                problems.push(format!("{id}.md: {LINK}"));
            }
        }
        if s.seen.iter().any(|[place, tried, _]| place.is_empty() || tried.is_empty()) {
            problems.push(format!("{id}.md: 'seen' should look like: where | what you tried"));
        }
        if !["", "open", "parked", "done", "planned"].contains(&s.get("status")) {
            problems.push(format!("{id}.md: 'status' can be open, parked or done"));
        }
        if !["", "above", "below", "right"].contains(&s.get("label")) {
            problems.push(format!("{id}.md: 'label' can be above, below or right"));
        }
        s.lines = (0..lines.len()).filter(|&n| lines[n].stations.contains(id)).collect();
        if s.lines.is_empty() {
            problems.push(format!("{id}.md: isn't on any line in map.json"));
        }
    }
    for line in &lines {
        if line.name.is_empty() || line.stations.is_empty() {
            problems.push("map.json: every line needs a name and at least one station".to_string());
        }
        for id in line.stations.iter().filter(|id| !stations.contains_key(*id)) {
            problems.push(format!("{} line: no file stations/{id}.md", line.name));
        }
        if line.stations.iter().collect::<BTreeSet<_>>().len() < line.stations.len() {
            problems.push(format!("{} line: lists a station twice", line.name));
        }
    }

    // A walk is written once and works both ways.
    let mut walks: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (id, s) in &stations {
        for (to, why) in &s.walks {
            let Some(other) = stations.get(to).filter(|_| to != id) else {
                problems.push(format!("{id}.md: walks to '{to}', which isn't another station"));
                continue;
            };
            if why.is_empty() {
                problems.push(format!("{id}.md: the walk to '{to}' needs a reason after |"));
            }
            if s.lines.iter().any(|n| other.lines.contains(n)) {
                problems
                    .push(format!("{id}.md: '{to}' is on the same line, so ride there instead"));
            }
            walks.entry(id.clone()).or_default().insert(to.clone(), why.clone());
            walks.entry(to.clone()).or_default().insert(id.clone(), why.clone());
        }
    }
    for (id, s) in &mut stations {
        s.walks = walks.remove(id).unwrap_or_default().into_iter().collect();
        let n = s.walks.len();
        if n > MAX_WALKS {
            problems.push(format!(
                "{id}.md: has {n} walks, and the limit is {MAX_WALKS}. Keep the closest ones"
            ));
        }
    }
    if problems.is_empty() {
        Ok((config, lines, stations, archived))
    } else {
        Err(problems.join("\n"))
    }
}

type Cell = (f64, f64);

/// Give every station a grid cell. `at` wins; the rest fill in along their line's row.
fn place(lines: &[Line], stations: &BTreeMap<String, Station>) -> BTreeMap<String, Cell> {
    let mut cells: BTreeMap<&str, (f64, f64)> =
        stations.iter().filter_map(|(id, s)| Some((id.as_str(), s.at?))).collect();
    for (row, line) in lines.iter().enumerate() {
        let mut column = -1.0_f64;
        for id in &line.stations {
            if !cells.contains_key(id.as_str()) {
                column += 1.0;
                while cells.values().any(|c| *c == (column, row as f64)) {
                    column += 1.0;
                }
                cells.insert(id, (column, row as f64));
            }
            column = column.max(cells[id.as_str()].0.floor());
        }
    }
    cells.into_iter().map(|(id, c)| (id.to_string(), c)).collect()
}

fn quiet_after(config: &Value) -> u64 {
    config["quiet_after"].as_u64().unwrap_or(QUIET_AFTER)
}

fn quiet(branch: &Branch, config: &Value, today: i64) -> bool {
    branch.last().and_then(day).is_some_and(|last| today - last > quiet_after(config) as i64)
}

/// Only the names, to show what's there before adding more.
pub fn outline(folder: &Path) -> Result<String, String> {
    let (config, lines, stations, _) = load(folder, true)?;
    let today = today();
    let mut out = String::new();
    for line in &lines {
        out += &format!("{} line: {}\n", line.name, line.question);
        for id in &line.stations {
            let s = &stations[id];
            if !s.get("archived").is_empty() {
                out += &format!("  {id} ({}) [archived]\n", s.get("name"));
                continue;
            }
            out += &format!("  {id} ({}): {}\n", s.get("name"), s.get("claim"));
            for b in &s.branches {
                let status = if quiet(b, &config, today) { "quiet" } else { b.status() };
                let stops: Vec<&str> = b.stops.iter().map(|t| get(&t.details, "name")).collect();
                let name = get(&b.details, "name");
                out += &format!("    {name} [{status}]: {}\n", stops.join("; "));
            }
        }
    }
    Ok(out)
}

/// The whole map as Markdown, for people and AI chats to read.
pub fn text(folder: &Path) -> Result<String, String> {
    let (config, lines, stations, _) = load(folder, false)?;
    let today = today();
    let mut out = format!("# {}\n", config["title"].as_str().unwrap_or("Idea map"));
    let names = |ids: &[usize]| {
        ids.iter().map(|&n| lines[n].name.as_str()).collect::<Vec<_>>().join(" and ")
    };
    let mut done = BTreeSet::new();
    for line in &lines {
        out += &format!("\n## {} line: {}\n", line.name, line.question);
        for id in &line.stations {
            let s = &stations[id];
            if !done.insert(id) {
                out += &format!("\n### {}\nAlready described above.\n", s.get("name"));
                continue;
            }
            out += &format!("\n### {}\n{}\n", s.get("name"), s.get("claim"));
            if !s.about.is_empty() {
                out += &format!("\n{}\n", s.about);
            }
            out.push('\n');
            if s.lines.len() > 1 {
                out += &format!("- Lines: {}\n", names(&s.lines));
            }
            for (key, label) in [
                ("status", "Status"),
                ("stuck", "Stuck on"),
                ("next", "Next step"),
                ("source", "Source"),
                ("link", "Link"),
            ] {
                if !["", "planned"].contains(&s.get(key)) {
                    out += &format!("- {label}: {}\n", s.get(key));
                }
            }
            for [place, tried, link] in &s.seen {
                let link = if link.is_empty() { String::new() } else { format!(" ({link})") };
                out += &format!("- Came up in {place}: {tried}{link}\n");
            }
            for b in &s.branches {
                out += &format!("\n#### Branch: {}\n\n- Status: ", get(&b.details, "name"));
                out += match b.status() {
                    "open" if quiet(b, &config, today) => "gone quiet",
                    status => status,
                };
                out.push('\n');
                for (key, label) in [("stuck", "Stuck on"), ("next", "Next step")] {
                    if !get(&b.details, key).is_empty() {
                        out += &format!("- {label}: {}\n", get(&b.details, key));
                    }
                }
                for stop in &b.stops {
                    out += &format!("- Idea: {}: {}", get(&stop.details, "name"), stop.claim);
                    let from: Vec<&str> = ["date", "source", "link"]
                        .iter()
                        .map(|k| get(&stop.details, k))
                        .filter(|v| !v.is_empty())
                        .collect();
                    if !from.is_empty() {
                        out += &format!(" ({})", from.join(", "));
                    }
                    out.push('\n');
                    if !stop.about.is_empty() {
                        out += &format!("  {}\n", stop.about.replace('\n', "\n  "));
                    }
                }
            }
            for (to, why) in &s.walks {
                out += &format!("- Walk to {}: {why}\n", stations[to].get("name"));
            }
        }
    }
    Ok(out)
}

pub fn build(folder: &Path) -> Result<Map, String> {
    page(folder, false)
}

/// Draw the map. With `edit`, its buttons can change the user's files.
pub fn page(folder: &Path, edit: bool) -> Result<Map, String> {
    let (config, lines, stations, archived) = load(folder, false)?;
    let cells = place(&lines, &stations);
    let mut taken: Vec<(Cell, &str)> = Vec::new();
    for (id, cell) in &cells {
        if let Some((_, other)) = taken.iter().find(|(c, _)| c == cell) {
            return Err(format!(
                "{id}.md and {other}.md are in the same place. Change 'at' in one of them"
            ));
        }
        taken.push((*cell, id));
    }

    // A label below a station would sit on top of a line running up or down.
    let mut upright: BTreeSet<&str> = BTreeSet::new();
    for pair in lines.iter().flat_map(|l| l.stations.windows(2)) {
        let ((c1, r1), (c2, r2)) = (cells[&pair[0]], cells[&pair[1]]);
        if (c1 - c2).abs() < (r1 - r2).abs() {
            upright.extend([pair[0].as_str(), pair[1].as_str()]);
        }
    }
    let lines_out: Vec<Value> = lines
        .iter()
        .map(|l| {
            json!({
                "name": l.name, "question": l.question, "stations": l.stations, "color": l.color,
            })
        })
        .collect();
    let (mut branches, mut stops) = (0, 0);
    let stations_out: Vec<Value> = stations
        .iter()
        .map(|(id, s)| {
            let (column, row) = cells[id];
            let side = match s.get("label") {
                "" if upright.contains(id.as_str()) => "right",
                "" => "below",
                side => side,
            };
            let walks: Vec<Value> =
                s.walks.iter().map(|(to, why)| json!({"to": to, "why": why})).collect();
            branches += s.branches.len();
            let branches_out: Vec<Value> = s
                .branches
                .iter()
                .map(|b| {
                    stops += b.stops.len();
                    let named = lines.iter().position(|l| l.name == get(&b.details, "line"));
                    let stops: Vec<Value> = b
                        .stops
                        .iter()
                        .map(|t| {
                            json!({
                                "name": get(&t.details, "name"), "claim": t.claim,
                                "n": t.n, "about": t.about, "date": get(&t.details, "date"),
                                "source": get(&t.details, "source"),
                                "link": get(&t.details, "link"),
                                "added": get(&t.details, "added"),
                                "quote": get(&t.details, "quote"),
                            })
                        })
                        .collect();
                    json!({
                        "name": get(&b.details, "name"), "file": b.file,
                        "status": b.status(), "last": b.last(),
                        "line": named.unwrap_or(s.lines[0]), "stuck": get(&b.details, "stuck"),
                        "next": get(&b.details, "next"), "stops": stops,
                    })
                })
                .collect();
            json!({
                "id": id, "column": column, "row": row, "side": side,
                "name": s.get("name"), "claim": s.get("claim"), "about": s.about,
                "next": s.get("next"), "source": s.get("source"), "link": s.get("link"),
                "lines": s.lines, "walks": walks, "status": s.get("status"),
                "stuck": s.get("stuck"), "added": s.get("added"), "seen": s.seen, "branches": branches_out,
            })
        })
        .collect();

    let title = config["title"].as_str().unwrap_or("Idea map");
    let data = json!({
        "title": title, "note": config["note"].as_str().unwrap_or_default(),
        "quietAfter": quiet_after(&config), "lines": lines_out, "stations": stations_out,
        "archived": archived, "edit": edit, "problem": crate::daily::problem(folder),
    });
    // Escaping < means no idea can close the script tag that holds the data.
    let data = data.to_string().replace('<', "\\u003c");
    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    let (head, tail) = TEMPLATE.split_once("__DATA__").expect("template has a data marker");
    Ok(Map {
        stations: stations.len(),
        page: format!("{}{data}{tail}", head.replace("__TITLE__", &title)),
        summary: match stops {
            0 => format!("{} stations on {} lines", stations.len(), lines.len()),
            _ => format!(
                "{} stations on {} lines, with {stops} ideas on {branches} branches",
                stations.len(),
                lines.len()
            ),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_dates_agree() {
        for text in ["1970-01-01", "2024-02-29", "2026-03-01", "2026-12-31", "2100-03-01"] {
            assert_eq!(date(day(text).unwrap()), text);
        }
    }

    #[test]
    fn dates_become_days() {
        assert_eq!(day("1970-01-01"), Some(0));
        assert_eq!(day("2024-02-29"), Some(19_782));
        assert_eq!(day("2026-12-27"), Some(20_814));
        for bad in ["2026-02-29", "2026-13-01", "2026-1-1", "soon", "", "2026-00-10"] {
            assert_eq!(day(bad), None, "{bad}");
        }
    }

    #[test]
    fn branches_hold_ideas() {
        let text = "---\nname: Rewrite\n---\n\n## Undo first\ndate: 2026-03-14\nlink: https://x.y\n\nIt has: a colon\n\nMore.\n\nAnd more.\n\n## Next\nPlain.\n";
        let b = Branch::parse(text).unwrap();
        assert_eq!((b.stops.len(), b.status(), b.last()), (2, "open", Some("2026-03-14")));
        assert_eq!(b.stops[0].claim, "It has: a colon");
        assert_eq!(b.stops[0].about, "More.\n\nAnd more.");
        assert!(b.check(&[]).is_empty());
        assert!(quiet(&b, &json!({}), day("2026-04-14").unwrap()));
        assert!(!quiet(&b, &json!({"quiet_after": 90}), day("2026-04-14").unwrap()));
    }
}
