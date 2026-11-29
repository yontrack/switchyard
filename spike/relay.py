#!/usr/bin/env python3
"""THROWAWAY SPIKE CODE. Command-hook relay.

SessionStart accepts only `command` and `mcp_tool` hooks (not `http`), so a
wrapper needs a tiny relay process. Claude Code runs this in exec form with the
hook payload on stdin; it POSTs the payload to the spike's loopback endpoint.

Usage (exec form, from the injected settings file):
  relay.py <url> <token-file>
The card ID travels in the URL path; the token is read from a 0600 file so it
never appears on a command line or in the session's environment.
Always exits 0 so a dead endpoint never blocks the session.
"""
import json
import sys
import time
import urllib.request

t0 = time.time()
try:
    url, token_file = sys.argv[1], sys.argv[2]
    body = sys.stdin.buffer.read()
    with open(token_file, "r", encoding="utf-8") as fh:
        token = fh.read().strip()
    req = urllib.request.Request(
        url,
        data=body,
        method="POST",
        headers={
            "Content-Type": "application/json",
            "X-Switchyard-Token": token,
            "X-Switchyard-Relay-Started": f"{t0:.6f}",
        },
    )
    urllib.request.urlopen(req, timeout=2).read()
except Exception as exc:  # never fail the hook
    sys.stderr.write(f"relay error: {exc}\n")
sys.exit(0)
