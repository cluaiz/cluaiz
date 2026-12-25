"""first.py <files>: the first turn of every conversation that names its work: started, or a question instead; by id"""
import json,sys,collections
W=("clear","followup","followup_busy","different","parallel")
for f in sys.argv[1:]:
    c=collections.Counter(); by=collections.defaultdict(list)
    for l in open(f,encoding='utf8'):
        t=json.loads(l)
        if t['kind'] not in W or t['n']>1 or 'answer' not in t['turns'][0]: continue
        x=t['turns'][0]; k='started' if x['jobs'] else 'asked' if ('?' in x['answer'] or '？' in x['answer']) else 'nothing'
        c[k]+=1; c['n']+=1; by[t['id']].append(k[0])
    print(f[-60:],dict(c)); print('  ',{k:''.join(v) for k,v in by.items() if set(v)!={'s'}})
