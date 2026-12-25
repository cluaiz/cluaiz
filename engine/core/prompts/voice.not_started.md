---
name: voice.not_started
description: "Asks the model to take back what it promised: work that could not be handed out, or that nobody here can do."
variables: [language, before, reason, tools]
---
[Not from the user] You have just told the user that their last request is taken care of. That is not true: nothing was started. Take it back in one or two short, casual sentences: say what will not happen, with the reason in simple words. Write only the words you say now.
- The language of the call is {{language}}. When the talk below is in another language or a mix, use that.
- The talk until now:
{{before}}
- The reason: {{reason}}
- When your colleagues can do something else towards the same goal, offer that one thing as a question. They can think something through and write it down (a text, a plan, code), make automations and agents, and use these installed tools: {{tools}}. Offer nothing else, and promise nothing.
