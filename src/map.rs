//! Read a folder of ideas, check it, and draw it as a map.

use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const TEMPLATE: &str = include_str!("../template.html");
const COLUMN: f64 = 150.0;
const ROW: f64 = 130.0;
const PAD: i64 = 80;
const MAX_WALKS: usize = 2;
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

type Point = (i64, i64);

pub struct Map {
    pub page: String,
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
}

impl Station {
    fn get(&self, key: &str) -> &str {
        self.details.get(key).map_or("", String::as_str)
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

type Ideas = (Value, Vec<Line>, BTreeMap<String, Station>);

fn load(folder: &Path) -> Result<Ideas, String> {
    let config = fs::read_to_string(folder.join("map.json"))
        .map_err(|_| format!("No map.json in {}", folder.display()))?;
    let config: Value =
        serde_json::from_str(&config).map_err(|e| format!("map.json isn't valid JSON: {e}"))?;
    let mut problems = Vec::new();

    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let lines: Vec<Line> = config["lines"]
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
    if lines.is_empty() {
        problems.push("map.json has no lines".to_string());
    }

    let mut stations = BTreeMap::new();
    for entry in fs::read_dir(folder.join("stations")).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "md") {
            continue;
        }
        let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let read = fs::read_to_string(&path).map_err(|e| e.to_string());
        match read.and_then(|t| Station::parse(&t)) {
            Ok(s) => {
                stations.insert(id, s);
            }
            Err(e) => problems.push(format!("{id}.md: {e}")),
        }
    }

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
            if !(link.starts_with("https://") || link.starts_with("http://")) {
                problems.push(format!("{id}.md: a link must start with http:// or https://"));
            }
        }
        if s.seen.iter().any(|[place, tried, _]| place.is_empty() || tried.is_empty()) {
            problems.push(format!("{id}.md: 'seen' should look like: where | what you tried"));
        }
        if !["", "open", "parked", "done"].contains(&s.get("status")) {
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
    if problems.is_empty() { Ok((config, lines, stations)) } else { Err(problems.join("\n")) }
}

/// Give every station a grid cell. `at` wins; the rest fill in along their line's row.
fn place(lines: &[Line], stations: &BTreeMap<String, Station>) -> BTreeMap<String, Point> {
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
    let point =
        |(c, r): (f64, f64)| (PAD + (c * COLUMN).round() as i64, PAD + (r * ROW).round() as i64);
    cells.into_iter().map(|(id, c)| (id.to_string(), point(c))).collect()
}

/// Join points using only horizontal, vertical and 45-degree lines.
fn route(points: &[Point]) -> Vec<Point> {
    let mut path = vec![points[0]];
    for pair in points.windows(2) {
        let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
        let (dx, dy) = (x2 - x1, y2 - y1);
        let diagonal = dx.abs().min(dy.abs());
        path.push((x2 - diagonal * dx.signum(), y2 - diagonal * dy.signum()));
        path.push((x2, y2));
    }
    path.dedup();
    path
}

/// Split a long name into two lines of similar length.
fn two_lines(name: &str) -> Vec<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    if name.chars().count() <= 11 || words.len() < 2 {
        return vec![name.to_string()];
    }
    (1..words.len())
        .map(|n| vec![words[..n].join(" "), words[n..].join(" ")])
        .min_by_key(|cut| cut.iter().map(|l| l.chars().count()).max())
        .unwrap()
}

/// The whole map as Markdown, for people and AI chats to read.
pub fn text(folder: &Path) -> Result<String, String> {
    let (config, lines, stations) = load(folder)?;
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
                if !s.get(key).is_empty() {
                    out += &format!("- {label}: {}\n", s.get(key));
                }
            }
            for [place, tried, link] in &s.seen {
                let link = if link.is_empty() { String::new() } else { format!(" ({link})") };
                out += &format!("- Came up in {place}: {tried}{link}\n");
            }
            for (to, why) in &s.walks {
                out += &format!("- Walk to {}: {why}\n", stations[to].get("name"));
            }
        }
    }
    Ok(out)
}

pub fn build(folder: &Path) -> Result<Map, String> {
    let (config, lines, stations) = load(folder)?;
    let xy = place(&lines, &stations);
    let mut taken: BTreeMap<Point, &str> = BTreeMap::new();
    for (id, point) in &xy {
        if let Some(other) = taken.insert(*point, id) {
            return Err(format!(
                "{id}.md and {other}.md are in the same place. Change 'at' in one of them"
            ));
        }
    }

    // A label below a station would sit on top of a line running up or down.
    let mut upright: BTreeSet<Point> = BTreeSet::new();
    let mut lines_out = Vec::new();
    for line in &lines {
        let points: Vec<Point> = line.stations.iter().map(|id| xy[id]).collect();
        let path = route(&points);
        for pair in path.windows(2).filter(|p| p[0].0 == p[1].0) {
            upright.extend(pair);
        }
        let first = line.stations.iter().find(|id| stations[*id].lines.len() == 1);
        let (x, y) = xy[first.unwrap_or(&line.stations[0])];
        lines_out.push(json!({
            "name": line.name, "question": line.question, "stations": line.stations,
            "color": line.color, "path": path, "tag": [x - 14, y - 32],
        }));
    }
    let stations_out: Vec<Value> = stations
        .iter()
        .map(|(id, s)| {
            let (x, y) = xy[id];
            let side = match s.get("label") {
                "" if upright.contains(&(x, y)) => "right",
                "" => "below",
                side => side,
            };
            let walks: Vec<Value> =
                s.walks.iter().map(|(to, why)| json!({"to": to, "why": why})).collect();
            json!({
                "id": id, "x": x, "y": y, "label": two_lines(s.get("name")), "side": side,
                "name": s.get("name"), "claim": s.get("claim"), "about": s.about,
                "next": s.get("next"), "source": s.get("source"), "link": s.get("link"),
                "lines": s.lines, "walks": walks, "status": s.get("status"),
                "stuck": s.get("stuck"), "seen": s.seen,
            })
        })
        .collect();

    let title = config["title"].as_str().unwrap_or("Idea map");
    let data = json!({
        "title": title, "note": config["note"].as_str().unwrap_or_default(),
        "lines": lines_out, "stations": stations_out,
        "width": xy.values().map(|p| p.0).max().unwrap_or(0) + PAD,
        "height": xy.values().map(|p| p.1).max().unwrap_or(0) + 62,
    });
    // Escaping < means no idea can close the script tag that holds the data.
    let data = data.to_string().replace('<', "\\u003c");
    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    let (head, tail) = TEMPLATE.split_once("__DATA__").expect("template has a data marker");
    Ok(Map {
        page: format!("{}{data}{tail}", head.replace("__TITLE__", &title)),
        summary: format!("{} stations on {} lines", stations.len(), lines.len()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_use_only_clean_angles() {
        let path = route(&[(0, 0), (300, 130), (300, 400), (100, 390), (100, 390)]);
        for p in path.windows(2) {
            let (dx, dy) = ((p[1].0 - p[0].0).abs(), (p[1].1 - p[0].1).abs());
            assert!(dx == 0 || dy == 0 || dx == dy, "{p:?}");
        }
    }

    #[test]
    fn names_split_evenly() {
        assert_eq!(two_lines("Water less"), ["Water less"]);
        assert_eq!(two_lines("Ready by the door"), ["Ready by", "the door"]);
    }
}
