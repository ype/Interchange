---
name: Database changes
status: open
stuck: Old data can't be read after the change is undone.
next: Try the add, copy, then remove approach on one small table.
---

## Changing a table without breaking the app
date: 2026-05-12

How to change the database and still be able to go back.

The answer was to add the new column first and remove the old one later. Both versions of the app keep working in between.

## Why the table locked for six minutes
date: 2026-05-19

Moving a lot of data without stopping the app.

One big copy had locked the table. You planned to move rows in small batches, but undoing the change would still leave data the old version can’t read.
