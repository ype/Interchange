use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const TRANSCRIPT: &str = r#"{"type":"user","timestamp":"2026-01-02T10:00:00Z","message":{"role":"user","content":"my password=hunter22"}}
{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"HIDDEN"},{"type":"text","text":"Sure"},{"type":"tool_use","input":{"x":"HIDDEN"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","content":"HIDDEN"}]}}
{"type":"attachment","attachment":{"type":"queued_command","origin":{"kind":"human"},"prompt":[{"type":"text","text":"One more thing"}]}}
{"type":"attachment","attachment":{"type":"queued_command","origin":{"kind":"peer"},"prompt":"HIDDEN"}}
{"type":"user","isSidechain":true,"message":{"content":"HIDDEN"}}
{"type":"user","message":{"content":[{"type":"text","text":"<system-reminder>HIDDEN</system-reminder>"}]}}
{"type": "us"#;

/// A fresh folder for one test, removed afterwards.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let path = std::env::temp_dir().join(format!("interchange-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("stations")).unwrap();
        Temp(path)
    }

    fn with_example(name: &str) -> Temp {
        let t = Temp::new(name);
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
        fs::copy(example.join("map.json"), t.0.join("map.json")).unwrap();
        copy(&example.join("stations"), &t.0.join("stations"));
        copy(&example.join("branches"), &t.0.join("branches"));
        t
    }

    fn edit(&self, station: &str, old: &str, new: &str) {
        let folder = if station.contains('/') { "branches" } else { "stations" };
        let path = self.0.join(folder).join(station);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(old));
        fs::write(path, text.replace(old, new)).unwrap();
    }

    fn problem(&self) -> String {
        let out = run(&["check", self.0.to_str().unwrap()]);
        assert_eq!(out.status.code(), Some(1));
        String::from_utf8(out.stderr).unwrap()
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for f in fs::read_dir(from).unwrap().flatten() {
        let to = to.join(f.file_name());
        if f.path().is_dir() {
            copy(&f.path(), &to);
        } else {
            fs::copy(f.path(), to).unwrap();
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn interchange() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_interchange"));
    c.env_remove("INTERCHANGE_ARCHIVE").env_remove("CLAUDE_PLUGIN_OPTION_ARCHIVE_DIR");
    c
}

fn run(args: &[&str]) -> Output {
    interchange().args(args).output().unwrap()
}

#[test]
fn example_builds() {
    let t = Temp::with_example("build");
    let out = run(&["build", t.0.to_str().unwrap()]);
    assert!(out.status.success());
    let page = fs::read_to_string(t.0.join("map.html")).unwrap();
    assert!(page.contains("<title>A software team's map</title>") && !page.contains("__DATA__"));
}

#[test]
fn walk_rules() {
    let t = Temp::with_example("walks");
    let walk = "walk: search | Both get feedback sooner by doing less at once.";
    t.edit("code-review.md", walk, "walk: rollbacks | x");
    assert!(t.problem().contains("same line"));
    t.edit("code-review.md", "walk: rollbacks | x", "walk: search");
    assert!(t.problem().contains("needs a reason"));
    let three = "walk: search | x\nwalk: runbooks | x\nwalk: flaky-tests | x";
    t.edit("code-review.md", "walk: search", three);
    assert!(t.problem().contains("limit is 2"));
}

#[test]
fn text_cannot_break_the_page() {
    let t = Temp::with_example("escape");
    t.edit(
        "runbooks.md",
        "The steps made",
        "</script><script>alert(1)</script> __DATA__ The steps made",
    );
    assert!(run(&["build", t.0.to_str().unwrap()]).status.success());
    assert!(!fs::read_to_string(t.0.join("map.html")).unwrap().contains("<script>alert"));
    t.edit("runbooks.md", "source:", "link: javascript:alert(1)\nsource:");
    assert!(t.problem().contains("must start with http"));
}

#[test]
fn status_and_repeats() {
    let t = Temp::with_example("repeats");
    assert!(run(&["build", t.0.to_str().unwrap()]).status.success());
    let page = fs::read_to_string(t.0.join("map.html")).unwrap();
    assert!(
        page.contains(r#""status":"open""#) && page.contains(r#"["Releases","A rollback waited"#)
    );
    t.edit("roadmap.md", "source:", "status: maybe\nsource:");
    assert!(t.problem().contains("open, parked or done"));
    t.edit("roadmap.md", "status: maybe", "seen: Garage");
    assert!(t.problem().contains("where | what you tried"));
    t.edit("roadmap.md", "seen: Garage", "seen: Garage | Oiled it | javascript:alert(1)");
    assert!(t.problem().contains("must start with http"));
}

#[test]
fn branch_mistakes_are_reported() {
    let t = Temp::with_example("branches");
    let file = "search/exact-match.md";
    for (old, new, says) in [
        ("status: open", "status: quiet", "open, parked or done"),
        ("status: quiet", "status: open\nline: Cooking", "no line called 'Cooking'"),
        ("line: Cooking", "line: Planning", ""),
        ("date: 2026-06-09", "date: 9 June", "should look like 2026-03-14"),
        ("date: 9 June", "link: javascript:alert(1)", "must start with http"),
        ("link: javascript:alert(1)", "", ""),
        (
            "How to ship better search without a full rewrite.\n\nYou had 14 tickets and no release date. You compared a full rewrite with exact matching, which needed only three tickets, and chose exact matching.",
            "",
            "'Cutting down the search project' needs a name and a sentence",
        ),
    ] {
        t.edit(file, old, new);
        if !says.is_empty() {
            let problem = t.problem();
            assert!(problem.contains("branches/search/exact-match.md: "), "{problem}");
            assert!(problem.contains(says), "{problem}");
        }
    }
    let t = Temp::with_example("lost");
    fs::rename(t.0.join("branches/search"), t.0.join("branches/serach")).unwrap();
    assert!(t.problem().contains("no file stations/serach.md"));
}

#[test]
fn a_folder_without_branches_still_builds() {
    let t = Temp::with_example("plain");
    fs::remove_dir_all(t.0.join("branches")).unwrap();
    let out = run(&["check", t.0.to_str().unwrap()]);
    let said = String::from_utf8(out.stdout).unwrap();
    assert_eq!(said.trim(), "All good: 9 stations on 3 lines.");
}

#[test]
fn print_gives_every_idea_once() {
    let t = Temp::with_example("print");
    let text = String::from_utf8(run(&["print", t.0.to_str().unwrap()]).stdout).unwrap();
    assert_eq!(text.matches("Name one owner before work starts").count(), 1);
    for part in [
        "## Releases line: How do we ship without drama?",
        "- Lines: Releases and Planning",
        "- Came up in Reliability: An alert went",
        "- Walk to Search: Both get feedback",
        "#### Branch: Exact match first\n\n- Status: gone quiet\n- Stuck on: No decision yet",
        "#### Branch: Smart ranking\n\n- Status: parked",
        "#### Branch: Problem first\n\n- Status: open",
        "- Idea: Cutting down the search project: How to ship better search without a full rewrite. (2026-06-09)\n  You had 14",
    ] {
        assert!(text.contains(part), "{part}");
    }
}

#[test]
fn open_without_a_screen_says_where_the_file_is() {
    let t = Temp::with_example("open");
    let out = interchange()
        .arg("open")
        .arg(&t.0)
        .env("SSH_CONNECTION", "x")
        .env_remove("BROWSER")
        .output()
        .unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success() && said.contains("Open this file yourself"), "{said}");
    assert!(t.0.join("map.html").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn open_starts_the_browser() {
    use std::os::unix::fs::PermissionsExt;
    let t = Temp::with_example("browser");
    let fake = t.0.join("xdg-open");
    fs::write(&fake, "#!/bin/sh\necho \"$1\" > \"$0.log\"\n").unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", t.0.display(), std::env::var("PATH").unwrap());
    let mut command = interchange();
    command.arg("open").arg(&t.0).env("PATH", path).env("DISPLAY", ":0");
    command.env("INTERCHANGE_IDLE", "1").env_remove("BROWSER");
    let out = command.env_remove("SSH_CONNECTION").output().unwrap();
    assert!(String::from_utf8(out.stdout).unwrap().contains("Opened it"));
    let opened = fs::read_to_string(t.0.join("xdg-open.log")).unwrap();
    assert!(opened.starts_with("http://127.0.0.1:") && opened.contains("/?key="), "{opened}");
}

/// Opening the map must not keep the terminal waiting for its server.
#[test]
fn open_returns_while_the_server_runs() {
    let t = Temp::with_example("returns");
    let mut command = interchange();
    command.arg("open").arg(&t.0).env("BROWSER", env!("CARGO_BIN_EXE_interchange"));
    let began = Instant::now();
    let out = command.env("INTERCHANGE_IDLE", "20").output().unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(said.contains("Open this yourself: http://127.0.0.1:"), "{said}");
    assert!(began.elapsed() < Duration::from_secs(15));
}

/// A map being served, stopped when the test ends.
struct Live {
    child: std::process::Child,
    host: String,
    key: String,
    cookie: String,
}

impl Live {
    fn new(folder: &Path) -> Live {
        let mut child =
            interchange().arg("serve").arg(folder).stdout(Stdio::piped()).spawn().unwrap();
        let mut address = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim().strip_prefix("http://").unwrap();
        let (host, key) = address.split_once("/?key=").unwrap();
        let cookie = format!("interchange-{}={key}", host.split(':').nth(1).unwrap());
        Live { child, host: host.to_string(), key: key.to_string(), cookie }
    }

    fn send(&self, first: &str, headers: &[(&str, &str)], body: &str) -> String {
        let mut stream = std::net::TcpStream::connect(&self.host).unwrap();
        let mut text = format!("{first} HTTP/1.1\r\nContent-Length: {}\r\n", body.len());
        for (k, v) in headers {
            text += &format!("{k}: {v}\r\n");
        }
        stream.write_all(format!("{text}\r\n{body}").as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    fn page(&self) -> String {
        self.send("GET /", &[("Host", &self.host), ("Cookie", &self.cookie)], "")
    }

    fn edit(&self, ask: &str) -> String {
        let origin = format!("http://{}", self.host);
        let headers = [
            ("Host", self.host.as_str()),
            ("Cookie", &self.cookie),
            ("Origin", &origin),
            ("Content-Type", "application/json"),
        ];
        let reply = self.send("POST /edit", &headers, ask);
        reply.split_once("\r\n\r\n").unwrap().1.to_string()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn only_the_users_browser_can_reach_the_map() {
    let t = Temp::with_example("private");
    let live = Live::new(&t.0);
    let (host, cookie) = (live.host.as_str(), live.cookie.as_str());
    let first = live.send(&format!("GET /?key={}", live.key), &[("Host", host)], "");
    assert!(first.starts_with("HTTP/1.1 303") && first.contains("HttpOnly; SameSite=Strict"));
    assert!(live.page().contains(r#""edit":true"#));
    let refused = |reply: String| assert!(reply.starts_with("HTTP/1.1 403"), "{reply}");
    refused(live.send("GET /", &[("Host", host)], ""));
    refused(live.send("GET /?key=wrong", &[("Host", host)], ""));
    refused(live.send("GET /", &[("Host", "evil.example"), ("Cookie", cookie)], ""));
    let json = ("Content-Type", "application/json");
    let ask = r#"{"do":"archive","station":"search"}"#;
    refused(live.send("POST /edit", &[("Host", host), ("Cookie", cookie), json], ask));
    let evil = ("Origin", "https://evil.example");
    refused(live.send("POST /edit", &[("Host", host), ("Cookie", cookie), json, evil], ask));
    let out = live.edit(r#"{"do":"archive","station":"../map"}"#);
    assert!(out.contains("isn't a place"), "{out}");
    assert!(
        live.page().contains("Helping people find") || live.page().contains(r#""id":"search""#)
    );
}

#[test]
fn the_map_can_be_changed_and_put_back() {
    let t = Temp::with_example("fix");
    let live = Live::new(&t.0);
    let read = |p: &str| fs::read_to_string(t.0.join(p)).unwrap_or_default();
    let from = "branches/search/exact-match.md";
    let before = read(from);
    let name = before.split("\n## ").nth(1).unwrap().lines().next().unwrap().to_string();
    let stop = format!(r#""station":"search","branch":"exact-match","n":0,"name":"{name}""#);

    // Archive a stop. It leaves the map, but the page can still find it.
    assert_eq!(live.edit(&format!(r#"{{"do":"archive",{stop}}}"#)), r#"{"ok":true}"#);
    assert!(read(from).contains(&format!("## {name}\narchived: 20")));
    let printed = run(&["print", t.0.to_str().unwrap()]).stdout;
    assert!(!String::from_utf8(printed).unwrap().contains(&name));
    assert!(read("map.html").contains(&name) && read("map.html").contains(r#""edit":false"#));
    assert_eq!(live.edit(&format!(r#"{{"do":"restore",{stop}}}"#)), r#"{"ok":true}"#);
    assert_eq!(read(from), before);

    // Move it to a new branch, which keeps the old name. Then undo.
    let move_it = format!(r#"{{"do":"move",{stop},"to":"runbooks","toBranch":null}}"#);
    assert_eq!(live.edit(&move_it), r#"{"ok":true}"#);
    assert!(read("branches/runbooks/exact-match-first.md").contains(&format!("## {name}\n")));
    assert!(!read(from).contains(&format!("## {name}\n")));
    assert!(live.edit(&move_it).contains("have changed since"));
    assert_eq!(live.edit(r#"{"do":"undo"}"#), r#"{"ok":true}"#);
    assert_eq!(read(from), before);
    assert!(!t.0.join("branches/runbooks/exact-match-first.md").exists());

    // An edit made by hand since then isn't lost to an undo.
    assert_eq!(live.edit(r#"{"do":"archive","station":"search"}"#), r#"{"ok":true}"#);
    assert!(!live.page().contains(r#""id":"search""#));
    t.edit("search.md", "claim: ", "claim: Mine. ");
    assert!(live.edit(r#"{"do":"undo"}"#).contains("have changed since"));
    assert_eq!(live.edit(r#"{"do":"restore","station":"search"}"#), r#"{"ok":true}"#);
    assert!(
        live.page().contains(r#""id":"search""#)
            && !read("stations/search.md").contains("archived")
    );
}

#[test]
fn windows_line_endings_work() {
    let t = Temp::with_example("crlf");
    let path = t.0.join("stations/runbooks.md");
    let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n").replace('\n', "\r\n");
    fs::write(path, text).unwrap();
    assert!(run(&["check", t.0.to_str().unwrap()]).status.success());
}

#[test]
fn mistakes_are_reported() {
    let t = Temp::new("empty");
    assert!(t.problem().contains("No map.json"));
    assert_eq!(run(&["nonsense"]).status.code(), Some(2));
}

#[test]
fn collect_keeps_only_the_conversation() {
    let t = Temp::new("collect");
    fs::create_dir_all(t.0.join("in/subagents")).unwrap();
    fs::write(t.0.join("in/abc.jsonl"), TRANSCRIPT).unwrap();
    fs::write(t.0.join("in/subagents/sub.jsonl"), TRANSCRIPT).unwrap();
    let (from, to) = (t.0.join("in"), t.0.join("out"));
    let out = run(&["collect", from.to_str().unwrap(), "--to", to.to_str().unwrap()]);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        "Saved 1 chats and removed 1 likely secrets."
    );
    let text = fs::read_to_string(to.join("chats/claude-code/2026-01-02-abc.md")).unwrap();
    assert!(text.contains("## Claude\n\nSure\n\n## You\n\nOne more thing\n"), "{text}");
    assert!(!text.contains("HIDDEN") && !text.contains("hunter22"), "{text}");
}

fn run_hook(t: &Temp, archive: Option<&Path>) {
    let transcript = t.0.join("abc.jsonl");
    fs::write(&transcript, TRANSCRIPT).unwrap();
    let mut command = interchange();
    if let Some(a) = archive {
        command.env("CLAUDE_PLUGIN_OPTION_ARCHIVE_DIR", a);
    }
    let began = Instant::now();
    let mut child = command.arg("hook").stdin(Stdio::piped()).spawn().unwrap();
    let input = serde_json::json!({ "transcript_path": transcript }).to_string();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(began.elapsed() < Duration::from_millis(1500), "too slow for Claude Code");
}

#[test]
fn hook_saves_in_the_background() {
    let t = Temp::new("hook");
    let archive = t.0.join("archive");
    run_hook(&t, Some(&archive));
    let saved = archive.join("chats/claude-code/2026-01-02-abc.md");
    for _ in 0..100 {
        if saved.exists() {
            return;
        }
        sleep(Duration::from_millis(100));
    }
    panic!("the chat was not saved");
}

#[test]
fn hook_does_nothing_until_set_up() {
    let t = Temp::new("quiet");
    run_hook(&t, None);
    sleep(Duration::from_millis(500));
    assert_eq!(fs::read_dir(&t.0).unwrap().count(), 2); // the transcript and the empty stations folder
}

/// A Claude app export with a chat for each (id, last day, messages).
fn export(t: &Temp, chats: &[(&str, &str, &[&str])]) {
    let chats: Vec<String> = chats
        .iter()
        .map(|(id, day, said)| {
            let said: Vec<String> = said
                .iter()
                .enumerate()
                .map(|(n, text)| {
                    let who = if n % 2 == 0 { "human" } else { "assistant" };
                    format!(
                        r#"{{"sender":"{who}","text":"{text}","created_at":"{day}T10:00:00Z"}}"#
                    )
                })
                .collect();
            let said = said.join(",");
            format!(r#"{{"uuid":"{id}","name":"About {id}","chat_messages":[{said}]}}"#)
        })
        .collect();
    let file = t.0.join("conversations.json");
    fs::write(&file, format!("[{}]", chats.join(","))).unwrap();
    let out = run(&["collect", file.to_str().unwrap(), "--to", t.0.join("a").to_str().unwrap()]);
    assert!(out.status.success(), "{out:?}");
}

fn stop(chat: &str, name: &str, quote: &str) -> String {
    format!(
        r#"{{"chat":"{chat}","station":"tea","branch":"Better tea","name":"{name}","claim":"How to brew it.","about":"You asked. It worked.","quote":"{quote}","next":"Try again."}}"#
    )
}

const TEA: &str = r#""lines":[{"name":"Kitchen","question":"What tastes good?"}],"stations":[{"id":"tea","line":"Kitchen","name":"Tea","claim":"Brewing tea"},{"id":"jam","line":"Kitchen","name":"Jam","claim":"Making jam"}]"#;

#[test]
fn index_adds_each_chat_once_and_keeps_edits() {
    let t = Temp::new("index");
    fs::remove_dir(t.0.join("stations")).unwrap();
    let (map, archive) = (t.0.join("map"), t.0.join("a"));
    let draft = map.join("interchange-draft.json");
    let (map_arg, archive) = (map.to_str().unwrap(), archive.to_str().unwrap());
    let todo = || String::from_utf8(run(&["todo", map_arg, archive]).stdout).unwrap();
    let add = |json: &str| {
        fs::create_dir_all(&map).unwrap();
        fs::write(&draft, json).unwrap();
        let out = run(&["add", map_arg, archive]);
        String::from_utf8([out.stdout, out.stderr].concat()).unwrap()
    };
    let one = ("one", "2026-02-01", &["How hot should it be?", "Very hot"][..]);
    let two = ("two", "2026-01-01", &["Which   “cup” is best, my password=hunter22"][..]);
    let three = ("three", "2026-01-05", &["hi"][..]);
    let own = ("own", "2026-02-02", &["/interchange:index 40"][..]);
    export(&t, &[one, two, three, own]);
    let said = todo();
    assert!(said.starts_with("3 of 3 saved chats"), "{said}");
    assert!(said.contains("no map yet") && said.contains("Claude chat: About one"), "{said}");
    let short = String::from_utf8(run(&["read", archive, "one", "two"]).stdout).unwrap();
    assert!(short.contains("You: How hot") && !short.contains("hunter22"), "{short}");

    // Nothing is written unless all of it is right.
    let bad = add(&format!(r#"{{{TEA},"stops":[{}]}}"#, stop("one", "Heat", "I never said this")));
    assert!(bad.contains("isn't in the chat, word for word"), "{bad}");
    assert!(!map.join("map.json").exists() && !map.join("stations/tea.md").exists());
    assert!(draft.exists());

    let good = stop("one", "Heat", "How hot should it be?");
    let said = add(&format!(r#"{{{TEA},"stops":[{good}]}}"#));
    assert!(said.starts_with("Added 1 stops") && !draft.exists(), "{said}");
    // A station without chats is kept for later, and isn't drawn.
    assert!(said.contains("1 stations on 1 lines") && todo().contains("jam (Jam)"), "{said}");
    let file = map.join("branches/tea/better-tea.md");
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("quote: You: How hot should it be?") && text.contains("next: Try again.")
    );
    assert!(text.contains("link: https://claude.ai/chat/one"));

    // An edit stays, and an older chat goes before a newer one.
    fs::write(&file, text.replace("next: Try again.", "next: Mine.")).unwrap();
    let older = stop("two", "Cups", r#"which \"cup\" is best"#);
    let said = add(&format!(r#"{{"stops":[{older}],"skip":["three"]}}"#));
    assert!(said.contains("skipped 1") && said.contains("already says \"next: Mine.\""), "{said}");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("next: Mine.") && text.find("## Cups") < text.find("## Heat"), "{text}");
    assert!(todo().starts_with("0 of 3"));
    assert!(add(&format!(r#"{{"stops":[{good}]}}"#)).contains("already on the map"));

    // A chat that goes on comes back, unless its stop was changed or deleted.
    let longer = ["How hot should it be?", "Very hot", "And for green tea?"];
    export(&t, &[("one", "2026-03-01", &longer), two, three]);
    assert!(todo().contains("continued since last time"));
    let said = add(&format!(r#"{{"stops":[{}]}}"#, stop("one", "Heat again", "for green tea?")));
    assert!(said.contains("updated 1"), "{said}");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.matches("\n## ").count() == 2 && text.contains("date: 2026-03-01"), "{text}");
    fs::write(&file, text.split("## Heat again").next().unwrap()).unwrap();
    export(&t, &[("one", "2026-04-01", &[&longer[..], &["Yes", "More"]].concat()), two, three]);
    assert!(todo().starts_with("0 of 3"));
}

/// A stand-in for Claude Code that always gives the same reply, and keeps what it was asked.
#[cfg(unix)]
fn pretend(t: &Temp, reply: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = t.0.join("claude");
    let out = serde_json::json!({"result": reply, "is_error": false}).to_string();
    fs::write(t.0.join("reply"), out).unwrap();
    let script = "#!/bin/sh\necho \"$@\" > \"$0.args\"\necho x >> \"$0.runs\"\ncat > \"$0.asked\"\ncat \"$(dirname \"$0\")/reply\"\n";
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[cfg(unix)]
#[test]
fn daily_adds_new_chats_without_tools() {
    let t = Temp::with_example("daily");
    let archive = t.0.join("a");
    export(
        &t,
        &[
            ("one", "2026-02-01", &["How hot should tea be?", "Very hot"][..]),
            ("two", "2026-01-01", &["Which cup is best for tea?"][..]),
            ("three", "2026-01-05", &["mumble mumble"][..]),
        ],
    );
    let station = |id: &str| {
        format!(r#"{{"id":"{id}","line":"Planning","name":"{id}","claim":"About {id}"}}"#)
    };
    // Two new stations when one is the most, a made-up quote, and a chat left out.
    let good = stop("one", "Heat", "How hot should tea be?");
    let bad = stop("two", "Cups", "I never said this at all").replace(r#""tea""#, r#""cups""#);
    let reply = format!(
        r#"Here: {{"stations":[{},{}],"stops":[{good},{bad}],"skip":["someone-elses"]}}"#,
        station("tea"),
        station("cups")
    );
    let claude = pretend(&t, &reply);
    let daily = || {
        let mut c = interchange();
        c.arg("daily").arg(&t.0).arg(&archive).env("CLAUDE_CODE_EXECPATH", &claude);
        let out = c.output().unwrap();
        String::from_utf8([out.stdout, out.stderr].concat()).unwrap()
    };
    let said = daily();
    assert!(said.contains("Read 3 new chats"), "{said}");
    let args = fs::read_to_string(t.0.join("claude.args")).unwrap();
    assert!(args.starts_with("-p --tools  --strict-mcp-config"), "{args}");
    assert!(args.contains("## Write one stop for each chat"), "{args}");
    let asked = fs::read_to_string(t.0.join("claude.asked")).unwrap();
    assert!(asked.contains("word for word") && asked.contains("You: mumble"), "{asked}");
    assert!(
        t.0.join("branches/tea/better-tea.md").exists() && !t.0.join("stations/cups.md").exists()
    );
    assert!(!t.0.join("interchange-daily.lock").exists());

    // Nothing is paid for twice, but the user can still be asked.
    assert!(daily().contains("no new chats"));
    assert_eq!(fs::read_to_string(t.0.join("claude.runs")).unwrap().lines().count(), 2);
    let todo = run(&["todo", t.0.to_str().unwrap(), archive.to_str().unwrap()]).stdout;
    let todo = String::from_utf8(todo).unwrap();
    assert!(todo.starts_with("2 of 3") && todo.contains("wasn't sure"), "{todo}");

    // A failure shows on the map.
    export(&t, &[("four", "2026-03-01", &["More about tea, please"][..])]);
    fs::write(t.0.join("reply"), r#"{"result":"Not logged in","is_error":true}"#).unwrap();
    assert!(daily().contains("Claude Code said: Not logged in"));
    assert!(fs::read_to_string(t.0.join("map.html")).unwrap().contains("weren't added on 20"));
}

#[cfg(unix)]
#[test]
fn daily_waits_to_be_asked_and_until_it_is_due() {
    let t = Temp::with_example("due");
    let claude = pretend(&t, "{}");
    export(&t, &[("one", "2026-02-01", &["How hot should tea be?"][..])]);
    let start = |days: &str| {
        let mut c = interchange();
        c.args(["hook", "--start"]).env("CLAUDE_CODE_EXECPATH", &claude).stdin(Stdio::null());
        c.env("CLAUDE_PLUGIN_OPTION_MAP_DIR", &t.0).env("INTERCHANGE_ARCHIVE", t.0.join("a"));
        assert!(c.env("CLAUDE_PLUGIN_OPTION_INDEX_DAYS", days).status().unwrap().success());
    };
    let runs = || fs::read_to_string(t.0.join("claude.runs")).unwrap_or_default().lines().count();
    for off in ["", "0", "${user_config.index_days}"] {
        start(off);
    }
    sleep(Duration::from_millis(500));
    assert_eq!(runs(), 0);
    start("1");
    for _ in 0..100 {
        if t.0.join("daily.json").exists() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    assert_eq!(runs(), 1);
    start("1");
    sleep(Duration::from_millis(500));
    assert_eq!(runs(), 1);
}

#[test]
fn an_inbox_can_hold_summaries_notes_and_whole_chats() {
    let t = Temp::new("inbox");
    let (inbox, archive) = (t.0.join("vault"), t.0.join("a"));
    fs::create_dir_all(inbox.join(".obsidian")).unwrap();
    fs::create_dir_all(inbox.join("deeper")).unwrap();
    let app = "0a1b2c3d-1111-4222-8333-444455556666";
    let put = |name: &str, text: &str| fs::write(inbox.join(name), text).unwrap();
    put(
        "2026-05-02 week.md",
        &format!(
            "# This week\n\n## Better tea\r\ndate: 2026-05-01\r\nlink: https://claude.ai/chat/{app}\r\nquote: Hotter is better\r\n\r\nYou asked about heat. my password=hunter22\r\n\r\n## Jam\nlink: javascript:alert(1)\n\nYou made jam.\n"
        ),
    );
    put(
        "deeper/Shed plans.md",
        "---\ndate: 2026-04-01\ntags: x\n---\n## Roof\n\nFelt or tin?\n\n## You\n",
    );
    put(
        "gemini.md",
        "---\nsession: g1\nsource: Gemini\ndate: 2026-04-03\n---\n\n## You\n\nHow do kites fly?\n\n## Claude\n\nLift.\n",
    );
    put(".obsidian/secret.md", "HIDDEN");
    put("README.md", "HIDDEN");
    put("doc.gdoc", "{}");
    let collect = || {
        let (i, a) = (inbox.to_str().unwrap(), archive.to_str().unwrap());
        let out = run(&["collect", "--inbox", i, "--to", a]);
        String::from_utf8([out.stdout, out.stderr].concat()).unwrap()
    };
    let said = collect();
    assert!(said.contains("Saved 4") && said.contains("Skipped 1 Google Docs"), "{said}");
    let todo = || {
        let out = run(&["todo", t.0.join("m").to_str().unwrap(), archive.to_str().unwrap()]);
        String::from_utf8(out.stdout).unwrap()
    };
    let list = todo();
    assert!(list.starts_with("4 of 4") && !list.contains("HIDDEN"), "{list}");
    for part in
        [app, "inbox-jam\n  2026-05-02", "Inbox: Shed plans", "Gemini: gemini", "Felt or tin?"]
    {
        assert!(list.contains(part), "{part}: {list}");
    }
    let read = run(&["read", archive.to_str().unwrap(), app, "inbox-jam"]).stdout;
    let read = String::from_utf8(read).unwrap();
    assert!(
        read.contains("Summary: You asked about heat.") && !read.contains("hunter22"),
        "{read}"
    );

    // The same chat in a later export isn't added twice.
    export(&t, &[(app, "2026-05-01", &["How hot?", "Very"][..])]);
    assert!(todo().starts_with("4 of 4"));

    // A summary is quoted as a summary, and its stop goes on a map.
    let map = t.0.join("m");
    fs::create_dir_all(&map).unwrap();
    let jam = stop("inbox-jam", "Jam", "You made jam.");
    fs::write(map.join("interchange-draft.json"), format!(r#"{{{TEA},"stops":[{jam}]}}"#)).unwrap();
    let out = run(&["add", map.to_str().unwrap(), archive.to_str().unwrap()]);
    assert!(out.status.success(), "{out:?}");
    let text = fs::read_to_string(map.join("branches/tea/better-tea.md")).unwrap();
    assert!(
        text.contains("quote: Summary: You made jam.") && !text.contains("javascript"),
        "{text}"
    );
}
