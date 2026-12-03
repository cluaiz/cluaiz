# Chat folders report (2026-12-03)

Folder: `memory/chats/`. 73 chats: 45 cli, 22 app, 6 api.

What a chat folder holds:

- `chat.json`: title, times, where the chat came from (`source`: app, cli, api). Always there.
- `events.jsonl`: every message, tool call and tool result, in order (one line each). Always there.
- `ledger.json`: what the Engine added to each answer. Only when the Engine itself answered in this chat.
- `kv/`: the saved model state, so the chat opens fast. Only for chats a model answered on this machine; a cache, not a backup.
- `checkpoints/`: copies of files before the coding agent changed them (for undo). Only when the agent changed a file.
- `blobs/`: big attachments and long tool output. Only when the chat had one.

Every folder has chat.json + events.jsonl + at least one message: **yes**.

| Chat | Source | Messages | Tool steps | Cards | ledger | kv | checkpoints | blobs |
|---|---|---|---|---|---|---|---|---|
| chat_20261031_183657_9804 | cli | 6 | 1 | 0 | - | - | - | - |
| chat_20261031_184039_9804 | cli | 6 | 0 | 0 | - | - | - | - |
| chat_20261031_212644_9804 | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261031_214354_9804 | cli | 14 | 4 | 0 | - | - | - | - |
| chat_20261031_214634_9804 | cli | 5 | 2 | 0 | - | - | - | - |
| chat_20261031_221205_9804 | cli | 6 | 1 | 0 | - | - | - | - |
| chat_20261031_221542_9804 | cli | 12 | 0 | 0 | - | - | - | - |
| chat_20261031_222511_9804 | cli | 6 | 0 | 0 | - | - | - | - |
| chat_20261031_223420_a0bf | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261031_224403_a0bf | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261031_230440_a0bf | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261031_230932_vaju | app | 22 | 0 | 2 | - | 139 MB | - | - |
| chat_20261031_232508_9804 | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261101_004123_a0bf | cli | 8 | 2 | 0 | - | - | - | - |
| chat_20261101_064231_a0bf | cli | 27 | 12 | 0 | - | - | - | - |
| chat_20261101_065753_a0bf | cli | 10 | 3 | 0 | - | - | - | - |
| chat_20261101_070334_a0bf | cli | 14 | 4 | 0 | - | - | - | - |
| chat_20261101_071947_a0bf | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261101_135901_a0bf | cli | 4 | 1 | 0 | - | - | - | - |
| chat_20261101_161959_bc95 | cli | 16 | 7 | 0 | - | - | - | - |
| chat_20261101_185303_a0bf | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261101_211547_c897 | cli | 6 | 2 | 0 | - | - | - | - |
| chat_20261101_211816_c897 | cli | 4 | 1 | 0 | - | - | - | - |
| chat_20261101_211906_c897 | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261101_215514_faf1 | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261101_215546_faf1 | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261101_215612_faf1 | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261101_215646_faf1 | cli | 6 | 2 | 0 | - | - | - | - |
| chat_20261101_215755_faf1 | cli | 6 | 2 | 0 | - | - | - | - |
| chat_20261101_220655_b02b | cli | 6 | 2 | 0 | - | - | - | - |
| chat_20261101_222217_e745 | cli | 12 | 5 | 0 | - | - | - | - |
| chat_20261101_222559_e745 | cli | 4 | 1 | 0 | - | - | - | - |
| chat_20261101_230257_a0bf | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261101_231129_a0bf | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261103_122748_672b | cli | 4 | 1 | 0 | - | - | - | - |
| chat_20261110_121428_0c2f | cli | 4 | 1 | 0 | - | - | - | - |
| chat_20261113_135640_ca2y | app | 8 | 0 | 0 | - | - | - | - |
| chat_20261113_165817_34io | app | 16 | 7 | 2 | - | - | - | - |
| chat_20261113_174632_gm85 | app | 5 | 2 | 0 | - | - | - | - |
| chat_20261113_182453_12mq | app | 3 | 1 | 0 | - | - | - | - |
| chat_20261113_184406_mkq2 | app | 12 | 5 | 0 | - | - | - | - |
| chat_20261113_210445_tdgy | app | 2 | 0 | 0 | - | - | - | - |
| chat_20261113_213656_rwm1 | app | 2 | 1 | 0 | - | 135 MB | - | - |
| chat_20261116_153832_5c30 | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261116_183529_5c30 | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261116_183607_5c30 | cli | 2 | 0 | 0 | - | - | - | - |
| chat_20261119_075848_lk3g | app | 16 | 0 | 0 | - | 135 MB | - | - |
| chat_20261119_081051_80c4 | app | 4 | 0 | 0 | - | 133 MB | - | - |
| chat_20261119_093834_wbi3 | app | 2 | 0 | 0 | - | 132 MB | - | - |
| chat_20261119_115756_7w8g | app | 2 | 0 | 0 | - | - | - | - |
| chat_20261119_135024_fa5h | app | 6 | 0 | 0 | - | 135 MB | - | - |
| chat_20261119_141847_8sgn | app | 11 | 4 | 1 | - | 134 MB | - | - |
| chat_20261119_211051_klc7 | app | 6 | 0 | 1 | - | 122 MB | - | - |
| chat_20261122_191716_5zwt | app | 7 | 8 | 1 | - | 0 MB | - | - |
| chat_20261123_075337_5c30 | cli | 6 | 1 | 0 | - | - | - | - |
| chat_20261123_185615_fbn4 | app | 41 | 10 | 6 | - | 75 MB | - | 2 |
| chat_20261127_131756_pnre | app | 4 | 0 | 0 | - | 21 MB | - | - |
| chat_20261127_134904_gw2y | app | 4 | 0 | 0 | - | 21 MB | - | - |
| chat_20261127_135954_4bvq | app | 12 | 0 | 0 | - | 22 MB | - | - |
| chat_20261127_140851_1v6m | app | 4 | 0 | 0 | - | 21 MB | - | - |
| chat_20261128_162416_zbbt | api | 3 | 0 | 0 | - | 19 MB | - | - |
| chat_20261129_063435_zvs2 | api | 4 | 0 | 0 | - | - | - | - |
| chat_20261129_113225_8enu | api | 2 | 1 | 0 | - | - | - | - |
| chat_20261129_113339_j62t | api | 4 | 2 | 0 | - | - | - | - |
| chat_20261202_173505_cfcy | app | 1 | 0 | 0 | - | 19 MB | - | - |
| chat_20261203_085401_124c | cli | 1 | 0 | 0 | - | - | - | - |
| chat_20261203_085449_124c | cli | 1 | 0 | 0 | - | - | - | - |
| chat_20261203_085511_124c | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261203_090159_124c | cli | 4 | 1 | 0 | - | - | - | - |
| chat_20261203_093010_fea3 | cli | 4 | 0 | 0 | - | - | - | - |
| chat_20261203_093116_fea3 | cli | 6 | 2 | 0 | - | - | 1 | - |
| chat_20261203_realtest_68212 | api | 4 | 0 | 4 | yes | 137 MB | - | - |
| chat_20261203_realtest_70568 | api | 4 | 0 | 2 | yes | 122 MB | - | - |
