"""model-donors.py <fp folder> <watch folder> <out donors.json>

Builds the server's donor table (apps/sixm-server/src/resources/donors.json) from a donor rig run:
each fp/batch-*.txt names its `models watch` file, then one line per candidate prop: key, when it
was asked and when it was done (ms since the watch began), and whether an object of it appeared.
A model's corner blocks are the rows with a box; its triangle block is the row after each. Kept:
props that appeared, whose window holds 1-8 clean corner+triangle pairs and nothing ambiguous,
each corner block with planes a grown shape can take: corners, normals and surface (layout
[42, 26, 21, 00, 00]), with or without two texture planes ([42, 26, 21, 28, 28]).
Parts are numbered in load order (part 0 with the largest box: where the collision is).
"""
import json, os, re, sys

def rows(path):
    out = []
    for line in open(path, encoding='utf-8', errors='replace'):
        m = re.match(r'(\d+) (\d+) (\d+) \[([^\]]*)\] ([0-9a-f]{64})(?: box (\S+) (\S+))?', line)
        if m:
            box = None
            if m[6]:
                box = ([float(v) for v in m[6].split(',')], [float(v) for v in m[7].split(',')])
            out.append((int(m[1]), int(m[2]), int(m[3]), m[5], box, m[4].replace(' ', '')))
    return out

def donors(fp_dir, watch_dir):
    kept, why = [], {}
    for name in sorted(os.listdir(fp_dir)):
        lines = open(os.path.join(fp_dir, name)).read().split('\n')
        watch = lines[0].strip()
        if not os.path.exists(watch):
            watch = os.path.join(watch_dir, os.path.basename(watch))
        if not os.path.exists(watch):
            continue
        rs = rows(watch)
        asks = [l.split() for l in lines[1:] if l.strip()]
        for i, (key, a, e, ok) in enumerate(asks):
            a, e = int(a), int(e)
            # Its own window: from its ask to the next one's (or 1.5 s after it was done).
            end = int(asks[i + 1][1]) if i + 1 < len(asks) else e + 1500
            win = [r for r in rs if a - 20 <= r[0] < end]
            if ok != '1':
                why[key] = 'no object'; continue
            corners = [j for j, r in enumerate(win) if r[4]]
            if not corners:
                why[key] = 'no corner block'; continue
            parts, bad = [], False
            for j in corners:
                if j + 1 >= len(win) or win[j + 1][4]:
                    bad = True; break
                c, t = win[j], win[j + 1]
                parts.append({'low': c[4][0], 'high': c[4][1], 'points': [c[1], c[3]], 'triangles': [t[1], t[3]]})
            if bad or not 1 <= len(parts) <= 8:
                why[key] = f'{len(parts)} pairs' if not bad else 'unpaired'; continue
            if any(win[j][5] not in ('42,26,21,00,00', '42,26,21,28,28') for j in corners):
                why[key] = 'other planes'; continue
            if len({p['points'][1] for p in parts}) != len(parts):
                why[key] = 'repeats'; continue
            size = lambda p: sum(p['high'][k] - p['low'][k] for k in range(3))
            parts.sort(key=size, reverse=True)
            for n, p in enumerate(parts):
                p['part'], p['lod'] = n, 0
            kept.append({'key': '0x' + key, 'parts': [{k: p[k] for k in ('part', 'lod', 'low', 'high', 'points', 'triangles')} for p in parts]})
    return kept, why

if __name__ == '__main__':
    kept, why = donors(sys.argv[1], sys.argv[2])
    # A block shared with another prop can't be told apart: neither is kept.
    seen = {}
    for d in kept:
        for p in d['parts']:
            seen.setdefault(p['points'][1], []).append(d['key'])
    shared = {k for ks in seen.values() if len(ks) > 1 for k in ks}
    kept = [d for d in kept if d['key'] not in shared]
    # A named model is one part: only donors of one part. And none the game never offered in a
    # live pass (apps/sixm-server/src/resources/donors-left-out.txt).
    here = os.path.dirname(os.path.abspath(__file__))
    left = os.path.join(here, '..', 'apps', 'sixm-server', 'src', 'resources', 'donors-left-out.txt')
    out_keys = {l.strip() for l in open(left) if l.startswith('0x')}
    kept = [d for d in kept if len(d['parts']) == 1 and d['key'] not in out_keys]
    json.dump(kept, open(sys.argv[3], 'w'), indent=0)
    from collections import Counter
    print('kept', len(kept), 'shared', len(shared), 'refused', Counter(why.values()).most_common())
