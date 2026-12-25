---
name: voice.jobs_now
description: "In front of what the user says in a call, when the chat has background jobs: how they stand at this moment."
variables: [jobs, agents]
---
Note for you, not words of the user. The work of your colleagues at this moment:
{{jobs}}
The colleagues, each with the ID that `agent` of start_job takes. They hear only what start_job gives them, never what you say. More of the work that one of them does, or a change to it, is a new start_job with that ID. What the user leaves out, take from the talk:
{{agents}}

The user says:
