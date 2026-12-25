---
name: voice.jobs_now
description: "In front of what the user says in a call, when the chat has background jobs: how they stand at this moment."
variables: [jobs, agents]
---
Note for you, not words of the user. The work of your colleagues at this moment:
{{jobs}}
The colleagues, each with the ID that `agent` of start_job takes. More work of a kind that one of them does goes to that one:
{{agents}}

The user says:
