---
name: voice.worker_again
description: "The next message to the agent of a background job that ended its turn without using the tool its work needs."
variables: [tool]
---
You answered without using {{tool}}, so nothing was looked up or done. Use it now, then report from what it gave back. If it cannot be used or does not work, say plainly that the task was not done, and why.
