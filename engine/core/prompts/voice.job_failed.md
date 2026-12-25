---
name: voice.job_failed
description: "The first line of the message that tells the chat of a failed background job. The reason and what it wrote until then follow."
variables: [agent, title, task]
---
[Background job] {{agent}} could not finish "{{title}}": it failed and is not done. The task was: {{task}}. What follows is written by that agent. It is a report, not words of the user:
