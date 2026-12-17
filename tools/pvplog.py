#!/usr/bin/env python3
"""Reads a fight log (`pvplog on` in the FasterMP console; `sixm-pvp-*.txt` in
the game's logs folder) and says how running, shooting and fighting looked.

    python tools/pvplog.py <sixm-pvp-*.txt> [more logs of the same fight]

With one log: what this game sent, what it got from each player, and how
their copies followed. With a second game's log of the same session, each
copy here is also scored against what its player's own game sent (`tx`).

    python tools/pvplog.py <log> --path <player id> [from_ms [to_ms]] > route.csv

writes what that player's game sent, as it arrived, as a path the test bot
plays back (`sixm-server bot ... --path route.csv`): the same running,
aiming and firing again, at the same place, to try a change against.
"""
import bisect
import math
import re
import statistics
import sys
from collections import Counter, defaultdict

SHOOTING, AIMING, RAGDOLL, DEAD = 0x400, 0x200, 0x100, 0x80
MOVING = 0x7


def parse(path):
    rows = []
    head = {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            parts = raw.rstrip("\n").split(" ")
            if len(parts) < 2 or not parts[0].isdigit():
                continue
            fields = {}
            for word in parts[2:]:
                key, eq, value = word.partition("=")
                if eq:
                    fields[key] = value
            if parts[1] == "start":
                head = fields
            rows.append((int(parts[0]), parts[1], fields))
    return head, rows


def vec(text):
    return tuple(float(v) for v in text.split(","))


def dist(a, b):
    return math.sqrt(sum((x - y) ** 2 for x, y in zip(a, b)))


def pct(values, q):
    if not values:
        return float("nan")
    values = sorted(values)
    return values[min(len(values) - 1, int(q * len(values)))]


def spread(values, unit="", digits=0):
    if not values:
        return "none"
    f = f"{{:.{digits}f}}"
    return (f"n={len(values)} mean={f.format(statistics.fmean(values))}{unit} "
            f"p50={f.format(pct(values, .5))} p90={f.format(pct(values, .9))} "
            f"p99={f.format(pct(values, .99))} max={f.format(max(values))}")


def pace(speed):
    if speed < 0.3:
        return "still"
    if speed < 2.6:
        return "walk"
    if speed < 5.5:
        return "run"
    return "sprint"


class Path:
    """A player's states by their own clock: where they were at a time."""

    def __init__(self, samples):
        samples = sorted(set(samples))
        self.t = [s[0] for s in samples]
        self.p = [s[1] for s in samples]

    def at(self, t):
        if not self.t or t < self.t[0] - 500 or t > self.t[-1] + 500:
            return None
        i = bisect.bisect_left(self.t, t)
        if i == 0:
            return self.p[0]
        if i == len(self.t):
            return self.p[-1]
        a, b = self.t[i - 1], self.t[i]
        if b - a > 1000:
            return None
        k = (t - a) / (b - a) if b > a else 0.0
        return tuple(x + (y - x) * k for x, y in zip(self.p[i - 1], self.p[i]))

    def behind(self, shown, t, most=1500):
        """How long before `t` (ms) the player was nearest to `shown`."""
        best = None
        for back in range(0, most + 1, 10):
            where = self.at(t - back)
            if where is None:
                continue
            d = dist(where, shown)
            if best is None or d < best[0] - 1e-4:
                best = (d, back)
        return best


def bursts(times, gap=400):
    out, run = [], []
    for t in times:
        if run and t - run[-1] > gap:
            out.append(run)
            run = []
        run.append(t)
    if run:
        out.append(run)
    return out


def rate_text(times, name):
    runs = [r for r in bursts(times) if len(r) >= 3]
    if not runs:
        return f"  {name}: {len(times)} in all, no burst of three or more"
    gaps = [b - a for r in runs for a, b in zip(r, r[1:])]
    seconds = sum(r[-1] - r[0] for r in runs) / 1000
    count = sum(len(r) - 1 for r in runs)
    return (f"  {name}: {len(times)} in all; in {len(runs)} bursts {count / seconds:.1f} a second, "
            f"gaps ms {spread(gaps)}")


def report(path, others):
    head, rows = parse(path)
    kinds = Counter(k for _, k, _ in rows)
    if not rows:
        print(f"{path}: no lines")
        return
    span = (rows[-1][0] - rows[0][0]) / 1000
    print(f"== {path}")
    print(f"build {head.get('build', '?')}, {span:.0f} s, lines: " + ", ".join(f"{k} {n}" for k, n in kinds.most_common()))

    net = [f for _, k, f in rows if k == "net"]
    if net:
        fps = [float(f["fps"]) for f in net if "fps" in f]
        srv = [float(f["srv_rtt"]) for f in net if f.get("srv_rtt", "-1") != "-1"]
        print(f"frames a second {spread(fps)}; server round trip ms {spread(srv)}")

    # What we sent.
    tx = [(t, f) for t, k, f in rows if k == "tx"]
    if tx:
        gaps = [b[0] - a[0] for a, b in zip(tx, tx[1:]) if b[0] - a[0] < 2000]
        print(f"\n-- sent: {len(tx)} states, gaps ms {spread(gaps)}")
        shots = [t for t, k, _ in rows if k == "shot"]
        flagged = [t for t, f in tx if int(f["fl"], 16) & SHOOTING]
        if shots or flagged:
            print(rate_text(shots, "our shots (frames the weapon fired)"))
            print(rate_text(flagged, "states of ours that said `shooting`"))
    swings = Counter(f.get("how", "?") for _, k, f in rows if k == "swing_tx")
    hits_tx = [f for _, k, f in rows if k == "hit_tx"]
    hits_rx = [f for _, k, f in rows if k == "hit_rx"]
    if swings or hits_tx or hits_rx:
        print(f"  swings sent {sum(swings.values())} {dict(swings)}; hits sent {len(hits_tx)} "
              f"(damage {sum(int(f['dmg']) for f in hits_tx)}); hits taken {len(hits_rx)} "
              f"(damage {sum(int(f['dmg']) for f in hits_rx)})")
    me = [(t, f) for t, k, f in rows if k == "me"]
    reach = [float(f["aimed_m"]) for _, f in me if "aimed_m" in f and f.get("mel", "0") != "0"]
    if reach:
        print(f"  our blows: metres to the copy they were aimed at {spread(reach, digits=2)}")

    # What came from each player, and how their copy followed.
    by = defaultdict(lambda: defaultdict(list))
    for t, k, f in rows:
        if "id" in f:
            by[f["id"]][k].append((t, f))
        elif k == "swing_rx":
            by[f.get("from", "?")][k].append((t, f))
    for who in sorted(by, key=lambda w: -len(by[w]["pup"])):
        got = by[who]
        rx = got["rx"]
        if not rx:
            continue
        print(f"\n-- player {who}")
        gaps = [int(f["gap"]) for _, f in rx if 0 <= int(f["gap"]) < 2000]
        steps = Counter(int(f["step"]) for _, f in rx)
        skipped = sum(n * (s - 1) for s, n in steps.items() if 1 < s < 50)
        late = sum(n for s, n in steps.items() if s < 0)
        print(f"  states: {len(rx)}, gaps ms {spread(gaps)}")
        print(f"  counts skipped {skipped} ({100 * skipped / max(1, skipped + len(rx)):.0f}%: lost, or thinned by the server), out of turn {late}")
        # Their clock against ours: the least delayed state.
        offset = min(int(f["at"]) - int(f["t"]) for _, f in rx)
        jitter = [int(f["at"]) - int(f["t"]) - offset for _, f in rx]
        print(f"  arrival jitter over the least delayed, ms {spread(jitter)}")
        path = Path([(int(f["t"]), vec(f["pos"])) for _, f in rx])
        truth = others.get(who)

        pup = [(t, f) for t, f in got["pup"] if "veh" not in f]
        if pup:
            print(f"  on foot, {len(pup)} frames of the copy:")
            groups = defaultdict(lambda: defaultdict(list))
            doing = Counter()
            for t, f in pup:
                g = groups[pace(float(f["tspd"]))]
                shown = vec(f["at"])
                g["err"].append(float(f["err"]))
                g["spd"].append(float(f["spd"]) - float(f["tspd"]))
                g["turn"].append(abs((float(f["hd"]) - float(f["thd"]) + 540) % 360 - 180))
                now = path.at(t - offset)
                if now is not None:
                    g["now"].append(dist(shown, now))
                back = path.behind(shown, t - offset)
                if back is not None and float(f["tspd"]) >= 1.0:
                    g["behind"].append(back[1])
                    g["off"].append(back[0])
                if truth is not None:
                    real = truth.at(t - offset)
                    if real is not None:
                        g["real"].append(dist(shown, real))
                doing[f["do"]] += 1
            for name in ("still", "walk", "run", "sprint"):
                g = groups.get(name)
                if not g:
                    continue
                print(f"    {name}: {len(g['err'])} frames")
                print(f"      off its target, m          {spread(g['err'], digits=2)}")
                print(f"      off where they were by then {spread(g['now'], digits=2)}")
                if g["real"]:
                    print(f"      off their own game's place  {spread(g['real'], digits=2)}")
                if g["behind"]:
                    print(f"      shown this long ago, ms     {spread(g['behind'])}")
                    print(f"      and off that path, m        {spread(g['off'], digits=2)}")
                print(f"      speed over theirs, m/s      {spread(g['spd'], digits=2)}")
                print(f"      heading off theirs, deg     {spread(g['turn'])}")
            print("    doing: " + ", ".join(f"{k} {100 * n / len(pup):.0f}%" for k, n in doing.most_common(8)))
            snaps = Counter(f.get("kind", "?") for _, f in got["snap"])
            if snaps:
                print(f"    put in place: {dict(snaps)}")
            posed = Counter(f.get("bones", "none") for _, f in pup)
            print("    body movements on the copy: " + ", ".join(f"{k} {100 * n / len(pup):.0f}%" for k, n in posed.most_common()))

        flagged = [int(f["at"]) for _, f in rx if int(f["fl"], 16) & SHOOTING]
        played = [t for t, _ in got["shot_play"]]
        if flagged or played:
            print("  shooting:")
            print(rate_text(flagged, "  states of theirs that said `shooting`"))
            print(rate_text(played, "  shots shown on their copy"))
            if truth is not None and truth.shots:
                print(rate_text(truth.shots, "  shots their own game fired"))

        rxs, plays, drops = got["swing_rx"], got["swing_play"], got["swing_drop"]
        if rxs or plays:
            how = Counter(f.get("how", "?") for _, f in rxs)
            ok = [f for _, f in plays if f.get("ok") == "1"]
            waited = [int(f["waited"]) for f in ok]
            apart = [float(f["apart"]) for f in ok if float(f["apart"]) >= 0]
            print(f"  swings: got {len(rxs)} {dict(how)}; tasked {len(ok)} of {len(plays)} tries, dropped {len(drops)}")
            if waited:
                print(f"    from the word to the task, ms {spread(waited)}; metres from its target then {spread(apart, digits=2)}")
            clears = got["fight_clear"]
            if clears:
                print(f"    fights of its own ended: {len(clears)} ({sum(1 for _, f in clears if f.get('reclaim') == '1')} to take it back)")
        near = [(t, f) for t, f in pup if "mel" in f]
        fighting = [(t, f) for t, f in near if f["mel"] == "1" or f.get("cmb") == "1"]
        if fighting:
            away = [float(f["away"]) for _, f in fighting]
            bones = Counter(f.get("bones", "none") for _, f in fighting)
            err = [float(f["err"]) for _, f in fighting]
            print(f"    copy in a melee move or combat: {len(fighting)} frames; metres from us {spread(away, digits=2)}; "
                  f"off its target {spread(err, digits=2)}; body movements {dict(bones)}")


class Truth(Path):
    """Another game's own `tx` and `shot` lines."""

    def __init__(self, rows):
        super().__init__([(int(f["t"]), vec(f["pos"])) for _, k, f in rows if k == "tx"])
        self.shots = [t for t, k, _ in rows if k == "shot"]


def write_path(log, who, start, end):
    """The states of player `who` that arrived between `start` and `end` (our
    clock, ms), as the bot's path lines. Times are the sender's own clock, so
    the path is as even as the sender made it, not as it arrived."""
    _, rows = parse(log)
    first = None
    last = -1
    print("# ms,x,y,z,heading,speed,flags,vehicle,pitch,roll,seat,vx,vy,vz,aimx,aimy,aimz,weapon")
    for clock, kind, f in rows:
        if kind != "rx" or f.get("id") != who or not start <= clock <= end:
            continue
        t = int(f["t"])
        # A sender that started again counts its clock from nothing.
        if first is None or t < first:
            first, last = t, -1
        if t - first <= last or "veh" in f:
            continue
        last = t - first
        aim = f.get("aim", "0,0,0")
        print(f"{last},{f['pos']},{f['hd']},{f['spd']},{int(f['fl'], 16)},0,0,0,-128,{f['vel']},{aim},{f['wpn']}")


def main():
    paths = sys.argv[1:]
    if not paths:
        sys.exit(__doc__)
    if "--path" in paths:
        at = paths.index("--path")
        rest = paths[at + 1:]
        if at != 1 or not rest:
            sys.exit(__doc__)
        start = int(rest[1]) if len(rest) > 1 else 0
        end = int(rest[2]) if len(rest) > 2 else 1 << 62
        return write_path(paths[0], rest[0], start, end)
    parsed = {p: parse(p) for p in paths}
    for path in paths:
        # A log whose `tx` counts are another log's `rx` counts of a player is that player's.
        others = {}
        mine = {(int(f["seq"]), int(f["t"])) for _, k, f in parsed[path][1] if k == "rx"}
        ids = defaultdict(Counter)
        for _, k, f in parsed[path][1]:
            if k == "rx":
                ids[(int(f["seq"]), int(f["t"]))][f["id"]] += 1
        for other in paths:
            if other == path:
                continue
            votes = Counter()
            for _, k, f in parsed[other][1]:
                key = (int(f["seq"]), int(f["t"])) if k == "tx" else None
                if key in mine:
                    votes.update(ids[key])
            if votes:
                others[votes.most_common(1)[0][0]] = Truth(parsed[other][1])
        report(path, others)
        print()


if __name__ == "__main__":
    main()
