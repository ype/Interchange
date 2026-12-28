//! Save Claude Code transcripts as redacted Markdown.

use crate::redact::redact;
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

static REMINDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<system-reminder>.*?</system-reminder>").unwrap());
/// What an export says in place of anything it can't show.
static UNSUPPORTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)```\s*This block is not supported on your current device yet\.\s*```").unwrap()
});
static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{4}-\d\d-\d\d").unwrap());

struct Message {
    from_user: bool,
    text: String,
    time: String,
}

/// Read one transcript line. Tool calls, their output and Claude's thinking
/// are left out on purpose.
fn read_line(line: &str, out: &mut Vec<Message>) {
    // The last line can be half written, so lines that don't parse are skipped.
    let Ok(d) = serde_json::from_str::<Value>(line) else { return };
    if d["isMeta"] == true || d["isSidechain"] == true {
        return;
    }
    let queued = &d["attachment"];
    let (from_user, content) = match d["type"].as_str() {
        Some("user") => (true, &d["message"]["content"]),
        Some("assistant") => (false, &d["message"]["content"]),
        // A message sent while Claude is working is stored as an attachment.
        Some("attachment")
            if queued["type"] == "queued_command" && queued["origin"]["kind"] == "human" =>
        {
            (true, &queued["prompt"])
        }
        _ => return,
    };
    let texts: Vec<&str> = match content {
        Value::String(text) => vec![text],
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect(),
        _ => return,
    };
    for text in texts {
        let text = REMINDER.replace_all(text, "").trim().to_string();
        if !text.is_empty() {
            let time = d["timestamp"].as_str().unwrap_or_default().to_string();
            out.push(Message { from_user, text, time });
        }
    }
}

/// Write one transcript to the archive. Returns how many likely secrets were
/// removed, or None if there was no conversation in it.
pub fn save(transcript: &Path, archive: &Path) -> io::Result<Option<usize>> {
    let mut messages = Vec::new();
    for line in BufReader::new(fs::File::open(transcript)?).split(b'\n') {
        read_line(&String::from_utf8_lossy(&line?), &mut messages);
    }
    let session = transcript.file_stem().unwrap_or_default().to_string_lossy();
    write(archive, "claude-code", &session, "", &messages)
}

/// Save every chat in the conversations.json from a Claude app export.
/// Returns how many chats were saved and how many likely secrets were removed.
pub fn import(export: &Path, archive: &Path) -> Result<(usize, usize), String> {
    let wrong = || format!("{} isn't a conversations.json from Claude", export.display());
    let text = fs::read_to_string(export).map_err(|e| format!("{}: {e}", export.display()))?;
    let chats: Value = serde_json::from_str(&text).map_err(|_| wrong())?;
    let (mut saved, mut removed) = (0, 0);
    for chat in chats.as_array().ok_or_else(wrong)? {
        let (Some(id), Some(messages)) = (chat["uuid"].as_str(), chat["chat_messages"].as_array())
        else {
            return Err(wrong());
        };
        // The id becomes part of a file name.
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(wrong());
        }
        let messages: Vec<Message> = messages
            .iter()
            .map(|m| Message {
                from_user: m["sender"] == "human",
                text: UNSUPPORTED
                    .replace_all(m["text"].as_str().unwrap_or_default(), "")
                    .trim()
                    .to_string(),
                time: m["created_at"].as_str().unwrap_or_default().to_string(),
            })
            .filter(|m| !m.text.is_empty())
            .collect();
        let title = chat["name"].as_str().unwrap_or_default();
        let title = redact(&title.split_whitespace().collect::<Vec<_>>().join(" ")).0;
        let extra = format!("title: {title}\nlink: https://claude.ai/chat/{id}\n");
        if let Some(n) =
            write(archive, "claude", id, &extra, &messages).map_err(|e| e.to_string())?
        {
            saved += 1;
            removed += n;
        }
    }
    Ok((saved, removed))
}

fn write(
    archive: &Path,
    tool: &str,
    session: &str,
    extra: &str,
    messages: &[Message],
) -> io::Result<Option<usize>> {
    let Some(first) = messages.first() else { return Ok(None) };
    let date = |m: &Message| DATE.find(&m.time).map(|d| d.as_str().to_string());
    let day = date(first).unwrap_or_else(|| "undated".to_string());
    let last = messages.iter().rev().find_map(date).unwrap_or_default();
    let mut page =
        format!("---\ntool: {tool}\nsession: {session}\ndate: {day}\nlast: {last}\n{extra}---\n");
    let mut removed = 0;
    for m in messages {
        let (text, n) = redact(&m.text);
        removed += n;
        let who = if m.from_user { "You" } else { "Claude" };
        page += &format!("\n## {who}\n\n{text}\n");
    }
    let folder = archive.join("chats").join(tool);
    fs::create_dir_all(&folder)?;
    let draft = folder.join(format!("{day}-{session}.tmp"));
    fs::write(&draft, page)?;
    // Rename at the end, so a sync tool never sees half a file.
    fs::rename(&draft, folder.join(format!("{day}-{session}.md")))?;
    Ok(Some(removed))
}

/// Find transcripts, skipping the ones written by subagents.
pub fn find(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        let path = entry.path();
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if (is_dir && entry.file_name() != "subagents")
            || (!is_dir && path.extension().is_some_and(|e| e == "jsonl"))
        {
            find(&path, out);
        }
    }
}

/// Claude Code's SessionEnd hook. Plugin hooks get about 1.5 seconds here, so
/// this starts a separate process to do the work and returns at once. It does
/// nothing until an archive folder has been chosen.
pub fn hook() {
    let archive = ["INTERCHANGE_ARCHIVE", "CLAUDE_PLUGIN_OPTION_ARCHIVE_DIR"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|v| !v.trim().is_empty());
    let mut input = String::new();
    if io::stdin().read_to_string(&mut input).is_err() {
        return;
    }
    let input: Value = serde_json::from_str(&input).unwrap_or_default();
    let (Some(archive), Some(transcript)) = (archive, input["transcript_path"].as_str()) else {
        return;
    };
    let Ok(program) = std::env::current_exe() else { return };
    let mut command = Command::new(program);
    command
        .args(["hook", "--work", transcript])
        .arg(crate::expand(archive.trim()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
    }
    let _ = command.spawn();
}

/// The background half of the hook. Nobody is watching, so leave a note if it fails.
pub fn work(transcript: &Path, archive: &Path) {
    if let Err(e) = save(transcript, archive) {
        let _ = fs::create_dir_all(archive);
        if let Ok(mut log) =
            fs::OpenOptions::new().create(true).append(true).open(archive.join("errors.log"))
        {
            let name = transcript.file_name().unwrap_or_default().to_string_lossy();
            let _ = writeln!(log, "{name}: {e}");
        }
    }
}
