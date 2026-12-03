import json, os, sys, collections
root = sys.argv[1]; out = sys.argv[2]
rows = []
for d in sorted(os.listdir(root)):
    p = os.path.join(root, d)
    if not os.path.isdir(p): continue
    h = json.load(open(os.path.join(p, 'session.json'), encoding='utf-8')) if os.path.isfile(os.path.join(p, 'session.json')) else {}
    kinds = collections.Counter(); view = {}
    ev = os.path.join(p, 'events.jsonl')
    if os.path.isfile(ev):
        for l in open(ev, encoding='utf-8'):
            try: e = json.loads(l)
            except Exception: kinds['BAD LINE'] += 1; continue
            kinds[e['kind']] += 1
            if e['kind'] == 'app.message': view[e.get('msg_id')] = e
            if e['kind'] == 'app.message.deleted': view.pop(e.get('msg_id'), None)
    size = lambda q: sum(os.path.getsize(os.path.join(a, f)) for a, _, fs in os.walk(q) for f in fs) if os.path.isdir(q) else 0
    kv = size(os.path.join(p, 'kv')); ck = os.path.join(p, 'checkpoints')
    src = (h.get('app') or {}).get('source', 'api')
    rows.append(dict(id=d, src=src, title=(h.get('title') or '')[:45].replace('|', '/'), msgs=len(view),
        tools=kinds['tool_call'] + sum(1 for e in view.values() if (e.get('message') or {}).get('role') == 'tool'),
        cards=kinds['card_enrichment'] + kinds['episode_summary'], ledger=os.path.isfile(os.path.join(p, 'ledger.json')),
        kv=kv, ck=len(os.listdir(ck)) if os.path.isdir(ck) else 0, blobs=len(os.listdir(os.path.join(p, 'blobs'))) if os.path.isdir(os.path.join(p, 'blobs')) else 0,
        header=bool(h), events=os.path.isfile(ev)))
mb = lambda b: f'{b/1e6:.0f} MB' if b else '-'
L = []
L.append('# Session folders report (2026-12-03)\n')
L.append(f'Folder: `memory/sessions/`. {len(rows)} sessions: ' + ', '.join(f'{v} {k}' for k, v in collections.Counter(r["src"] for r in rows).items()) + '.\n')
L.append('What a chat folder holds:\n')
L.append('- `session.json`: title, times, where the chat came from (`source`: app, cli, api). Always there.')
L.append('- `events.jsonl`: every message, tool call and tool result, in order (one line each). Always there.')
L.append('- `ledger.json`: what the Engine added to each answer. Only when the Engine itself answered in this chat.')
L.append('- `kv/`: the saved model state, so the chat opens fast. Only for chats a model answered on this machine; a cache, not a backup.')
L.append('- `checkpoints/`: copies of files before the coding agent changed them (for undo). Only when the agent changed a file.')
L.append('- `blobs/`: big attachments and long tool output. Only when the chat had one.\n')
bad = [r for r in rows if not (r['header'] and r['events'] and r['msgs'])]
L.append(f'Every folder has session.json + events.jsonl + at least one message: **{"yes" if not bad else "NO: " + ", ".join(r["id"] for r in bad)}**.\n')
L.append('| Session | Source | Title | Messages | Tool steps | Cards | ledger | kv | checkpoints | blobs |')
L.append('|---|---|---|---|---|---|---|---|---|---|')
for r in sorted(rows, key=lambda r: r['id']):
    L.append(f"| {r['id']} | {r['src']} | {r['title']} | {r['msgs']} | {r['tools']} | {r['cards']} | {'yes' if r['ledger'] else '-'} | {mb(r['kv'])} | {r['ck'] or '-'} | {r['blobs'] or '-'} |")
open(out, 'w', encoding='utf-8').write('\n'.join(L) + '\n')
print(len(rows), 'sessions; bad:', [r['id'] for r in bad])
