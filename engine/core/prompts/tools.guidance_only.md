---
name: tools.guidance_only
description: "Around the instructions of a loaded tool that has no function (a skill), and the result when the model calls it anyway."
variables: [tool]
---
"{{tool}}" is guidance, not a function: there is nothing to call. Answer the user now, following it.
