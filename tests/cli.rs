use std::fs;
use std::io::Write;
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
        for f in fs::read_dir(example.join("stations")).unwrap().flatten() {
            fs::copy(f.path(), t.0.join("stations").join(f.file_name())).unwrap();
        }
        t
    }

    fn edit(&self, station: &str, old: &str, new: &str) {
        let path = self.0.join("stations").join(station);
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
    let walk = "walk: thin-slice | Both get feedback sooner by doing less at once.";
    t.edit("small-changes.md", walk, "walk: undo-first | x");
    assert!(t.problem().contains("same line"));
    t.edit("small-changes.md", "walk: undo-first | x", "walk: thin-slice");
    assert!(t.problem().contains("needs a reason"));
    let three = "walk: thin-slice | x\nwalk: runbook-test | x\nwalk: flaky-tests | x";
    t.edit("small-changes.md", "walk: thin-slice", three);
    assert!(t.problem().contains("limit is 2"));
}

#[test]
fn text_cannot_break_the_page() {
    let t = Temp::with_example("escape");
    t.edit(
        "runbook-test.md",
        "The steps made",
        "</script><script>alert(1)</script> __DATA__ The steps made",
    );
    assert!(run(&["build", t.0.to_str().unwrap()]).status.success());
    assert!(!fs::read_to_string(t.0.join("map.html")).unwrap().contains("<script>alert"));
    t.edit("runbook-test.md", "source:", "link: javascript:alert(1)\nsource:");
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
    t.edit("say-no-early.md", "status: parked", "status: maybe");
    assert!(t.problem().contains("open, parked or done"));
    t.edit("say-no-early.md", "status: maybe", "seen: Garage");
    assert!(t.problem().contains("where | what you tried"));
    t.edit("say-no-early.md", "seen: Garage", "seen: Garage | Oiled it | javascript:alert(1)");
    assert!(t.problem().contains("must start with http"));
}

#[test]
fn print_gives_every_idea_once() {
    let t = Temp::with_example("print");
    let text = String::from_utf8(run(&["print", t.0.to_str().unwrap()]).stdout).unwrap();
    assert_eq!(text.matches("Name one owner before work starts").count(), 1);
    for part in [
        "## Releases line: How do we ship without drama?",
        "- Lines: Releases and Planning",
        "- Status: open\n- Stuck on: No decision yet",
        "- Came up in Reliability: An alert went",
        "- Walk to Thin slice: Both get feedback",
    ] {
        assert!(text.contains(part), "{part}");
    }
}

#[test]
fn open_without_a_screen_says_where_the_file_is() {
    let t = Temp::with_example("open");
    let out = interchange().arg("open").arg(&t.0).env("SSH_CONNECTION", "x").output().unwrap();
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
    let out = command.env_remove("SSH_CONNECTION").output().unwrap();
    assert!(String::from_utf8(out.stdout).unwrap().contains("Opened it"));
    let opened = fs::read_to_string(t.0.join("xdg-open.log")).unwrap();
    assert_eq!(Path::new(opened.trim()), t.0.join("map.html"));
}

#[test]
fn windows_line_endings_work() {
    let t = Temp::with_example("crlf");
    let path = t.0.join("stations/runbook-test.md");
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
