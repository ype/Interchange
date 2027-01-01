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

It's one HTML page made from a folder of Markdown files. The tool is a single file with nothing else to install. It stays off the network unless you turn on [daily updates](#add-new-chats-every-day) or keep your [inbox](#bring-in-chats-from-other-apps) in a Git repo. The page itself loads two fonts from Google, and works without them.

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

### Fixing the map

Open the map with `interchange open my-map` or `/interchange:map`, and each stop gets two more buttons:

- **Move** sends it to another branch or station.
- **Archive** takes it off the map. Search still finds it, and **Put it back** returns it. You can archive a whole station too.

Each change is saved in your Markdown files straight away, and **Undo** reverses the last one. To do this, Interchange runs a small private server that only your browser can reach. It stops two hours after you close the map. A copy of the page, such as one on your phone, is only for looking.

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

In Claude Code, [`/interchange:index`](#build-your-map-from-your-chats) can build one from your chats. To write it by hand:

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
| Station or stop | `archived: 2026-07-01` | Takes it off the map. Delete the line to bring it back |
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

### Build your map from your chats

`/interchange:index` reads your saved chats and puts them on your map. Set both the map folder and the archive folder first, and [save some chats](#save-chats-automatically).

1. It reads the newest 40 chats that aren't on the map yet, in a shortened form. For more or fewer, type `/interchange:index 100`.
2. The first time, it suggests lines and stations and asks if they look right.
3. It writes one stop for each chat: what you wanted, what came out of it and how it ended. It leaves out chats with nothing to return to.
4. It opens your map. **Show new** lights up what was just added, each with a quote from the chat.

Run it again whenever you like. It carries on from where it stopped, and a chat that has continued since gets a new summary.

When a chat fits none of your stations, it makes a new one and marks it as new.

**Your changes are safe.** It adds to your files, but never rewrites a stop you've edited, and never brings back one you've deleted. A summary is only added if its quote is in the chat word for word, but it can still be wrong in other ways. To fix one, edit its file.

**It sends the chats it reads to Claude, and uses your Claude plan.** Expect about 800 words a chat. Nothing is read until you run it, or turn on daily updates.

### Add new chats every day

Run `/plugin configure interchange@interchange` and set **Add new chats every (days)** to `1`, or any other number of days. Then, when you start Claude Code and a run is due, Interchange adds up to 10 new chats in the background. Make your first map with `/interchange:index` before you turn this on.

- **It uses your Claude plan.** If there's nothing new, it costs nothing.
- **Nobody is asked anything.** A chat that fits nowhere gets a new station, one a run at most. Move or archive what you don't like. Chats it can't understand are kept for the next time you run `/interchange:index`.
- **Claude gets no tools for this**, so nothing written in an old chat can make it act on your computer.
- **If a run fails**, Claude Code tells you the next time you start it, and so does the map.

To use your own scheduler instead, have it run `interchange daily my-map ~/chat-archive`.

### Save chats automatically

When a session ends, the plugin can save the conversation as Markdown. Set the archive folder when asked, or set the `INTERCHANGE_ARCHIVE` environment variable. Nothing is saved until you do. Claude Code deletes chats after 30 days unless you change its settings, so it's worth doing early. To save the chats you already have:

```
interchange collect ~/.claude/projects --to ~/chat-archive
```

To add chats from the Claude app, export your data from its [privacy settings](https://claude.ai/settings/privacy), unzip it, and run:

```
interchange collect conversations.json --to ~/chat-archive
```

### Bring in chats from other apps

Set an **Inbox** in the plugin's settings, and anything left there as a Markdown file is picked up by `/interchange:index` and daily updates. It can be:

- a folder on your computer
- a folder that Google Drive, Dropbox, iCloud or OneDrive keeps in sync. This needs that service's desktop app
- a folder in an Obsidian vault
- the address of a Git repo, such as `https://github.com/you/chat-inbox`. It uses the login Git already has, and only reads

A file can hold one note, or several summaries like this:

```
## Cutting down the search project
date: 2026-06-09
link: https://claude.ai/chat/...
quote: Exact matching only needs three tickets.

You wanted to ship better search without a full rewrite, and chose exact matching.
```

Only the heading, one of those three lines and some text are needed. For a whole chat, put `## You` and `## Claude` above each message, with a blank line after. Use a folder of its own, because every note inside is treated as a chat. Google Docs can't be read, so save as Markdown.

Interchange can't check a summary against the chat it came from, so the map shows its quote as coming from a summary.

### What gets saved

When it saves a chat, Interchange keeps what you and Claude wrote, and leaves out tool calls, their output and Claude's thinking. It then removes likely passwords and keys.

**That removal isn't perfect.** It knows common key formats and lines like `password = ...`, but not a password mentioned in a normal sentence. Treat the archive as private.

## Using it at work

Keep a separate ideas folder and archive on storage your employer has approved, and check that you're allowed to keep copies of chats.

## Not built yet

- Importing Gemini or ChatGPT exports
- Collecting chats from the Claude app by itself. You can export them, or have something leave summaries in your inbox

## Tests

```
cargo test
```

## Licence

MIT
