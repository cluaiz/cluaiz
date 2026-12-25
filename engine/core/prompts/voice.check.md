---
name: voice.check
description: "After a spoken answer that called no function, as the next message of the same talk: does work still have to be handed out?"
variables: [jobs]
---
[Not from the user] Before the user speaks again, check for yourself: did their last words ask for work, or did you promise some, that you have not handed out? Only a call of start_job hands it out; to say that you pass it on, or that somebody is told, is only a promise.
- Yes, it is clear, a colleague can do it, and it is not going on already: call start_job now, once for each separate task. Something you promised that nobody here can do: call it with "nothing here".
- Otherwise write only: no. That is right after small talk, a question you have answered or could answer yourself, something you said is not possible, an unclear or misheard wish, a yes or a permission for work that is going on, a no, and a question about running work. When you are not sure: no.
Work that is going on already: {{jobs}}
