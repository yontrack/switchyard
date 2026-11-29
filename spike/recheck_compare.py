#!/usr/bin/env python3
"""THROWAWAY SPIKE CODE. Compares the 2.1.326 recheck runs (spike/work/2.1.326/)
with the 2.1.273 runs (spike/work/). Prints timings, field-set differences and
the transcript records written around approve and Esc. Reads only spike/work/
and the transcript of the spike's own session (its `transcript_path`).
Prints record types, keys and short markers, never prompts or file content.

Usage: python3 spike/recheck_compare.py
"""
import json
import os
from datetime import datetime

SPIKE = os.path.dirname(os.path.abspath(__file__))
OLD = os.path.join(SPIKE, "work")
NEW = os.path.join(SPIKE, "work", "2.1.326")
SCEN = ["main", "interrupt", "deny"]


def load(d, sc, f):
    p = os.path.join(d, sc, f)
    return json.load(open(p)) if os.path.exists(p) else None


def flat_keys(o, pre=""):
    out = set()
    if isinstance(o, dict):
        for k, v in o.items():
            out.add(pre + k)
            if isinstance(v, dict) and k not in ("tool_input", "tool_response", "modelUsage"):
                out |= flat_keys(v, pre + k + ".")
    return out


def event_keys(d, scenarios):
    keys = {}
    for sc in scenarios:
        for e in load(d, sc, "events.json") or []:
            b = e.get("body", {})
            keys.setdefault(b.get("hook_event_name"), set()).update(b.keys())
    return keys


def sl_keys(d, scenarios):
    ks = set()
    for sc in scenarios:
        for x in load(d, sc, "statusline.json") or []:
            ks |= flat_keys(x["body"])
    return ks


def timeline(d, sc):
    s = load(d, sc, "summary.json")
    ev = load(d, sc, "events.json") or []
    sl = load(d, sc, "statusline.json") or []
    sp = s["spawn_ts"]
    rows = [(e["recv_ts"] - sp, "hook", e["body"].get("hook_event_name"),
             e["body"].get("notification_type") or e["body"].get("tool_name") or e["body"].get("source")
             or e["body"].get("reason") or "") for e in ev]
    rows += [(x["recv_ts"] - sp, "statusline", (x["body"].get("model") or {}).get("id"),
              (x["body"].get("cost") or {}).get("total_cost_usd")) for x in sl]
    rows += [(v - sp, "mark", k, "") for k, v in s["marks"].items() if isinstance(v, (int, float))]
    return sorted(rows), s


def ts(r):
    t = r.get("timestamp")
    return datetime.fromisoformat(t.replace("Z", "+00:00")).timestamp() if t else None


def transcript_window(tp, t0, t1):
    out = []
    for line in open(tp):
        r = json.loads(line)
        t = ts(r)
        if t is None or not (t0 <= t <= t1):
            continue
        m = r.get("message") or {}
        c = m.get("content")
        marker = ""
        if isinstance(c, list):
            for x in c:
                if isinstance(x, dict):
                    if x.get("type") == "tool_result":
                        marker += f"tool_result(is_error={x.get('is_error')}) "
                    elif x.get("type") == "text" and "interrupted" in str(x.get("text", "")).lower():
                        marker += repr(x.get("text"))[:70] + " "
                    else:
                        marker += str(x.get("type")) + " "
        extra = {k: r[k] for k in ("toolUseResult", "toolDenialKind", "interruptedMessageId", "subtype")
                 if k in r and isinstance(r[k], (str, int, bool))}
        out.append((round((t - t0) * 1000), r.get("type"), marker.strip(), extra, sorted(r.keys())))
    return out


def main():
    print("== Hook event keys: added / removed (2.1.273 -> 2.1.326), main+interrupt+deny ==")
    ko, kn = event_keys(OLD, SCEN), event_keys(NEW, SCEN)
    for name in sorted(set(ko) | set(kn), key=str):
        a, b = ko.get(name, set()), kn.get(name, set())
        print(f"  {name}: +{sorted(b - a)} -{sorted(a - b)}" + ("" if name in ko else "  (event not seen on 2.1.273)"))
    print("== Status line keys: added / removed ==")
    so, sn = sl_keys(OLD, SCEN), sl_keys(NEW, SCEN)
    print("  +", sorted(sn - so))
    print("  -", sorted(so - sn))
    for sc in SCEN + ["resume-adddir"]:
        rows, s = timeline(NEW, sc)
        print(f"== {sc} (2.1.326) exit={s.get('exit')} notes={s.get('notes')}")
        for t, kind, a, b in rows:
            print(f"  {t*1000:9.0f} ms  {kind:10s} {a} {b}")
    # Transcript of the spike's own session.
    ev = load(NEW, "main", "events.json")
    tp = ev[0]["body"]["transcript_path"]
    print("== transcript:", os.path.basename(tp))
    for sc, a, b in [("interrupt", "sleep.permission_request", "exit.ctrl_c"),
                     ("deny", "permission_request", None)]:
        s = load(NEW, sc, "summary.json")
        m = s["marks"]
        t0 = m[a] - 0.5
        t1 = m.get(b) or (m.get("deny.esc", t0) + 80)
        print(f"-- {sc}: records from {a} - 0.5 s; key marks (ms from that origin): " +
              str({k: round((v - t0) * 1000) for k, v in m.items() if isinstance(v, (int, float))}))
        for row in transcript_window(tp, t0, t1):
            print("  ", row)
    print("== cost-state keys ==")
    cs = [json.loads(l) for l in open(tp) if '"cost-state"' in l]
    cs = [r for r in cs if r.get("type") == "cost-state"]
    old = json.load(open(os.path.join(os.path.dirname(SPIKE), "fixtures", "spike", "transcript", "cost-state-records.json")))
    print("  records:", len(cs), "| +", sorted(flat_keys(cs[-1]) - flat_keys(old[-1])), "-", sorted(flat_keys(old[-1]) - flat_keys(cs[-1])))
    print("  totalCostUSD per record:", [round(r.get("totalCostUSD", 0), 5) for r in cs])
    print("  modelUsage models:", [sorted((r.get("modelUsage") or {}).keys()) for r in cs])


if __name__ == "__main__":
    main()
