import sys, json, collections
sys.path.insert(0, '.')
from cep import *
B = r'C:\Users\<user>\Documents\cluaiz-chat-backup-2026-12-03'
roots = [B + r'\home-data-chats', B + r'\home-workspace-data-chats', B + r'\my-you-data-chats', B + r'\appdata-data']
t = task('chat.import_app', {'all': True, 'roots': roots})
rows = t['result']['chats']
print(collections.Counter(r['status'] for r in rows))
print('messages', sum(r.get('messages', 0) for r in rows))
bad = 0
for r in rows:
    if r['status'] == 'imported' and r['messages']:
        got = cep('memory.messages', {'chat_id': r['chat_id']})['total']
        if got != r['messages']:
            bad += 1
            print('mismatch', r['chat_id'], got, r['messages'])
print('mismatches', bad)
chats = cep('memory.chats', {'limit': 5000})
print('chats listed', chats['total'])
