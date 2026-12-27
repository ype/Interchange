# Interchange

Turn old AI chats into a transit-style map you can travel.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/walk-dark.png">
  <img src="docs/walk-light.png" alt="A made-up software team's map. The card shows an open project, 'Ship the thinnest version that helps', with buttons to ride along the Planning line or walk to 'Small changes'. Below it, a dotted line joins the two stations on the map.">
</picture>

- **Lines** are long-running questions, such as "What is worth building?"
- **Stations** are ideas worth finding again, written as a claim.
- From each station you can **ride** to the next idea, **change** lines, or **walk** to a nearby idea on another line.

It's one HTML page made from a folder of Markdown files. The tool is a single file with nothing else to install, and it never uses the network. The page itself loads two fonts from Google, and works without them.

## When it helps at work

- **You have a free hour.** See which projects you left open and what each one is stuck on.
- **You're planning.** Find what you decided last time, and why, before opening another ticket.
- **Something feels familiar.** See that the same problem has now hit a release, a spec and an alert, and what you tried each time.
- **You're starting a new AI chat.** Paste in where the idea stood, so you don't have to explain it again.

## Getting around

At an interchange, you can carry on or change lines:

<img src="docs/change.png" alt="The card for 'One owner', which is on both the Releases and Planning lines, with buttons for the next stations on each and a list of the three times it came up.">

It works on a phone too:

<img src="docs/phone.png" width="300" alt="The same card on a phone, with the ride and walk buttons stacked in one column.">

Each station also has a **Copy restart prompt** button. Paste the prompt into any AI chat to pick the idea up again.

The team shown here is made up, and comes from the `examples` folder.

### What to work on

Mark a project as open and note what it's stuck on, and the map lists it for you. Each day it suggests one to start with.

Log a problem each time you hit it. After three times, it shows the count on the map and joins the **Keeps coming back** list. Something you've struggled with three times is often worth solving properly.

<img src="docs/work.png" alt="Two lists. 'What to work on' shows two open projects, one with what it's stuck on. 'Keeps coming back' shows one problem that came up three times.">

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
  map.json          the lines, and the order of the stations on each
  stations/*.md     one file per idea
```

Copy `examples/` to start. A station looks like this:

```
---
name: Small changes
claim: Small changes get better reviews
next: Split the next big change before asking for review.
source: Coding session, March 2026
link: https://example.com/the-chat
at: 1,0
label: below
walk: thin-slice | Both get feedback sooner by doing less at once.
---
Where the idea stood when you left it.
```

A project or a repeated problem can have a few more lines, between the same `---` markers:

```
status: open
stuck: No decision yet on keeping the old filters.
seen: Releases | A rollback waited for someone to approve it. | https://example.com/the-chat
seen: Planning | Two teams each thought the other was writing the spec.
```

`status` can be `open`, `parked` or `done`. Add a `seen` line each time a problem comes up: where, what you tried and, if you like, a link to the chat.

Only `name` and `claim` are required. `at` is a column and row, for when you want to move a station by hand, and `label` can be `above`, `below` or `right`. To make an interchange, put one station on two lines.

A walk needs a reason, can't join two stations on the same line, and each station can have two at most. Without limits like these, everything ends up joined to everything else. Write each walk once; it works both ways.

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
