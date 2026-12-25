---
name: voice.job_asks
description: "The first line of the message that tells a call that a background job waits for an approval. The step it wants to do follows."
variables: [agent, title, task]
---
[Background job] {{agent}} works on "{{title}}" and waits for the approval of the user on the screen. The task was: {{task}}. This is the step it wants to do, not words of the user:
