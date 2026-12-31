## Cluaiz Engine 0.4.0

**379 commits** from [`f59fc91d`](https://github.com/cluaiz/cluaiz/commit/f59fc91d) (2026-12-16) to [`45346904`](https://github.com/cluaiz/cluaiz/commit/45346904) (2026-12-31). Every commit is listed below; click a hash to open it on GitHub.

[Changelog](https://github.com/cluaiz/cluaiz/blob/main/CHANGELOG.md) · [Compare v0.3.0...v0.4.0](https://github.com/cluaiz/cluaiz/compare/v0.3.0...v0.4.0)

### At a glance

| Kind | Commits |
|---|---:|
| New features | 136 |
| Fixes | 132 |
| Refactors, build, CI and cleanup | 18 |
| Docs | 40 |
| Tests | 53 |
| **Total** | **379** |

### Areas

| Area | New | Fixed | Updated |
|---|---:|---:|---:|
| [Memory, sessions and storage](#memory-sessions-and-storage) | 25 | 21 | 1 |
| [OS sandbox and security](#os-sandbox-and-security) | 2 | 11 | 0 |
| [Voice calls](#voice-calls) | 20 | 16 | 1 |
| [Websites, HTTP and plugins](#websites-http-and-plugins) | 19 | 7 | 1 |
| [MCP](#mcp) | 2 | 4 | 1 |
| [Model loading and planner](#model-loading-and-planner) | 3 | 4 | 0 |
| [Chat, tool calls and structured output](#chat-tool-calls-and-structured-output) | 9 | 17 | 1 |
| [Agents and automation](#agents-and-automation) | 28 | 12 | 3 |
| [API and CEP](#api-and-cep) | 19 | 8 | 0 |
| [Speech, vision, documents and cloud providers](#speech-vision-documents-and-cloud-providers) | 3 | 16 | 0 |
| [CLI, logs and installer](#cli-logs-and-installer) | 6 | 14 | 8 |
| [Build, CI and cleanup](#build-ci-and-cleanup) | 0 | 2 | 2 |
| [Docs](#docs) | | | 40 |
| [Tests](#tests) | | | 53 |

### Memory, sessions and storage

**New**

- Log each finished automation run · [`f9bcb1f0`](https://github.com/cluaiz/cluaiz/commit/f9bcb1f0) · 2026-12-21
- Filter sessions.list by parent and kind · [`707c7d6a`](https://github.com/cluaiz/cluaiz/commit/707c7d6a) · 2026-12-22
- Choose how much a model thinks before a spoken answer · [`2cb22e19`](https://github.com/cluaiz/cluaiz/commit/2cb22e19) · 2026-12-23
- A changed record keeps the fields of a later version · [`e91b82cb`](https://github.com/cluaiz/cluaiz/commit/e91b82cb) · 2026-12-29
- A project saves its owner and organisation, and what lies in it follows the project · [`c2505f6a`](https://github.com/cluaiz/cluaiz/commit/c2505f6a) · 2026-12-29
- One rule says who may open, change or manage a thing · [`3ed06679`](https://github.com/cluaiz/cluaiz/commit/3ed06679) · 2026-12-29
- One set of prompts per Engine, connections named by their project alone · [`7fb9bd37`](https://github.com/cluaiz/cluaiz/commit/7fb9bd37) · 2026-12-29
- A note, a version, a message and a usage line name who made them · [`4fc2854b`](https://github.com/cluaiz/cluaiz/commit/4fc2854b) · 2026-12-29
- The projects of a removed organisation go back to their owners · [`265ecd35`](https://github.com/cluaiz/cluaiz/commit/265ecd35) · 2026-12-29
- A note is for who made it, a note of a chat for who may open the chat · [`17d246ef`](https://github.com/cluaiz/cluaiz/commit/17d246ef) · 2026-12-29
- A project is for its owner and its organisation, also in a chat · [`95bfd678`](https://github.com/cluaiz/cluaiz/commit/95bfd678) · 2026-12-29
- A chat is put only into a project its caller may open · [`d3224bd4`](https://github.com/cluaiz/cluaiz/commit/d3224bd4) · 2026-12-29
- Add storage.usage scanner · [`08f876ed`](https://github.com/cluaiz/cluaiz/commit/08f876ed) · 2026-12-29
- Add background cache and register storage.usage · [`3e33fd92`](https://github.com/cluaiz/cluaiz/commit/3e33fd92) · 2026-12-29
- The chat of an item is named to those who may open it · [`e8674c44`](https://github.com/cluaiz/cluaiz/commit/e8674c44) · 2026-12-29
- A star and a pin are kept for each person · [`afd195d8`](https://github.com/cluaiz/cluaiz/commit/afd195d8) · 2026-12-29
- A removal takes the whole folder out in one step · [`b08459f3`](https://github.com/cluaiz/cluaiz/commit/b08459f3) · 2026-12-29
- The record names the owner and the organisation of an item · [`646abfc4`](https://github.com/cluaiz/cluaiz/commit/646abfc4) · 2026-12-29
- One place for every item, each its owner's · [`c5133b0a`](https://github.com/cluaiz/cluaiz/commit/c5133b0a) · 2026-12-29
- A late save does not bring back a deleted item · [`1e858656`](https://github.com/cluaiz/cluaiz/commit/1e858656) · 2026-12-29
- No Trash of its own, delete removes the item · [`94e134dd`](https://github.com/cluaiz/cluaiz/commit/94e134dd) · 2026-12-29
- The artifacts of a removed organisation go to their owners' Personal · [`e2796a7f`](https://github.com/cluaiz/cluaiz/commit/e2796a7f) · 2026-12-29
- System.info names the saved records that cannot be read · [`bb422ed3`](https://github.com/cluaiz/cluaiz/commit/bb422ed3) · 2026-12-29
- Join the storage usage and the way things are deleted · [`551bba9a`](https://github.com/cluaiz/cluaiz/commit/551bba9a) · 2026-12-29
- Chats and artifacts go into the bin or permanently · [`9f357a80`](https://github.com/cluaiz/cluaiz/commit/9f357a80) · 2026-12-29

**Fixed**

- Outbox reads and header syncs under the session lock · [`bce28285`](https://github.com/cluaiz/cluaiz/commit/bce28285) · 2026-12-22
- Outbox reads hold no lock across the network · [`7268e959`](https://github.com/cluaiz/cluaiz/commit/7268e959) · 2026-12-23
- Optimistic outbox reads with a change counter · [`267f2a16`](https://github.com/cluaiz/cluaiz/commit/267f2a16) · 2026-12-23
- Keep a changed session header before the last seq is written · [`fcb36002`](https://github.com/cluaiz/cluaiz/commit/fcb36002) · 2026-12-23
- One text a model cannot embed holds back no other · [`3077665c`](https://github.com/cluaiz/cluaiz/commit/3077665c) · 2026-12-25
- Notes of a chat are found by those who may open it · [`08880e48`](https://github.com/cluaiz/cluaiz/commit/08880e48) · 2026-12-29
- A record that cannot be read is left out, named and never written over · [`71c3c70a`](https://github.com/cluaiz/cluaiz/commit/71c3c70a) · 2026-12-29
- A record's file is on disk before it takes the place of the old one · [`774db931`](https://github.com/cluaiz/cluaiz/commit/774db931) · 2026-12-29
- Two Engines may write one record of a database at the same moment · [`654e68bf`](https://github.com/cluaiz/cluaiz/commit/654e68bf) · 2026-12-29
- A store files a session header without asking another store · [`e851bd1f`](https://github.com/cluaiz/cluaiz/commit/e851bd1f) · 2026-12-29
- Use a bin only where somebody empties it, and one function for every delete · [`83da756b`](https://github.com/cluaiz/cluaiz/commit/83da756b) · 2026-12-29
- Save a setting after the broken settings file was deleted · [`98cc265a`](https://github.com/cluaiz/cluaiz/commit/98cc265a) · 2026-12-29
- Count the artifacts where they are, and count again after a minute · [`faab9881`](https://github.com/cluaiz/cluaiz/commit/faab9881) · 2026-12-29
- Count only a missing bin as no bin, on every system · [`027c0ac0`](https://github.com/cluaiz/cluaiz/commit/027c0ac0) · 2026-12-30
- A file in a project goes the way of its owner · [`8790930a`](https://github.com/cluaiz/cluaiz/commit/8790930a) · 2026-12-30
- Show the disk on Windows, and count a home in the backup folder once · [`1de5aaaf`](https://github.com/cluaiz/cluaiz/commit/1de5aaaf) · 2026-12-30
- On another disk of Linux ask what can be written, before a bin is used · [`d316caf5`](https://github.com/cluaiz/cluaiz/commit/d316caf5) · 2026-12-30
- Items saved within one millisecond keep their order in a list · [`67aad612`](https://github.com/cluaiz/cluaiz/commit/67aad612) · 2026-12-31
- Two programs on one home lose no saved record · [`4b90942b`](https://github.com/cluaiz/cluaiz/commit/4b90942b) · 2026-12-31
- Permissions, tool list, ledger and work groups have a temporary file of their own process · [`72e7343f`](https://github.com/cluaiz/cluaiz/commit/72e7343f) · 2026-12-31
- Read_item is called only for an item that is listed and about the task · [`99897cb2`](https://github.com/cluaiz/cluaiz/commit/99897cb2) · 2026-12-31

**Updated**

- One viewer decides what of an item is shown · [`45924ec4`](https://github.com/cluaiz/cluaiz/commit/45924ec4) · 2026-12-29

### OS sandbox and security

**New**

- The login switch changes alone, and config.get shows no key · [`d575e2f1`](https://github.com/cluaiz/cluaiz/commit/d575e2f1) · 2026-12-28
- An API key saves the user it signs in · [`0aec0932`](https://github.com/cluaiz/cluaiz/commit/0aec0932) · 2026-12-29

**Fixed**

- Keep temp and npm cache inside the bubblewrap tmpfs · [`e8e06acb`](https://github.com/cluaiz/cluaiz/commit/e8e06acb) · 2026-12-22
- Give bubblewrap commands a writable runtime folder · [`fffd58c3`](https://github.com/cluaiz/cluaiz/commit/fffd58c3) · 2026-12-22
- Hide the host session sockets from bubblewrap commands · [`d4c473bd`](https://github.com/cluaiz/cluaiz/commit/d4c473bd) · 2026-12-22
- Hide container sockets and check the host runtime folder · [`351216f9`](https://github.com/cluaiz/cluaiz/commit/351216f9) · 2026-12-22
- Compare the runtime folder with resolved roots too · [`a3f19067`](https://github.com/cluaiz/cluaiz/commit/a3f19067) · 2026-12-22
- Only the owner changes the sign-in settings and what runs without asking · [`3571abaa`](https://github.com/cluaiz/cluaiz/commit/3571abaa) · 2026-12-28
- The Cluaiz home is opened by name for everyone but the owner · [`74af94fa`](https://github.com/cluaiz/cluaiz/commit/74af94fa) · 2026-12-28
- An attachment sent by path follows the same rule as a file that is read · [`312d34d6`](https://github.com/cluaiz/cluaiz/commit/312d34d6) · 2026-12-28
- Context, chat and kv methods answer for the caller's own sessions · [`ca5550a2`](https://github.com/cluaiz/cluaiz/commit/ca5550a2) · 2026-12-28
- The owner decides what a tool may do and where backups go · [`8b50e535`](https://github.com/cluaiz/cluaiz/commit/8b50e535) · 2026-12-28
- Login stays required when permission.json does not fit, and the log shows no value of the file · [`6d790439`](https://github.com/cluaiz/cluaiz/commit/6d790439) · 2026-12-28

### Voice calls

**New**

- Call session with turns, epochs and cancellation · [`a9bc1ffb`](https://github.com/cluaiz/cluaiz/commit/a9bc1ffb) · 2026-12-23
- Take sequenced microphone packets for one utterance · [`80c33b9f`](https://github.com/cluaiz/cluaiz/commit/80c33b9f) · 2026-12-23
- Play speech in ordered, acknowledged parts · [`62015b13`](https://github.com/cluaiz/cluaiz/commit/62015b13) · 2026-12-23
- Keep receipts for background work of a call · [`b1a412fe`](https://github.com/cluaiz/cluaiz/commit/b1a412fe) · 2026-12-23
- Report cancelled work only after its worker stopped · [`a91e262b`](https://github.com/cluaiz/cluaiz/commit/a91e262b) · 2026-12-23
- One call owns input, transcript decision and work · [`e558510d`](https://github.com/cluaiz/cluaiz/commit/e558510d) · 2026-12-23
- Queue and acknowledge speech through the call · [`5f65e1e2`](https://github.com/cluaiz/cluaiz/commit/5f65e1e2) · 2026-12-23
- Check language coverage of the chosen models and voice · [`6b9d7a40`](https://github.com/cluaiz/cluaiz/commit/6b9d7a40) · 2026-12-23
- Lease each call to one client with an expiry · [`22c2c767`](https://github.com/cluaiz/cluaiz/commit/22c2c767) · 2026-12-23
- Answer a repeated end and refuse a used start key · [`3288391d`](https://github.com/cluaiz/cluaiz/commit/3288391d) · 2026-12-23
- Decide the end of a turn from speech scores · [`3d09e93c`](https://github.com/cluaiz/cluaiz/commit/3d09e93c) · 2026-12-23
- Shorten a long spoken answer at the end of a sentence · [`ffe6122b`](https://github.com/cluaiz/cluaiz/commit/ffe6122b) · 2026-12-23
- One place starts, repeats, reads and cancels background jobs · [`92e114a7`](https://github.com/cluaiz/cluaiz/commit/92e114a7) · 2026-12-23
- A failed call setup names the model role and the reason · [`f2e53e7f`](https://github.com/cluaiz/cluaiz/commit/f2e53e7f) · 2026-12-23
- A call may not switch the model under a running job · [`ceecbce9`](https://github.com/cluaiz/cluaiz/commit/ceecbce9) · 2026-12-23
- Read an answer aloud line by line while it is written · [`e0fc35cc`](https://github.com/cluaiz/cluaiz/commit/e0fc35cc) · 2026-12-23
- Find where a spoken piece may end in any script · [`26f60189`](https://github.com/cluaiz/cluaiz/commit/26f60189) · 2026-12-23
- Release each sentence of an answer when it is certain · [`dd0faf09`](https://github.com/cluaiz/cluaiz/commit/dd0faf09) · 2026-12-23
- What a call hears, says and keeps of its jobs · [`b9cdcf83`](https://github.com/cluaiz/cluaiz/commit/b9cdcf83) · 2026-12-25
- One agent does one kind of work in a call · [`8fa3bf59`](https://github.com/cluaiz/cluaiz/commit/8fa3bf59) · 2026-12-26

**Fixed**

- Limit the open calls of one user · [`9c1e91cd`](https://github.com/cluaiz/cluaiz/commit/9c1e91cd) · 2026-12-23
- Require every key group a call or job goes through · [`dd97fcc7`](https://github.com/cluaiz/cluaiz/commit/dd97fcc7) · 2026-12-23
- Refuse background work when the model has one slot · [`d2dca021`](https://github.com/cluaiz/cluaiz/commit/d2dca021) · 2026-12-23
- Give each user a share of the background request memory · [`fd79fcbe`](https://github.com/cluaiz/cluaiz/commit/fd79fcbe) · 2026-12-23
- Ask again when a transcript is not from clear speech · [`810b6444`](https://github.com/cluaiz/cluaiz/commit/810b6444) · 2026-12-23
- Report which role failed, why, and if a retry helps · [`38a67c5c`](https://github.com/cluaiz/cluaiz/commit/38a67c5c) · 2026-12-23
- Read answers aloud without tables, addresses and markup · [`9fb9b933`](https://github.com/cluaiz/cluaiz/commit/9fb9b933) · 2026-12-23
- A refused call command uses its number · [`3f42b503`](https://github.com/cluaiz/cluaiz/commit/3f42b503) · 2026-12-23
- Keep the words beside an address, a one-line fence or brackets · [`db9640f9`](https://github.com/cluaiz/cluaiz/commit/db9640f9) · 2026-12-23
- A refused packet says why and which number comes next · [`e62976ff`](https://github.com/cluaiz/cluaiz/commit/e62976ff) · 2026-12-23
- A user may take over their own call on a chat · [`ea23bbd3`](https://github.com/cluaiz/cluaiz/commit/ea23bbd3) · 2026-12-23
- A job leaves one slot free and keeps the model of the calls · [`cf18b3eb`](https://github.com/cluaiz/cluaiz/commit/cf18b3eb) · 2026-12-23
- Match a language across regions, never across scripts · [`90a7dc02`](https://github.com/cluaiz/cluaiz/commit/90a7dc02) · 2026-12-23
- An open call keeps its lease time · [`d27ea5c9`](https://github.com/cluaiz/cluaiz/commit/d27ea5c9) · 2026-12-23
- Start every piece of work of an order, and say when none can start · [`934b0810`](https://github.com/cluaiz/cluaiz/commit/934b0810) · 2026-12-25
- A call hears the languages of its user · [`9a8b4a96`](https://github.com/cluaiz/cluaiz/commit/9a8b4a96) · 2026-12-26

**Updated**

- Tell how far a line was read aloud · [`d39a58f5`](https://github.com/cluaiz/cluaiz/commit/d39a58f5) · 2026-12-23

### Websites, HTTP and plugins

**New**

- Add single-hop GET for robots-aware crawlers · [`4f46f249`](https://github.com/cluaiz/cluaiz/commit/4f46f249) · 2026-12-20
- Return bounded validators and retry timing on single-hop reads · [`773d6eb5`](https://github.com/cluaiz/cluaiz/commit/773d6eb5) · 2026-12-20
- Support HEAD and OPTIONS and prevent cross-origin write replay · [`092d3904`](https://github.com/cluaiz/cluaiz/commit/092d3904) · 2026-12-20
- Bind one HTTP write to the approved request · [`9f08d793`](https://github.com/cluaiz/cluaiz/commit/9f08d793) · 2026-12-20
- Bind bearer and API keys to personal project origins and methods · [`d1c5d074`](https://github.com/cluaiz/cluaiz/commit/d1c5d074) · 2026-12-20
- Support project-scoped HTTP Basic credentials · [`99adda7e`](https://github.com/cluaiz/cluaiz/commit/99adda7e) · 2026-12-21
- Bind binary and multipart uploads to approved project files · [`fef4b011`](https://github.com/cluaiz/cluaiz/commit/fef4b011) · 2026-12-21
- Share bounded origin capacity across workers · [`6158e1c7`](https://github.com/cluaiz/cluaiz/commit/6158e1c7) · 2026-12-21
- Query-key connections in the active organisation · [`6700bb6e`](https://github.com/cluaiz/cluaiz/commit/6700bb6e) · 2026-12-22
- A door for the Engine's own page reader, told of redirects · [`97343a8a`](https://github.com/cluaiz/cluaiz/commit/97343a8a) · 2026-12-23
- Read a web page's title, signals and structure · [`f757314c`](https://github.com/cluaiz/cluaiz/commit/f757314c) · 2026-12-23
- Write a page's text as Markdown or plain lines · [`342ce58d`](https://github.com/cluaiz/cluaiz/commit/342ce58d) · 2026-12-23
- The text of a page without the site's menus, header and footer · [`5bf9e893`](https://github.com/cluaiz/cluaiz/commit/5bf9e893) · 2026-12-23
- Checked requests, robots.txt and the links of a page · [`1836772c`](https://github.com/cluaiz/cluaiz/commit/1836772c) · 2026-12-23
- Path prefixes and sitemaps of a crawl · [`713377ac`](https://github.com/cluaiz/cluaiz/commit/713377ac) · 2026-12-23
- The hosts of a crawl and its continuation · [`3b61fa70`](https://github.com/cluaiz/cluaiz/commit/3b61fa70) · 2026-12-23
- Read one page for keeping, with conditional refresh · [`843fd994`](https://github.com/cluaiz/cluaiz/commit/843fd994) · 2026-12-23
- Find a website's pages, without a plugin · [`ab9f51a9`](https://github.com/cluaiz/cluaiz/commit/ab9f51a9) · 2026-12-23
- Call an API without an installed plugin, with the same checks · [`f4a9c41e`](https://github.com/cluaiz/cluaiz/commit/f4a9c41e) · 2026-12-23

**Fixed**

- Text of a page that looks like Markdown stays text · [`9bfc1ad6`](https://github.com/cluaiz/cluaiz/commit/9bfc1ad6) · 2026-12-23
- A hostile page cannot hold the parser up · [`5550db54`](https://github.com/cluaiz/cluaiz/commit/5550db54) · 2026-12-23
- Plain text, Markdown, JSON and XML stay harmless in a copy · [`38716fae`](https://github.com/cluaiz/cluaiz/commit/38716fae) · 2026-12-23
- Saved settings are not lost by saves at once or a damaged file · [`44eb1fbd`](https://github.com/cluaiz/cluaiz/commit/44eb1fbd) · 2026-12-23
- A long answer gives the model its beginning · [`4e122833`](https://github.com/cluaiz/cluaiz/commit/4e122833) · 2026-12-23
- A connection or file that is null is one that was not given · [`4f0c8d8c`](https://github.com/cluaiz/cluaiz/commit/4f0c8d8c) · 2026-12-23
- IPv4-compatible and site-local IPv6 addresses are not public · [`a1eb31db`](https://github.com/cluaiz/cluaiz/commit/a1eb31db) · 2026-12-23

**Updated**

- The tests of net.rs in their own file · [`ce77f4eb`](https://github.com/cluaiz/cluaiz/commit/ce77f4eb) · 2026-12-23

### MCP

**New**

- Add bounded database approval guards and framing · [`1cff1377`](https://github.com/cluaiz/cluaiz/commit/1cff1377) · 2026-12-21
- Run approved database writes in a private one-call server · [`54083bd3`](https://github.com/cluaiz/cluaiz/commit/54083bd3) · 2026-12-22

**Fixed**

- Parse approved manifest from captured bytes · [`2493d8ae`](https://github.com/cluaiz/cluaiz/commit/2493d8ae) · 2026-12-21
- Keep write connector discovery static · [`5f114d08`](https://github.com/cluaiz/cluaiz/commit/5f114d08) · 2026-12-21
- List a server's expose functions before it ever answered tools/list · [`9e31b9c3`](https://github.com/cluaiz/cluaiz/commit/9e31b9c3) · 2026-12-22
- Count functions known only from expose the strict way · [`18b60a54`](https://github.com/cluaiz/cluaiz/commit/18b60a54) · 2026-12-22

**Updated**

- Move the Windows job object into jobs.rs · [`1300b2bf`](https://github.com/cluaiz/cluaiz/commit/1300b2bf) · 2026-12-22

### Model loading and planner

**New**

- Run the chat model in a process of its own · [`21802563`](https://github.com/cluaiz/cluaiz/commit/21802563) · 2026-12-25
- A client that stops reading holds up no other request · [`babd85b1`](https://github.com/cluaiz/cluaiz/commit/babd85b1) · 2026-12-25
- Add delete mode, download meta, and restored-model rescan · [`df4afb48`](https://github.com/cluaiz/cluaiz/commit/df4afb48) · 2026-12-29

**Fixed**

- An unload leaves a finished answer to a client that is behind · [`91da8fe7`](https://github.com/cluaiz/cluaiz/commit/91da8fe7) · 2026-12-25
- A loaded chat model no longer waits for a speech model that waits for it · [`67edae2a`](https://github.com/cluaiz/cluaiz/commit/67edae2a) · 2026-12-27
- Look at a folder that is no model only after it changed · [`8a85ed06`](https://github.com/cluaiz/cluaiz/commit/8a85ed06) · 2026-12-29
- Keep a running download, and see a file put back in a folder of a model · [`9ee40282`](https://github.com/cluaiz/cluaiz/commit/9ee40282) · 2026-12-30

### Chat, tool calls and structured output

**New**

- Require an exact approval for API writes in CEP and chat · [`f580567e`](https://github.com/cluaiz/cluaiz/commit/f580567e) · 2026-12-20
- Connect owner settings to approved CEP and project chat requests · [`2884c10d`](https://github.com/cluaiz/cluaiz/commit/2884c10d) · 2026-12-20
- Validate bounded public pagination in chat · [`1eeec7a0`](https://github.com/cluaiz/cluaiz/commit/1eeec7a0) · 2026-12-21
- Accept setting values for one tools.call · [`ff0ace49`](https://github.com/cluaiz/cluaiz/commit/ff0ace49) · 2026-12-22
- Keep the tool work of an interrupted turn · [`3c7da643`](https://github.com/cluaiz/cluaiz/commit/3c7da643) · 2026-12-22
- Give a chat its project's sources, for the user the answer is for · [`72c8ef99`](https://github.com/cluaiz/cluaiz/commit/72c8ef99) · 2026-12-23
- Call a project's saved API when the http-request plugin is not installed · [`fab0130e`](https://github.com/cluaiz/cluaiz/commit/fab0130e) · 2026-12-23
- Functions for one turn, spoken answers and rows for background jobs · [`4473917b`](https://github.com/cluaiz/cluaiz/commit/4473917b) · 2026-12-25
- Tools and files go into the bin or permanently · [`186b2d23`](https://github.com/cluaiz/cluaiz/commit/186b2d23) · 2026-12-29

**Fixed**

- Load_tool by a function name loads the tool that has it · [`6ed0bb88`](https://github.com/cluaiz/cluaiz/commit/6ed0bb88) · 2026-12-22
- Say so when load_tool finds a function the tool does not offer · [`910ee8f1`](https://github.com/cluaiz/cluaiz/commit/910ee8f1) · 2026-12-22
- Keep a repeated call of an interrupted turn once on retry · [`9bb7d198`](https://github.com/cluaiz/cluaiz/commit/9bb7d198) · 2026-12-22
- Log a message's media as attachments and show them in the App view · [`cd78333c`](https://github.com/cluaiz/cluaiz/commit/cd78333c) · 2026-12-22
- Automation chat history sends earlier steps' media again · [`b072992c`](https://github.com/cluaiz/cluaiz/commit/b072992c) · 2026-12-22
- Keep and show attachment URLs without their query and fragment · [`dc093b44`](https://github.com/cluaiz/cluaiz/commit/dc093b44) · 2026-12-22
- A granted queue slot that nobody takes goes back · [`c2852c37`](https://github.com/cluaiz/cluaiz/commit/c2852c37) · 2026-12-23
- Client-run tool calls keep the provider's thought signature · [`a54b9afd`](https://github.com/cluaiz/cluaiz/commit/a54b9afd) · 2026-12-23
- Only each provider's own call fields pass to and from a client · [`fb3345a8`](https://github.com/cluaiz/cluaiz/commit/fb3345a8) · 2026-12-23
- Log a dropped thought signature and carry it through a Gemini proxy · [`c38f1c2a`](https://github.com/cluaiz/cluaiz/commit/c38f1c2a) · 2026-12-23
- A stopped request leaves the model queue · [`ac4bbfc4`](https://github.com/cluaiz/cluaiz/commit/ac4bbfc4) · 2026-12-23
- A stop ends only its own chat · [`46218911`](https://github.com/cluaiz/cluaiz/commit/46218911) · 2026-12-25
- A stop ends the wait for an approval and for a tool at once · [`02774a2d`](https://github.com/cluaiz/cluaiz/commit/02774a2d) · 2026-12-25
- An answer reports its own timings and thinking · [`24a9bb7f`](https://github.com/cluaiz/cluaiz/commit/24a9bb7f) · 2026-12-25
- A request without tools is not told to call read_item · [`461e4abd`](https://github.com/cluaiz/cluaiz/commit/461e4abd) · 2026-12-31
- A suggested tool no longer takes the place of the line about remember · [`2e18e5fd`](https://github.com/cluaiz/cluaiz/commit/2e18e5fd) · 2026-12-31
- A tool call is run also when the model has no known thinking marks · [`556e3e44`](https://github.com/cluaiz/cluaiz/commit/556e3e44) · 2026-12-31

**Updated**

- Automation chat history goes back to text only · [`5c135da5`](https://github.com/cluaiz/cluaiz/commit/5c135da5) · 2026-12-22

### Agents and automation

**New**

- Network hosts as a checked permission · [`70a2439f`](https://github.com/cluaiz/cluaiz/commit/70a2439f) · 2026-12-21
- Download a document from the hosts an automation may reach · [`1ad52866`](https://github.com/cluaiz/cluaiz/commit/1ad52866) · 2026-12-21
- `call: ingest` reads the text of documents in a step · [`6c4272f0`](https://github.com/cluaiz/cluaiz/commit/6c4272f0) · 2026-12-21
- Methods work on the project they name · [`e6ff3135`](https://github.com/cluaiz/cluaiz/commit/e6ff3135) · 2026-12-21
- Offer a project's tool automations to its own chats · [`d5f207c5`](https://github.com/cluaiz/cluaiz/commit/d5f207c5) · 2026-12-21
- CLUAIZ.md for every chat, a Personal folder, no workflow files · [`60474380`](https://github.com/cluaiz/cluaiz/commit/60474380) · 2026-12-21
- Track exact nested-project grants · [`2eb18b92`](https://github.com/cluaiz/cluaiz/commit/2eb18b92) · 2026-12-21
- Run tool steps with their settings · [`8f3a7c82`](https://github.com/cluaiz/cluaiz/commit/8f3a7c82) · 2026-12-22
- Chats, files, tools and tool search on model steps · [`7200bf74`](https://github.com/cluaiz/cluaiz/commit/7200bf74) · 2026-12-22
- Host chats and attachments for model steps · [`2dcba333`](https://github.com/cluaiz/cluaiz/commit/2dcba333) · 2026-12-22
- Call steps run the embeddings, speech and transcription routes · [`e2baaed8`](https://github.com/cluaiz/cluaiz/commit/e2baaed8) · 2026-12-22
- Run steps start automations in other projects · [`c9f86926`](https://github.com/cluaiz/cluaiz/commit/c9f86926) · 2026-12-22
- Exact approval for protected HTTP steps · [`98b58f5a`](https://github.com/cluaiz/cluaiz/commit/98b58f5a) · 2026-12-22
- Approved native database writes in steps · [`1a4e192b`](https://github.com/cluaiz/cluaiz/commit/1a4e192b) · 2026-12-22
- Read a skill's own Markdown files by name, web page copies marked as information · [`e0a23812`](https://github.com/cluaiz/cluaiz/commit/e0a23812) · 2026-12-23
- Read the source.json records of saved websites and APIs · [`801965df`](https://github.com/cluaiz/cluaiz/commit/801965df) · 2026-12-23
- Find a project's websites and APIs in its sources folder · [`41426ee0`](https://github.com/cluaiz/cluaiz/commit/41426ee0) · 2026-12-23
- List saved websites and APIs in the prompt as information, within their own share · [`21321896`](https://github.com/cluaiz/cluaiz/commit/21321896) · 2026-12-23
- Read_item gives a saved page, a website's pages or how to call an API · [`1beb28ae`](https://github.com/cluaiz/cluaiz/commit/1beb28ae) · 2026-12-23
- A chat gets the sources of its own project, for its owner and members only · [`ab22d1cc`](https://github.com/cluaiz/cluaiz/commit/ab22d1cc) · 2026-12-23
- Http_request for a project's saved APIs · [`7a9f67f5`](https://github.com/cluaiz/cluaiz/commit/7a9f67f5) · 2026-12-23
- Keep and compare the place a confirmed folder leads to · [`3949e3ec`](https://github.com/cluaiz/cluaiz/commit/3949e3ec) · 2026-12-25
- Read artifacts from the folders of a project · [`8ced3f2b`](https://github.com/cluaiz/cluaiz/commit/8ced3f2b) · 2026-12-25
- Save, version, delete and restore artifacts · [`427afe55`](https://github.com/cluaiz/cluaiz/commit/427afe55) · 2026-12-25
- List the files sent in each chat without reading its log · [`372fe749`](https://github.com/cluaiz/cluaiz/commit/372fe749) · 2026-12-25
- An automation and its runs are only for those who may open the project · [`ba8d375c`](https://github.com/cluaiz/cluaiz/commit/ba8d375c) · 2026-12-29
- A run acts as who saved the automation and names who started it · [`3d3f9b2f`](https://github.com/cluaiz/cluaiz/commit/3d3f9b2f) · 2026-12-29
- The file of an automation goes into the bin or permanently · [`6af7c80f`](https://github.com/cluaiz/cluaiz/commit/6af7c80f) · 2026-12-29

**Fixed**

- Respect HTTP retry delays and prevent write replay · [`845e7bc2`](https://github.com/cluaiz/cluaiz/commit/845e7bc2) · 2026-12-20
- A mocked set step puts its values into vars · [`c2ebad2f`](https://github.com/cluaiz/cluaiz/commit/c2ebad2f) · 2026-12-21
- A file reference opens only a file of a run · [`007e8410`](https://github.com/cluaiz/cluaiz/commit/007e8410) · 2026-12-21
- `~` at the start of an fs path is the home folder · [`2c71b45a`](https://github.com/cluaiz/cluaiz/commit/2c71b45a) · 2026-12-21
- Keep a linked project's automations out of the user's folder · [`e5f37d4b`](https://github.com/cluaiz/cluaiz/commit/e5f37d4b) · 2026-12-21
- List only personal runs with personal: true · [`fc0671fb`](https://github.com/cluaiz/cluaiz/commit/fc0671fb) · 2026-12-23
- A loaded tool without functions says that there is nothing to call · [`7dd3d75d`](https://github.com/cluaiz/cluaiz/commit/7dd3d75d) · 2026-12-25
- A stop on Windows ends every process of a command · [`72cdf7fb`](https://github.com/cluaiz/cluaiz/commit/72cdf7fb) · 2026-12-25
- Settings that cannot be read stop only their own automation · [`341fc2d4`](https://github.com/cluaiz/cluaiz/commit/341fc2d4) · 2026-12-29
- The default workspace is only for the machine's own user · [`4e8e0b1e`](https://github.com/cluaiz/cluaiz/commit/4e8e0b1e) · 2026-12-30
- A script tool runs the function that was called and leaves no empty scratch folder · [`5e8c8391`](https://github.com/cluaiz/cluaiz/commit/5e8c8391) · 2026-12-31
- A job that saves an automation asks once, with the whole text · [`d1059f11`](https://github.com/cluaiz/cluaiz/commit/d1059f11) · 2026-12-31

**Updated**

- Drop the not-built markers now that every field runs · [`861eca7c`](https://github.com/cluaiz/cluaiz/commit/861eca7c) · 2026-12-22
- Read_item reads items again, not every Markdown file of a skill · [`e9636ac6`](https://github.com/cluaiz/cluaiz/commit/e9636ac6) · 2026-12-23
- A list of artifacts opens only the records that changed · [`24f758c8`](https://github.com/cluaiz/cluaiz/commit/24f758c8) · 2026-12-25

### API and CEP

**New**

- Let in-Engine callers stop a method with its caller · [`9f93fdd3`](https://github.com/cluaiz/cluaiz/commit/9f93fdd3) · 2026-12-22
- Ask exact approval for native database writes · [`2a7b62c4`](https://github.com/cluaiz/cluaiz/commit/2a7b62c4) · 2026-12-22
- Workspace.index lists a project's sources and workspace.item reads them · [`05df61b9`](https://github.com/cluaiz/cluaiz/commit/05df61b9) · 2026-12-23
- Find and read a website's pages without a plugin · [`c1a0a910`](https://github.com/cluaiz/cluaiz/commit/c1a0a910) · 2026-12-23
- Call an API without a plugin · [`b8b1b006`](https://github.com/cluaiz/cluaiz/commit/b8b1b006) · 2026-12-23
- Keep the API keys of a project without a plugin · [`1ff2da34`](https://github.com/cluaiz/cluaiz/commit/1ff2da34) · 2026-12-23
- Scope private tasks to one organisation, project and chat · [`2570a4f4`](https://github.com/cluaiz/cluaiz/commit/2570a4f4) · 2026-12-23
- Scoped jobs keep a failure reason and can be counted · [`c0fb0b84`](https://github.com/cluaiz/cluaiz/commit/c0fb0b84) · 2026-12-23
- Voice.* and work.* methods · [`a39662bc`](https://github.com/cluaiz/cluaiz/commit/a39662bc) · 2026-12-25
- A method knows whether the call came from another machine · [`4c1e08c7`](https://github.com/cluaiz/cluaiz/commit/4c1e08c7) · 2026-12-25
- Artifacts.* methods · [`2f155056`](https://github.com/cluaiz/cluaiz/commit/2f155056) · 2026-12-25
- Sessions.files · [`d8099f3a`](https://github.com/cluaiz/cluaiz/commit/d8099f3a) · 2026-12-25
- A file inside a message opens by its reference · [`6849268a`](https://github.com/cluaiz/cluaiz/commit/6849268a) · 2026-12-25
- An extension can set the CORS headers of its own routes · [`21d79cbc`](https://github.com/cluaiz/cluaiz/commit/21d79cbc) · 2026-12-26
- Files and folders that are the owner's alone · [`a7fe371c`](https://github.com/cluaiz/cluaiz/commit/a7fe371c) · 2026-12-28
- Add delete config section and wire mode into models.delete · [`c4b88977`](https://github.com/cluaiz/cluaiz/commit/c4b88977) · 2026-12-29
- A path can be closed to every caller · [`9c652df5`](https://github.com/cluaiz/cluaiz/commit/9c652df5) · 2026-12-29
- The folder of the artifacts is closed to file methods and commands · [`b0e2581b`](https://github.com/cluaiz/cluaiz/commit/b0e2581b) · 2026-12-29
- Live terminal commands with keyboard input · [`343a9ca6`](https://github.com/cluaiz/cluaiz/commit/343a9ca6) · 2026-12-31

**Fixed**

- Context.preview shows a project only to who may read it · [`bee52dfc`](https://github.com/cluaiz/cluaiz/commit/bee52dfc) · 2026-12-23
- Leave accepted stream packets out of the audit log · [`4e1b0b29`](https://github.com/cluaiz/cluaiz/commit/4e1b0b29) · 2026-12-23
- A task that panics ends and gives its place back · [`af5ac5a6`](https://github.com/cluaiz/cluaiz/commit/af5ac5a6) · 2026-12-23
- A stream packet that starts work is audited · [`0b137305`](https://github.com/cluaiz/cluaiz/commit/0b137305) · 2026-12-23
- An expired task counts nowhere, and an approval keeps what it was asked for · [`e3108c29`](https://github.com/cluaiz/cluaiz/commit/e3108c29) · 2026-12-25
- Personal organisation ids, chat search, given back logs and previews follow the caller · [`9b21a489`](https://github.com/cluaiz/cluaiz/commit/9b21a489) · 2026-12-29
- OpenAI clients read every stream chunk and get a WAV body from speech · [`83662ee3`](https://github.com/cluaiz/cluaiz/commit/83662ee3) · 2026-12-31
- An answer to an approval that comes before the wait is not lost · [`45346904`](https://github.com/cluaiz/cluaiz/commit/45346904) · 2026-12-31

### Speech, vision, documents and cloud providers

**New**

- Accept full language identifiers for speech requests · [`d1dc2cfd`](https://github.com/cluaiz/cluaiz/commit/d1dc2cfd) · 2026-12-23
- Adapters for a speech detector and an end-of-turn model · [`661f7ac6`](https://github.com/cluaiz/cluaiz/commit/661f7ac6) · 2026-12-23
- Times of spoken words, and transcripts that go on while the sound grows · [`5cdf2f12`](https://github.com/cluaiz/cluaiz/commit/5cdf2f12) · 2026-12-25

**Fixed**

- Report token-rate limits instead of a full context · [`520b84e1`](https://github.com/cluaiz/cluaiz/commit/520b84e1) · 2026-12-22
- Classify a 400 or 413 by the provider's error code first · [`27848601`](https://github.com/cluaiz/cluaiz/commit/27848601) · 2026-12-22
- One classification for the message and the retry · [`ea268436`](https://github.com/cluaiz/cluaiz/commit/ea268436) · 2026-12-22
- Read proxy upstream errors and insufficient_quota on any status · [`900e33ce`](https://github.com/cluaiz/cluaiz/commit/900e33ce) · 2026-12-22
- Classify only from the error code, message and proxy raw error · [`1a6d66e1`](https://github.com/cluaiz/cluaiz/commit/1a6d66e1) · 2026-12-22
- A refused tool call never drops turns and Llama calls are read · [`128b10e0`](https://github.com/cluaiz/cluaiz/commit/128b10e0) · 2026-12-22
- A full context only from its own words under a generic code · [`117eaf34`](https://github.com/cluaiz/cluaiz/commit/117eaf34) · 2026-12-22
- Read Gemini's retry wait and give up on waits past the longest · [`16b2c4b7`](https://github.com/cluaiz/cluaiz/commit/16b2c4b7) · 2026-12-22
- Wait a named rate-limit wait up to a minute and read h/m/s units · [`157ecaaf`](https://github.com/cluaiz/cluaiz/commit/157ecaaf) · 2026-12-22
- Anthropic context limit, LiteLLM codes and FastAPI detail · [`336b8e98`](https://github.com/cluaiz/cluaiz/commit/336b8e98) · 2026-12-22
- Try a smaller max_tokens before dropping turns · [`23f8c571`](https://github.com/cluaiz/cluaiz/commit/23f8c571) · 2026-12-22
- Read a wait unit after a space and never panic on a huge wait · [`3d3f4f2b`](https://github.com/cluaiz/cluaiz/commit/3d3f4f2b) · 2026-12-22
- Accept every language tag requests could name before · [`c2b8a7ec`](https://github.com/cluaiz/cluaiz/commit/c2b8a7ec) · 2026-12-23
- Stop a voice at the next part when the listener left and keep it loaded · [`fe1337b1`](https://github.com/cluaiz/cluaiz/commit/fe1337b1) · 2026-12-23
- A stop does not wait for a provider to begin · [`fe27169c`](https://github.com/cluaiz/cluaiz/commit/fe27169c) · 2026-12-25
- Say stressed vowels and joined English words in full · [`1d4345a1`](https://github.com/cluaiz/cluaiz/commit/1d4345a1) · 2026-12-31

### CLI, logs and installer

**New**

- Agent_files.json says which agent files a chat gets · [`0e750d8a`](https://github.com/cluaiz/cluaiz/commit/0e750d8a) · 2026-12-21
- Settings for a project's saved websites and APIs in agent_files.json · [`6eb024ab`](https://github.com/cluaiz/cluaiz/commit/6eb024ab) · 2026-12-23
- Settings for voice calls and their background jobs · [`f9979881`](https://github.com/cluaiz/cluaiz/commit/f9979881) · 2026-12-23
- Prompts and settings for voice calls and their jobs · [`f3aa61c1`](https://github.com/cluaiz/cluaiz/commit/f3aa61c1) · 2026-12-25
- Settings for Trash, versions and file size of artifacts · [`1bf07d12`](https://github.com/cluaiz/cluaiz/commit/1bf07d12) · 2026-12-25
- Add DeleteSettings and shared delete_path helper using trash · [`84e06fd5`](https://github.com/cluaiz/cluaiz/commit/84e06fd5) · 2026-12-29

**Fixed**

- Remember job requests for at most the hour a job lives · [`12531d47`](https://github.com/cluaiz/cluaiz/commit/12531d47) · 2026-12-23
- An exception of llama.cpp's samplers ends the request, not the process · [`c0e14e9b`](https://github.com/cluaiz/cluaiz/commit/c0e14e9b) · 2026-12-26
- A tool call opened inside the thinking ends the thinking · [`eedadaaf`](https://github.com/cluaiz/cluaiz/commit/eedadaaf) · 2026-12-26
- The thinking budget stops counting where the thinking ends · [`e2183426`](https://github.com/cluaiz/cluaiz/commit/e2183426) · 2026-12-26
- An end token in the closing text of the thinking no longer ends the process · [`336e9fd5`](https://github.com/cluaiz/cluaiz/commit/336e9fd5) · 2026-12-26
- A grammar that refuses the replayed end tag stays usable · [`54d1fdcb`](https://github.com/cluaiz/cluaiz/commit/54d1fdcb) · 2026-12-26
- An exception out of llama_decode is a failed decode, not the end of the process · [`f4107464`](https://github.com/cluaiz/cluaiz/commit/f4107464) · 2026-12-26
- An exception while reading an image or audio ends the request, not the process · [`fcba8598`](https://github.com/cluaiz/cluaiz/commit/fcba8598) · 2026-12-27
- An exception while waiting for a decode ends the request, not the process · [`fe2d6ee4`](https://github.com/cluaiz/cluaiz/commit/fe2d6ee4) · 2026-12-27
- A decode that fails in the middle of an answer is an error, not a short answer · [`e3de14cb`](https://github.com/cluaiz/cluaiz/commit/e3de14cb) · 2026-12-27
- An exception while a state is saved or loaded is a failed call, not the end of the process · [`00588273`](https://github.com/cluaiz/cluaiz/commit/00588273) · 2026-12-27
- An exception in any MTP call ends the guessing, not the process · [`2a31c2a2`](https://github.com/cluaiz/cluaiz/commit/2a31c2a2) · 2026-12-27
- Unloading a model whose device failed leaves its memory instead of ending the process · [`4eab365a`](https://github.com/cluaiz/cluaiz/commit/4eab365a) · 2026-12-27
- Cluaiz run shows no markup of a tool call the server ran · [`99d96e38`](https://github.com/cluaiz/cluaiz/commit/99d96e38) · 2026-12-31

**Updated**

- Keep the KV cache and ONNX settings in their own file · [`09036e69`](https://github.com/cluaiz/cluaiz/commit/09036e69) · 2026-12-23
- A short request does not take the slot of a chat · [`58ea86b1`](https://github.com/cluaiz/cluaiz/commit/58ea86b1) · 2026-12-25
- Keep a second restart point before the end of a prompt · [`a1e3aefe`](https://github.com/cluaiz/cluaiz/commit/a1e3aefe) · 2026-12-25
- Read prompts in pieces between the steps of the other slots · [`a6eaae08`](https://github.com/cluaiz/cluaiz/commit/a6eaae08) · 2026-12-25
- The program is a library that takes more extensions for serve · [`96dc2e84`](https://github.com/cluaiz/cluaiz/commit/96dc2e84) · 2026-12-26
- The whole Engine is tested on Linux, Windows and macOS · [`45b870ff`](https://github.com/cluaiz/cluaiz/commit/45b870ff) · 2026-12-30
- MacOS is built with Metal as in the release, and a failed run names what failed · [`c24332cb`](https://github.com/cluaiz/cluaiz/commit/c24332cb) · 2026-12-30
- The Windows checks can print and have a model, and a waiting test is named · [`2d268708`](https://github.com/cluaiz/cluaiz/commit/2d268708) · 2026-12-30

### Build, CI and cleanup

**Fixed**

- The CEP contracts build with the crate that api/src/cep/roots.rs uses · [`56f49528`](https://github.com/cluaiz/cluaiz/commit/56f49528) · 2026-12-28
- The stop test on Windows waits for its helpers before it deletes their folder · [`3346c2fb`](https://github.com/cluaiz/cluaiz/commit/3346c2fb) · 2026-12-28

**Updated**

- 0.4.0 · [`e9a3ba7e`](https://github.com/cluaiz/cluaiz/commit/e9a3ba7e) · 2026-12-28
- Update Cargo.lock for trash 5.4.2 · [`fc20bdf3`](https://github.com/cluaiz/cluaiz/commit/fc20bdf3) · 2026-12-29

### Docs

**release** (11)

- Release notes and changelog for 0.4.0 · [`37fb9632`](https://github.com/cluaiz/cluaiz/commit/37fb9632) · 2026-12-28
- The release notes and changelog count of 0.4.0 with its last fixes · [`69bd966d`](https://github.com/cluaiz/cluaiz/commit/69bd966d) · 2026-12-28
- Upgrading from 0.2.0 names the settings to set again and the first start with a listen address · [`c57fab1f`](https://github.com/cluaiz/cluaiz/commit/c57fab1f) · 2026-12-28
- Release notes and changelog of 0.4.0 up to its last commit · [`a20117fe`](https://github.com/cluaiz/cluaiz/commit/a20117fe) · 2026-12-30
- 0.4.0 names what it removed · [`190f2cbe`](https://github.com/cluaiz/cluaiz/commit/190f2cbe) · 2026-12-30
- Release notes and changelog of 0.4.0 with the terminal commands · [`9b1880f5`](https://github.com/cluaiz/cluaiz/commit/9b1880f5) · 2026-12-31
- Changelog and release notes of 0.4.0 up to 99897cb2 · [`f3dccbc2`](https://github.com/cluaiz/cluaiz/commit/f3dccbc2) · 2026-12-31
- Changelog and release notes of 0.4.0 up to 2e18e5fd · [`86ad93e7`](https://github.com/cluaiz/cluaiz/commit/86ad93e7) · 2026-12-31
- Changelog and release notes of 0.4.0 up to 10cd85fa · [`54eea243`](https://github.com/cluaiz/cluaiz/commit/54eea243) · 2026-12-31
- Changelog and release notes of 0.4.0 up to 556e3e44 · [`0ac2c469`](https://github.com/cluaiz/cluaiz/commit/0ac2c469) · 2026-12-31
- Changelog and release notes of 0.4.0 up to d1059f11 · [`fdedba44`](https://github.com/cluaiz/cluaiz/commit/fdedba44) · 2026-12-31

**api** (4)

- Refresh OpenRPC descriptions and examples from the registry · [`0e85ce57`](https://github.com/cluaiz/cluaiz/commit/0e85ce57) · 2026-12-22
- Regenerate the tools.call page from the registry · [`4a94b7e9`](https://github.com/cluaiz/cluaiz/commit/4a94b7e9) · 2026-12-22
- Complete the storage.usage reference · [`1c776e1e`](https://github.com/cluaiz/cluaiz/commit/1c776e1e) · 2026-12-30
- Routes, method groups, task and approval lists of 0.4.0 · [`3b538718`](https://github.com/cluaiz/cluaiz/commit/3b538718) · 2026-12-31

**readme** (4)

- The newest version, voice calls, websites and artifacts in the feature tables · [`1bfb9c17`](https://github.com/cluaiz/cluaiz/commit/1bfb9c17) · 2026-12-28
- Artifacts have versions and no Trash of their own · [`f5f40afb`](https://github.com/cluaiz/cluaiz/commit/f5f40afb) · 2026-12-30
- Name the files that are there, 206 CEP methods and the current test counts · [`5f4305ef`](https://github.com/cluaiz/cluaiz/commit/5f4305ef) · 2026-12-31
- New files, current test counts and removed names in the folder READMEs · [`ad95d409`](https://github.com/cluaiz/cluaiz/commit/ad95d409) · 2026-12-31

**voice** (3)

- Describe the call rules, their reasons and tests · [`823adc73`](https://github.com/cluaiz/cluaiz/commit/823adc73) · 2026-12-23
- Describe jobs, take-over, refusals and the voice settings · [`9200b4d3`](https://github.com/cluaiz/cluaiz/commit/9200b4d3) · 2026-12-23
- Describe the language match and the jobs' model · [`7fa80e1f`](https://github.com/cluaiz/cluaiz/commit/7fa80e1f) · 2026-12-23

**cep** (3)

- Tokens.rotate says what expires_at takes, and rotate and show have diagrams · [`88842b63`](https://github.com/cluaiz/cluaiz/commit/88842b63) · 2026-12-27
- Openrpc.json has the languages of voice.start and the new fields of a job · [`ffed1f88`](https://github.com/cluaiz/cluaiz/commit/ffed1f88) · 2026-12-27
- Parameters of system.exec, terminal input, notes.list and providers in the tables · [`11968a6b`](https://github.com/cluaiz/cluaiz/commit/11968a6b) · 2026-12-31

**storage** (3)

- Document storage.usage, delete config and models.delete mode · [`a255e9b1`](https://github.com/cluaiz/cluaiz/commit/a255e9b1) · 2026-12-29
- Join the pages of the storage usage · [`2d66a4d2`](https://github.com/cluaiz/cluaiz/commit/2d66a4d2) · 2026-12-29
- The bin and the mode of every delete · [`fa7928db`](https://github.com/cluaiz/cluaiz/commit/fa7928db) · 2026-12-29

**automation** (2)

- Run records name their real fields · [`d339d40b`](https://github.com/cluaiz/cluaiz/commit/d339d40b) · 2026-12-23
- Limits, run retention, rerun and validation codes as the code has them · [`4efdaa73`](https://github.com/cluaiz/cluaiz/commit/4efdaa73) · 2026-12-31

**security** (2)

- What a key opens as a file, and what stays the owner's · [`510c8ab5`](https://github.com/cluaiz/cluaiz/commit/510c8ab5) · 2026-12-28
- The OS sandbox in the security policy · [`80c181f4`](https://github.com/cluaiz/cluaiz/commit/80c181f4) · 2026-12-31

**architecture** (2)

- Memory by meaning, slots, model process, CI and install folders · [`d9ca2fde`](https://github.com/cluaiz/cluaiz/commit/d9ca2fde) · 2026-12-31
- What compaction removes · [`10cd85fa`](https://github.com/cluaiz/cluaiz/commit/10cd85fa) · 2026-12-31

**chat** (1)

- Link Google's generateContent page and correct two Pending rows · [`c369152d`](https://github.com/cluaiz/cluaiz/commit/c369152d) · 2026-12-23

**index** (1)

- List the pages of artifacts, sent files and the model process · [`0a2e18de`](https://github.com/cluaiz/cluaiz/commit/0a2e18de) · 2026-12-25

**llama** (1)

- Name the test program that makes llama.cpp throw, which is in the repo · [`d707ff5d`](https://github.com/cluaiz/cluaiz/commit/d707ff5d) · 2026-12-27

**settings** (1)

- Lowercase values, every section of settings.json and real field names · [`f94d5463`](https://github.com/cluaiz/cluaiz/commit/f94d5463) · 2026-12-31

**features** (1)

- 0.4.0 features on the feature page, no workflow files · [`db08016d`](https://github.com/cluaiz/cluaiz/commit/db08016d) · 2026-12-31

**cli** (1)

- Commands, API sections and agent behaviour as the program has them · [`119e1342`](https://github.com/cluaiz/cluaiz/commit/119e1342) · 2026-12-31

### Tests

**web** (8)

- Correct run 151 evidence and rerun checks · [`96855720`](https://github.com/cluaiz/cluaiz/commit/96855720) · 2026-12-21
- Prepare current-artifact acceptance and local evidence · [`74c03f12`](https://github.com/cluaiz/cluaiz/commit/74c03f12) · 2026-12-21
- Tighten model evidence and local acceptance checks · [`c25de1e0`](https://github.com/cluaiz/cluaiz/commit/c25de1e0) · 2026-12-21
- Record local organisation and connector preparation · [`a5787d4f`](https://github.com/cluaiz/cluaiz/commit/a5787d4f) · 2026-12-21
- Record native approval source preparation · [`adb4c003`](https://github.com/cluaiz/cluaiz/commit/adb4c003) · 2026-12-21
- Complete isolated batch preflight and browser stage · [`7bcc44e8`](https://github.com/cluaiz/cluaiz/commit/7bcc44e8) · 2026-12-21
- Record completed local batch preparation · [`d7c642c4`](https://github.com/cluaiz/cluaiz/commit/d7c642c4) · 2026-12-21
- Require an operator refund fixture and check it before the model · [`750e00f0`](https://github.com/cluaiz/cluaiz/commit/750e00f0) · 2026-12-22

**cloud** (7)

- Record run 143 v0.3.0 release CPU and L4 verification · [`f59fc91d`](https://github.com/cluaiz/cluaiz/commit/f59fc91d) · 2026-12-16
- Record access blocker and VM shutdown · [`aefa74bf`](https://github.com/cluaiz/cluaiz/commit/aefa74bf) · 2026-12-21
- Record run 162 L4 capacity stockout before build · [`8749705e`](https://github.com/cluaiz/cluaiz/commit/8749705e) · 2026-12-22
- Record Run 163 Engine 0.4.0 L4 VM acceptance · [`fe81b323`](https://github.com/cluaiz/cluaiz/commit/fe81b323) · 2026-12-22
- Run 164, App web and data nodes · [`b35b67db`](https://github.com/cluaiz/cluaiz/commit/b35b67db) · 2026-12-22
- Run 165, release build and wave 1 fixes · [`5101acfc`](https://github.com/cluaiz/cluaiz/commit/5101acfc) · 2026-12-23
- Run 192, storage usage and the bin on Linux, Windows and an NVIDIA GPU · [`c97163b5`](https://github.com/cluaiz/cluaiz/commit/c97163b5) · 2026-12-30

**tools** (5)

- Record run 144 static extraction and model link fidelity · [`602c2bf4`](https://github.com/cluaiz/cluaiz/commit/602c2bf4) · 2026-12-20
- Record run 145 discovery and resumed crawl on the WASM host · [`97a93207`](https://github.com/cluaiz/cluaiz/commit/97a93207) · 2026-12-20
- Record run 146 sitemap filtering and live resume · [`c721c081`](https://github.com/cluaiz/cluaiz/commit/c721c081) · 2026-12-20
- Record run 147 conditional web refresh and preservation checks · [`0ea20ce0`](https://github.com/cluaiz/cluaiz/commit/0ea20ce0) · 2026-12-20
- Record approved HTTP, project scope and browser run 150 · [`89f45f20`](https://github.com/cluaiz/cluaiz/commit/89f45f20) · 2026-12-20

**cep** (5)

- Workspace.get also names the home and the default folder · [`842b4e9b`](https://github.com/cluaiz/cluaiz/commit/842b4e9b) · 2026-12-25
- Artifacts on Windows while another program holds a file open · [`bad48a56`](https://github.com/cluaiz/cluaiz/commit/bad48a56) · 2026-12-25
- What a caller other than the owner gets of the Cluaiz home · [`877f3f84`](https://github.com/cluaiz/cluaiz/commit/877f3f84) · 2026-12-28
- The calls of 0.4.0 are kept, and a check names what a later version takes away · [`2b43537a`](https://github.com/cluaiz/cluaiz/commit/2b43537a) · 2026-12-30
- Homes filled by 0.4.0 are kept, and a check opens them with the Engine of today · [`d85d9b4d`](https://github.com/cluaiz/cluaiz/commit/d85d9b4d) · 2026-12-30

**automation** (4)

- Verify scheduled page writes and unchanged files in run 148 · [`073baee5`](https://github.com/cluaiz/cluaiz/commit/073baee5) · 2026-12-20
- Prepare project and native approval edge cases · [`9144720b`](https://github.com/cluaiz/cluaiz/commit/9144720b) · 2026-12-21
- The keyword check compares the errors in a fixed order · [`1bc3f8e5`](https://github.com/cluaiz/cluaiz/commit/1bc3f8e5) · 2026-12-29
- A wait after a restart is checked by its saved end, not by the speed of the machine · [`f64fa307`](https://github.com/cluaiz/cluaiz/commit/f64fa307) · 2026-12-31

**engine** (4)

- Record metadata checks and L4 capacity blocker · [`8ddb88bd`](https://github.com/cluaiz/cluaiz/commit/8ddb88bd) · 2026-12-22
- Record query-key source checks and scope correction · [`6520c390`](https://github.com/cluaiz/cluaiz/commit/6520c390) · 2026-12-22
- A failed stop check reports instead of waiting, and two journeys follow the files of 0.4.0 · [`29059390`](https://github.com/cluaiz/cluaiz/commit/29059390) · 2026-12-30
- The tests fit a Windows with short folder names, a coarse clock and a console that obeys a close · [`a61f069f`](https://github.com/cluaiz/cluaiz/commit/a61f069f) · 2026-12-30

**mcp** (3)

- Prepare isolated database connector acceptance · [`c6633ef2`](https://github.com/cluaiz/cluaiz/commit/c6633ef2) · 2026-12-21
- Prepare exact native write approval acceptance · [`f8bc74c3`](https://github.com/cluaiz/cluaiz/commit/f8bc74c3) · 2026-12-21
- Retain concurrent settings integration review · [`3bd579d5`](https://github.com/cluaiz/cluaiz/commit/3bd579d5) · 2026-12-21

**plugins** (2)

- Record run 149 public HTTP calls and redirect checks · [`72233323`](https://github.com/cluaiz/cluaiz/commit/72233323) · 2026-12-20
- Make the one-shot HTTP fixtures read in blocking mode · [`cadc09b7`](https://github.com/cluaiz/cluaiz/commit/cadc09b7) · 2026-12-22

**chat** (2)

- Admission tests wait on the queue state, not on sleeps · [`6b38ebcf`](https://github.com/cluaiz/cluaiz/commit/6b38ebcf) · 2026-12-23
- Keep the explicit queue count asserts after each wait · [`43071b94`](https://github.com/cluaiz/cluaiz/commit/43071b94) · 2026-12-23

**voice** (2)

- Check a private voice corpus before a benchmark uses it · [`e73b3be0`](https://github.com/cluaiz/cluaiz/commit/e73b3be0) · 2026-12-23
- Run 170, jobs in a call and Hindi speech recognition · [`dcb9bc45`](https://github.com/cluaiz/cluaiz/commit/dcb9bc45) · 2026-12-26

**llama** (2)

- Run 187, a throwing llama.cpp and speech beside chat, before and after, on Linux and Windows · [`b52f4512`](https://github.com/cluaiz/cluaiz/commit/b52f4512) · 2026-12-27
- Run 189, a throwing llama.cpp in state calls, MTP calls and the unload, before and after, on Linux · [`30897971`](https://github.com/cluaiz/cluaiz/commit/30897971) · 2026-12-27

**release** (2)

- Run 191, Engine 0.4.0 on Linux, Windows and an NVIDIA GPU, and the upgrade from 0.3.0 · [`67e22388`](https://github.com/cluaiz/cluaiz/commit/67e22388) · 2026-12-28
- Run 191 on 69bd966d, Linux and Windows, with the upgrade from 0.2.0 and the stop test · [`738f18c2`](https://github.com/cluaiz/cluaiz/commit/738f18c2) · 2026-12-28

**memory** (2)

- A saved record is read through the queue that may hold it · [`cca2b42e`](https://github.com/cluaiz/cluaiz/commit/cca2b42e) · 2026-12-29
- Wait for a queue's last pass before a test folder is removed · [`f89da52a`](https://github.com/cluaiz/cluaiz/commit/f89da52a) · 2026-12-31

**http** (1)

- Preserve success assertions in query credential checks · [`fcbe7686`](https://github.com/cluaiz/cluaiz/commit/fcbe7686) · 2026-12-22

**upload** (1)

- Check that hidden Windows files cannot be uploaded · [`09c4fa0c`](https://github.com/cluaiz/cluaiz/commit/09c4fa0c) · 2026-12-22

**storage** (1)

- Add live CEP contract test for storage.usage and delete config · [`ace933c5`](https://github.com/cluaiz/cluaiz/commit/ace933c5) · 2026-12-29

**general** (1)

- Five tests hold behind a linked temporary folder and on slow machines · [`8bf2bea4`](https://github.com/cluaiz/cluaiz/commit/8bf2bea4) · 2026-12-30

**agents** (1)

- Print the call file on Windows without a cmdlet · [`80a4e8a0`](https://github.com/cluaiz/cluaiz/commit/80a4e8a0) · 2026-12-31
