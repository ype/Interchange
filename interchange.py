#!/usr/bin/env python3
"""Interchange: turn a folder of Markdown ideas into a transit-style map you can travel.

  interchange.py build FOLDER [-o map.html]    check the folder, then write the map
  interchange.py check FOLDER                  only check it
  interchange.py collect SOURCE --to ARCHIVE   save Claude Code transcripts as clean Markdown

Python 3.9+, no other packages, no network access.
"""
import argparse
import json
import re
import sys
from pathlib import Path

from redact import redact

HERE = Path(__file__).resolve().parent
COL, ROW, PAD = 150, 130, 80
MAX_WALKS = 2
PALETTE = [["#dc241f", "#ff5a50"], ["#00782a", "#2fc062"], ["#0072bc", "#3fa9f5"], ["#c79200", "#ffd329"],
           ["#8a1a6b", "#e06fc0"], ["#9c5a1c", "#d08a45"], ["#00857c", "#35c9bd"], ["#5b6470", "#a9b3c1"]]


class MapError(Exception):
    """One or more problems in the ideas folder."""


def read_station(path):
    """Read `key: value` lines between --- markers, then the body."""
    text = path.read_text(encoding="utf-8").replace("\r\n", "\n")
    match = re.match(r"---\n(.*?)\n---\n?(.*)", text, re.S)
    if not match:
        raise MapError(f"{path.name}: must start with details between two --- lines")
    s = {"id": path.stem, "walks": [], "about": match[2].strip()}
    for line in match[1].splitlines():
        if not line.strip():
            continue
        key, sep, value = line.partition(":")
        key, value = key.strip(), value.strip()
        if not sep:
            raise MapError(f"{path.name}: can't read the line {line!r}")
        if key == "walk":
            to, _, why = value.partition("|")
            s["walks"].append({"to": to.strip(), "why": why.strip()})
        elif key == "at":
            try:
                col, row = (float(n) for n in value.split(","))
            except ValueError:
                raise MapError(f"{path.name}: 'at' should look like 2,1") from None
            s["at"] = (col, row)
        else:
            s[key] = value
    return s


def load(folder):
    folder = Path(folder)
    try:
        config = json.loads((folder / "map.json").read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise MapError(f"No map.json in {folder}") from None
    except json.JSONDecodeError as e:
        raise MapError(f"map.json isn't valid JSON: {e}") from None
    problems, stations = [], {}
    for path in sorted((folder / "stations").glob("*.md")):
        try:
            stations[path.stem] = read_station(path)
        except MapError as e:
            problems.append(str(e))
    lines = config.get("lines", [])
    if not lines:
        problems.append("map.json has no lines")
    for s in stations.values():
        if not re.fullmatch(r"[a-z0-9-]+", s["id"]):
            problems.append(f"{s['id']}.md: use only a-z, 0-9 and - in file names")
        problems += [f"{s['id']}.md: missing '{k}'" for k in ("name", "claim") if not s.get(k)]
        if s.get("link") and not re.match(r"https?://", s["link"]):
            problems.append(f"{s['id']}.md: 'link' must start with http:// or https://")
        s["lines"] = [n for n, line in enumerate(lines) if s["id"] in line.get("stations", [])]
        if not s["lines"]:
            problems.append(f"{s['id']}.md: isn't on any line in map.json")
    for line in lines:
        ids = line.get("stations", [])
        if not line.get("name") or not ids:
            problems.append("map.json: every line needs a name and at least one station")
        problems += [f"{line.get('name')} line: no file stations/{i}.md" for i in ids if i not in stations]
        if len(ids) != len(set(ids)):
            problems.append(f"{line.get('name')} line: lists a station twice")
    # A walk is written once and works both ways.
    walks = {i: {} for i in stations}
    for s in stations.values():
        for w in s["walks"]:
            to = w["to"]
            if to not in stations or to == s["id"]:
                problems.append(f"{s['id']}.md: walks to '{to}', which isn't another station")
                continue
            if not w["why"]:
                problems.append(f"{s['id']}.md: the walk to '{to}' needs a reason after |")
            if set(s["lines"]) & set(stations[to]["lines"]):
                problems.append(f"{s['id']}.md: '{to}' is on the same line, so ride there instead")
            walks[s["id"]][to] = walks[to][s["id"]] = w["why"]
    for i, w in walks.items():
        if len(w) > MAX_WALKS:
            problems.append(f"{i}.md: has {len(w)} walks, and the limit is {MAX_WALKS}. Keep the closest ones")
        stations[i]["walks"] = [{"to": to, "why": why} for to, why in w.items()]
    if problems:
        raise MapError("\n".join(problems))
    return config, stations


def place(lines, stations):
    """Give every station a grid cell. `at` wins; the rest fill in along their line's row."""
    cells = {i: s["at"] for i, s in stations.items() if "at" in s}
    for row, line in enumerate(lines):
        col = -1
        for i in line["stations"]:
            if i not in cells:
                col += 1
                while (col, row) in cells.values():
                    col += 1
                cells[i] = (col, row)
            col = max(col, int(cells[i][0]))
    return {i: (round(PAD + c * COL), round(PAD + r * ROW)) for i, (c, r) in cells.items()}


def route(points):
    """Join points using only horizontal, vertical and 45-degree lines."""
    path = [points[0]]
    for (x1, y1), (x2, y2) in zip(points, points[1:]):
        dx, dy = x2 - x1, y2 - y1
        d = min(abs(dx), abs(dy))
        if d:
            path.append((x2 - (d if dx > 0 else -d), y2 - (d if dy > 0 else -d)))
        path.append((x2, y2))
    return [p for n, p in enumerate(path) if n == 0 or p != path[n - 1]]


def two_lines(name):
    """Split a long name into two lines of similar length."""
    words = name.split()
    if len(name) <= 11 or len(words) < 2:
        return [name]
    cuts = [(" ".join(words[:n]), " ".join(words[n:])) for n in range(1, len(words))]
    return list(min(cuts, key=lambda c: max(map(len, c))))


def build(folder):
    config, stations = load(folder)
    lines, xy = config["lines"], place(config["lines"], stations)
    taken = {}
    for i, p in xy.items():
        if p in taken:
            raise MapError(f"{i}.md and {taken[p]}.md are in the same place. Change 'at' in one of them")
        taken[p] = i
    out, upright = [], set()
    for n, line in enumerate(lines):
        path = route([xy[i] for i in line["stations"]])
        for a, b in zip(path, path[1:]):
            if a[0] == b[0]:
                upright |= {a, b}
        first = next((i for i in line["stations"] if len(stations[i]["lines"]) == 1), line["stations"][0])
        out.append({"name": line["name"], "question": line.get("question", ""), "stations": line["stations"],
                    "color": line.get("color") or PALETTE[n % len(PALETTE)], "path": path,
                    "tag": [xy[first][0] - 14, xy[first][1] - 32]})
    data = {"title": config.get("title", "Idea map"), "note": config.get("note", ""), "lines": out,
            "width": max(x for x, _ in xy.values()) + PAD, "height": max(y for _, y in xy.values()) + 62,
            "stations": [{"id": i, "x": xy[i][0], "y": xy[i][1], "label": two_lines(s["name"]),
                          "side": s.get("label") or ("right" if xy[i] in upright else "below"),
                          **{k: s.get(k, "") for k in ("name", "claim", "about", "next", "source", "link")},
                          "lines": s["lines"], "walks": s["walks"]} for i, s in stations.items()]}
    title = data["title"].replace("&", "&amp;").replace("<", "&lt;")
    page = (HERE / "template.html").read_text(encoding="utf-8")
    blob = json.dumps(data, ensure_ascii=False, indent=0).replace("<", "\\u003c")
    return page.replace("__TITLE__", title).replace("__DATA__", blob), data


# ---- Claude Code transcripts ----

def messages(path):
    """Yield (speaker, text). Tool calls and their output are left out on purpose."""
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            try:
                d = json.loads(line)
            except json.JSONDecodeError:
                continue  # the last line can be half written
            if not isinstance(d, dict):
                continue
            # A message sent while Claude is working is stored as an attachment.
            queued = d.get("attachment")
            if d.get("type") == "attachment" and isinstance(queued, dict) and queued.get("type") == "queued_command" \
                    and (queued.get("origin") or {}).get("kind") == "human":
                d = {**d, "type": "user", "message": {"content": queued.get("prompt")}}
            if d.get("type") not in ("user", "assistant") \
                    or d.get("isMeta") or d.get("isSidechain"):
                continue
            message = d.get("message")
            content = message.get("content") if isinstance(message, dict) else None
            if isinstance(content, str):
                content = [{"type": "text", "text": content}]
            for block in content or []:
                if isinstance(block, dict) and block.get("type") == "text":
                    text = re.sub(r"<system-reminder>.*?</system-reminder>", "", block.get("text") or "", flags=re.S)
                    if text.strip():
                        yield d["type"], text.strip(), d.get("timestamp", "")


def save_chat(transcript, archive):
    """Write one transcript as redacted Markdown. Returns (file, items removed), or None if empty."""
    transcript = Path(transcript)
    chat = list(messages(transcript))
    if not chat:
        return None
    day = chat[0][2][:10]
    if not re.fullmatch(r"\d{4}-\d\d-\d\d", day):
        day = "undated"
    parts = [f"---\ntool: claude-code\nsession: {transcript.stem}\ndate: {day}\n---\n"]
    removed = 0
    for who, text, _ in chat:
        text, n = redact(text)
        removed += n
        parts.append(f"## {'You' if who == 'user' else 'Claude'}\n\n{text}\n")
    folder = Path(archive).expanduser() / "chats" / "claude-code"
    folder.mkdir(parents=True, exist_ok=True)
    target = folder / f"{day}-{transcript.stem}.md"
    draft = target.with_suffix(".tmp")
    draft.write_text("\n".join(parts), encoding="utf-8")
    draft.replace(target)  # so a sync tool never sees half a file
    return target, removed


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name in ("build", "check"):
        p = sub.add_parser(name)
        p.add_argument("folder")
        if name == "build":
            p.add_argument("-o", "--out")
    p = sub.add_parser("collect")
    p.add_argument("source", help="a .jsonl transcript, or a folder such as ~/.claude/projects")
    p.add_argument("--to", required=True)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "collect":
            src = Path(a.source).expanduser()
            if not src.exists():
                raise MapError(f"{src} doesn't exist")
            files = [src] if src.is_file() else [f for f in sorted(src.rglob("*.jsonl")) if "subagents" not in f.parts]
            done = [r for r in (save_chat(f, a.to) for f in files) if r]
            print(f"Saved {len(done)} chats and removed {sum(n for _, n in done)} likely secrets.")
            return 0
        page, data = build(a.folder)
        summary = f"{len(data['stations'])} stations on {len(data['lines'])} lines"
        if a.cmd == "check":
            print(f"All good: {summary}.")
        else:
            out = Path(a.out) if a.out else Path(a.folder) / "map.html"
            out.write_text(page, encoding="utf-8")
            print(f"Wrote {out}: {summary}.")
        return 0
    except MapError as e:
        print(e, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
