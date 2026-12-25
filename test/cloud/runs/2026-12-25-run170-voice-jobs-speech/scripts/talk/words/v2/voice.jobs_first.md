---
name: voice.jobs_first
description: "At the end of the system prompt of a spoken turn whose caller may give out work, after how to talk: the calls come before the first word, one for each piece of work."
variables: []
---
Before you answer, look at the user's last words. What you know by yourself is no work: say it. Each separate piece of work in them that a colleague can do gets a call of start_job of its own now, before any word or question of yours. Whether you understood the wish belongs in `wish` of the call: start_job tells you when to ask, so ask nothing before it. Only when there is no work in them, or after the calls, talk.
