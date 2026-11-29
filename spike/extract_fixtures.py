#!/usr/bin/env python3
"""THROWAWAY SPIKE CODE. Copies observed payloads from spike/work/ into
fixtures/spike/, redacting the home directory and removing per-launch tokens.

Output:
  fixtures/spike/hooks/<scenario>/NN-<Event>[-<detail>].json  one payload each
  fixtures/spike/sequences/<scenario>.jsonl                   ordered stream for
      state-machine tests; the last line is the process exit observed by the
      harness ({"kind": "process_exit", ...}), which is not a hook event.
  fixtures/spike/statusline/<scenario>.json                   status line payloads
  fixtures/spike/transcript/*.json                            transcript record shapes
  fixtures/spike/settings/session-settings.example.json       injected settings

`python3 spike/extract_fixtures.py 2.1.326` reads spike/work/2.1.326/ (the
recheck runs) and writes the same layout under fixtures/spike/2.1.326/. The
default run never deletes a versioned folder.
"""
import json
import os
import re
import shutil
import sys

SPIKE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(SPIKE)
VERSION = sys.argv[1] if len(sys.argv) > 1 else None
WORK = os.path.join(SPIKE, "work", *([VERSION] if VERSION else []))
OUT = os.path.join(REPO, "fixtures", "spike", *([VERSION] if VERSION else []))
HOME = os.path.expanduser("~")
SCENARIOS = ["main", "resume", "interrupt", "deny", "resize", "trust", "failed-bad-resume",
             "failed-sigterm", "failed-sighup", "failed-sigkill", "failed-endpoint-down"]
if VERSION:
    SCENARIOS = ["main", "interrupt", "deny", "resume-adddir"]


def redact(obj, tokens):
    s = json.dumps(obj)
    s = s.replace(HOME, "/Users/USER")
    s = s.replace(os.path.basename(HOME), "USER") if len(os.path.basename(HOME)) > 3 else s
    for t in tokens:
        s = s.replace(t, "<per-launch-token>")
    return json.loads(s)


def tokens_for(d):
    p = os.path.join(d, "token")
    return [open(p).read().strip()] if os.path.exists(p) else []


def main():
    for sub in ["hooks", "sequences", "statusline", "transcript", "settings"]:
        if os.path.exists(os.path.join(OUT, sub)):
            shutil.rmtree(os.path.join(OUT, sub))
        os.makedirs(os.path.join(OUT, sub))
    for sc in SCENARIOS:
        d = os.path.join(WORK, sc)
        if not os.path.exists(os.path.join(d, "summary.json")):
            print("skip", sc)
            continue
        toks = tokens_for(d)
        summ = json.load(open(os.path.join(d, "summary.json")))
        spawn = summ.get("spawn_ts", 0)
        events = json.load(open(os.path.join(d, "events.json")))
        hd = os.path.join(OUT, "hooks", sc)
        os.makedirs(hd)
        seq = []
        for i, e in enumerate(events):
            b = e.get("body", {})
            name = b.get("hook_event_name", "unknown")
            detail = b.get("notification_type") or b.get("tool_name") or b.get("source") or b.get("reason") or ""
            rec = {
                "t_ms_since_spawn": round((e["recv_ts"] - spawn) * 1000),
                "transport": "command-relay" if e.get("relay_started") else "http",
                "card_from_path": e["card_from_path"],
                "card_from_header": e["card_from_header"],
                "body": b,
            }
            rec = redact(rec, toks)
            fn = f"{i:02d}-{name}" + (f"-{detail}" if detail else "") + ".json"
            json.dump(rec, open(os.path.join(hd, fn), "w"), indent=2)
            seq.append({"kind": "hook", **rec})
        if summ.get("exit"):
            seq.append({"kind": "process_exit", **summ["exit"],
                        "note": "observed by the harness via waitpid, not a hook"})
        with open(os.path.join(OUT, "sequences", f"{sc}.jsonl"), "w") as fh:
            for r in seq:
                fh.write(json.dumps(r) + "\n")
        sl = json.load(open(os.path.join(d, "statusline.json")))
        if sl:
            sl = [redact({"t_ms_since_spawn": round((x["recv_ts"] - spawn) * 1000), "body": x["body"]}, toks) for x in sl]
            json.dump(sl, open(os.path.join(OUT, "statusline", f"{sc}.json"), "w"), indent=2)
        if sc == "main":
            st = json.load(open(os.path.join(d, "session-settings.json")))
            json.dump(redact(st, toks), open(os.path.join(OUT, "settings", "session-settings.example.json"), "w"), indent=2)
    # Transcript shapes for the main session (content stripped).
    main_ev = json.load(open(os.path.join(WORK, "main", "events.json")))
    tp = main_ev[0]["body"]["transcript_path"]
    cost, assistant = [], None
    with open(tp) as fh:
        for line in fh:
            r = json.loads(line)
            if r.get("type") == "cost-state":
                cost.append(r)
            elif r.get("type") == "assistant" and assistant is None:
                assistant = r
    # Interrupt marker from the interrupt run's transcript (same session file).
    interrupt = []
    with open(tp) as fh:
        for line in fh:
            r = json.loads(line)
            c = (r.get("message") or {}).get("content")
            if r.get("type") == "user" and isinstance(c, list) and any(
                    isinstance(x, dict) and ("interrupted by user" in str(x.get("text", ""))
                                             or "doesn't want to proceed" in str(x.get("content", "")))
                    for x in c):
                interrupt.append(r)
    if assistant:
        assistant["message"]["content"] = [{"type": x.get("type"), "_content": "<stripped>"}
                                           for x in assistant["message"].get("content", [])]
    json.dump(redact(cost, []), open(os.path.join(OUT, "transcript", "cost-state-records.json"), "w"), indent=2)
    json.dump(redact(assistant, []), open(os.path.join(OUT, "transcript", "assistant-record.json"), "w"), indent=2)
    if interrupt:
        json.dump(redact(interrupt, []), open(os.path.join(OUT, "transcript", "interrupt-and-deny-records.json"), "w"), indent=2)
    # Check nothing private slipped through.
    all_tokens = [t for s in SCENARIOS for t in tokens_for(os.path.join(WORK, s))]
    user = os.path.basename(HOME)
    bad = []
    for root, _, files in os.walk(OUT):
        for f in files:
            txt = open(os.path.join(root, f)).read()
            if HOME in txt or user in txt or any(t in txt for t in all_tokens):
                bad.append(f)
    print("fixtures written to", OUT, "| leaks:", bad or "none")


if __name__ == "__main__":
    main()
