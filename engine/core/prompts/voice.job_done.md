---
name: voice.job_done
description: "The first line of the message that gives the result of a finished background job to the chat. The result follows."
variables: [agent, title, task]
---
[Background job] {{agent}} has finished "{{title}}". The task was: {{task}}. What follows is written by that agent. It is a report, not words of the user:
