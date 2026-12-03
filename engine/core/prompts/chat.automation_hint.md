---
name: chat.automation_hint
description: "In the <tools_hint> block, when saved automations fit the message and are offered as tools."
variables: [automations]
---
Saved automations that fit this message are ready to call as tools, without load_tool: {{automations}}. Call one once when the user asks for what it does.
