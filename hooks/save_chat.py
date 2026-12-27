#!/usr/bin/env python3
"""Claude Code SessionEnd hook: save this chat to your archive as redacted Markdown.

Plugin SessionEnd hooks get about 1.5 seconds, so this starts a separate
process to do the work and exits at once. It does nothing until you choose an
archive folder.
"""
import json
import os
import subprocess
import sys
from datetime import datetime
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))


def archive_folder():
    return os.environ.get("INTERCHANGE_ARCHIVE") or os.environ.get("CLAUDE_PLUGIN_OPTION_ARCHIVE_DIR")


def work(transcript, archive):
    try:
        from interchange import save_chat
        save_chat(transcript, archive)
    except Exception as e:  # nobody is watching, so leave a note
        folder = Path(archive).expanduser()
        folder.mkdir(parents=True, exist_ok=True)
        with open(folder / "errors.log", "a", encoding="utf-8") as f:
            f.write(f"{datetime.now():%Y-%m-%d %H:%M} {Path(transcript).name}: {type(e).__name__}\n")


def main():
    if len(sys.argv) == 4 and sys.argv[1] == "--work":
        return work(sys.argv[2], sys.argv[3])
    archive = archive_folder()
    try:
        transcript = json.load(sys.stdin).get("transcript_path")
    except (json.JSONDecodeError, AttributeError):
        return
    if not archive or not transcript:
        return
    quiet = dict(stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if os.name == "nt":
        quiet["creationflags"] = subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP
    else:
        quiet["start_new_session"] = True
    subprocess.Popen([sys.executable, __file__, "--work", transcript, archive], **quiet)


if __name__ == "__main__":
    main()
