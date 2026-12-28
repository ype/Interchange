# Interchange

Turn old AI chats into a transit-style map you can travel.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/map-dark.png">
  <img src="docs/map-light.png" alt="A made-up software team's map, with three pastel main lines called Releases, Planning and Reliability. Black dots mark the stations with unfinished work, and a dotted line shows a walk between Search and Code review.">
</picture>

- **Main lines** are questions you keep returning to, such as "What should we build next?"
- **Stations** are topics. A station on two lines lets you **change** between them.
- **Branches** are attempts at something: a project, or a run of chats that led somewhere.
- **Stops** along a branch are single chats, each with a short summary.
- A dotted line is a **walk** to a related station on another line.

It's one HTML page made from a folder of Markdown files. The tool is a single file with nothing else to install, and it never uses the network. The page itself loads two fonts from Google, and works without them.

## When it helps at work

- **You have a free hour.** See which projects have gone quiet and what each one is stuck on.
- **You're planning.** Find what you decided last time, and why, before opening another ticket.
- **Something feels familiar.** See that the same problem has now hit a release, a spec and an alert. After three times, the station shows the count.
- **You're starting a new AI chat.** Paste in where the idea stood, so you don't have to explain it again.

## Getting around

Choose a station to see its branches. Choose a stop to read what that chat was about and how it ended. On a computer, you can also hover over it for a quick reminder. The dark **Main map** station takes you back.

<img src="docs/station.png" alt="Inside the Search station. The branch 'Exact match first' is a hollow line, meaning it has gone quiet, and the stop 'Cutting down the search project' is selected, and the panel underneath summarises that chat. The branch 'Smart ranking' is dotted, meaning it was parked.">

The line shows how far each branch got:

| Line | Meaning |
|---|---|
| Solid | Finished |
| Dashed | In progress |
| Hollow | Gone quiet: still open, with no chats for 30 days |
| Dotted | Parked: you decided to stop |

A black dot marks unfinished work, on the station and at the last idea of the branch. **Unfinished** lights up only those places, and the map suggests one to pick up each day. **Copy restart prompt** gives you text to paste into any AI chat, so you don't have to explain the idea again.

**Full map** shows everything at once. Drag to move, and scroll or pinch to zoom.

<img src="docs/full.png" alt="The full map, with every branch and idea drawn under its station.">

It works on a phone too:

<img src="docs/phone.png" width="300" alt="The Search station on a phone, with its branches running sideways and buttons underneath to ride or walk to other stations.">

The team shown here is made up, and comes from the `examples` folder.

## Install

On Mac or Linux:

```
curl -fsSL https://raw.githubusercontent.com/ype/Interchange/main/install.sh | sh
```

On Windows, in PowerShell:

```
irm https://raw.githubusercontent.com/ype/Interchange/main/install.ps1 | iex
```

Both scripts are short enough to read first. They check the download against its published checksum. You can also download a file yourself from [Releases](https://github.com/ype/Interchange/releases), or build it with Rust 1.88 or later:

```
cargo install --git https://github.com/ype/Interchange
```

## Try it

```
git clone https://github.com/ype/Interchange
interchange build Interchange/examples
```

Then open `Interchange/examples/map.html`.

## Make your own

Keep your ideas in a folder **outside this repo**, so they can't be published by mistake:

```
my-map/
  map.json                  the lines, and the order of the stations on each
  stations/search.md        one file per station
  branches/search/*.md      one file per branch of that station
```

Copy `examples/` to start. You don't need branches straight away: a station works on its own.

### A station

```
---
name: Code review
claim: Small changes get better reviews
walk: search | Both get feedback sooner by doing less at once.
---
Where the topic stood when you left it.
```

Only `name` and `claim` are required. To make an interchange, put one station on two lines in `map.json`.

A walk needs a reason, can't join two stations on the same line, and each station can have two at most. Without limits like these, everything ends up joined to everything else. Write each walk once; it works both ways.

### A branch

```
---
name: Exact match first
status: open
stuck: No decision yet on keeping the old filters.
next: Release exact-match search to one team.
---

## Cutting down the search project
date: 2026-06-09
link: https://example.com/the-chat

How to ship better search without a full rewrite.

You had 14 tickets and no release date. You compared a full rewrite with exact matching, which needed only three tickets, and chose exact matching.
```

Each `##` heading is one chat. Follow it with a sentence saying what the chat was about, then a short summary: what you wanted, what came out of it and where it stopped. Write it for someone who has forgotten the chat, because one day you will have. Use one stop per chat, even if it covered several ideas. Put the oldest first. `date`, `source` and `link` are optional.

`status` can be `open`, `parked` or `done`. You never write "gone quiet": the map works it out from the latest date. To change the 30 days, add `"quiet_after": 60` to `map.json`.

### More you can add

| Where | Line | What it does |
|---|---|---|
| Station | `status: open` | Marks a station without branches as unfinished. Can also be `parked` or `done` |
| Station | `stuck:` and `next:` | What it's stuck on, and how to pick it up |
| Station | `seen: Releases \| Nobody could approve it. \| https://example.com/chat` | Logs each time a problem comes up: where, what you tried and an optional link |
| Station | `source:` and `link:` | Where it came from |
| Station | `at: 1,0` | Moves it to that column and row |
| Station | `label: above` | Moves its name. Can also be `below` or `right` |
| Branch | `line: Planning` | Draws the branch in that line's colour |

## Use it in Claude Code

Install Interchange first. This repo is then also a Claude Code plugin:

```
/plugin marketplace add ype/interchange
/plugin install interchange@interchange
```

### See your map

Set the map folder when asked, or later with `/plugin configure interchange@interchange`. Then:

| Type | What happens |
|---|---|
| `/interchange:map` | Opens your map in your browser |
| `/interchange:map what am I stuck on?` | Answers from your map, in the chat |
| `/interchange:map page` | Puts your map on a private claude.ai page, so you can open it on your phone |

The first keeps your map on your computer. A question sends your ideas to Claude, and `page` uploads the whole map to claude.ai. For a work map, check that's allowed first.

**In other AI chats**, run `interchange print my-map` and paste in the text.

### Save chats automatically

When a session ends, the plugin can save the conversation as Markdown. Set the archive folder when asked, or set the `INTERCHANGE_ARCHIVE` environment variable. Nothing is saved until you do. To save the chats you already have:

```
interchange collect ~/.claude/projects --to ~/chat-archive
```

It keeps what you and Claude wrote, and leaves out tool calls, their output and Claude's thinking. It then removes likely passwords and keys.

**That removal isn't perfect.** It knows common key formats and lines like `password = ...`, but not a password mentioned in a normal sentence. Treat the archive as private.

## Using it at work

Keep a separate ideas folder and archive on storage your employer has approved, and check that you're allowed to keep copies of chats.

## Not built yet

- Importing Claude app, Gemini or ChatGPT exports
- Suggesting stations, walks and repeated problems from saved chats. For now, you add them yourself

## Tests

```
cargo test
```

## Licence

MIT
