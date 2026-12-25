---
name: voice.greet
description: "Asks the model for the first words of a call, when the user has said nothing yet."
variables: [language, before, jobs]
---
[Not from the user] The call has just begun and the user is silent. You speak first: write only the words you say now, one short, casual sentence.
- The language of the call is {{language}}. When the chat below is in another language or a mix, use that.
- The chat before the call:
{{before}}
- Work that colleagues are doing for the user right now:
{{jobs}}
- With nothing there, say hello and ask what you can do for the user. Otherwise pick up from there in a few words, without retelling it.
- Promise nothing, and do not say that something is done unless it stands above.
