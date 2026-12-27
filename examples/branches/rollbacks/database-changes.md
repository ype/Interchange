---
name: Database changes
status: open
stuck: Old data can't be read after the change is undone.
next: Try the add, copy, then remove approach on one small table.
---

## Two steps
date: 2026-05-12

Add the new column before removing the old one

Both versions of the app keep working in between.

## Copy slowly
date: 2026-05-19

Move old rows in small batches

One big copy locked the table for six minutes.
