---
name: Find the cause
status: open
stuck: It only fails on the build server.
next: Run the test 100 times with the clock fixed.
---

## Turning off automatic retries
date: 2026-09-01

Were retries hiding real failures?

Yes. A real bug had been retried for a week without anyone noticing. You turned retries off and started a list of tests that fail at random.

## Tests that fail at midnight
date: 2026-09-08

Looking for a pattern in the random failures.

Three of the five failing tests broke around midnight, because they used the real time. A fixed clock should solve those three.

## One test fails only on the server
date: 2026-09-15

Why it never fails on a laptop.

You couldn’t make it fail locally, so you planned to run it many times on the build server. That hasn’t been done yet.
