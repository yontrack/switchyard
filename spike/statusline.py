#!/usr/bin/env python3
"""THROWAWAY SPIKE CODE. Status line tap with chaining.

Injected as the session's `statusLine.command`. It:
1. forwards the status line JSON (model, cost, tokens) to the loopback endpoint;
2. runs the user's own status line command, if one was configured, with the
   same stdin and environment, and prints its output, so the user keeps it.

Usage: statusline.py <url> <token-file> [<chained shell command>]
"""
import subprocess
import sys
import urllib.request

data = sys.stdin.buffer.read()
try:
    url, token_file = sys.argv[1], sys.argv[2]
    with open(token_file, "r", encoding="utf-8") as fh:
        token = fh.read().strip()
    req = urllib.request.Request(
        url,
        data=data,
        method="POST",
        headers={"Content-Type": "application/json", "X-Switchyard-Token": token},
    )
    urllib.request.urlopen(req, timeout=1).read()
except Exception as exc:
    sys.stderr.write(f"statusline tap error: {exc}\n")

chained = sys.argv[3] if len(sys.argv) > 3 else ""
if chained:
    # Same contract Claude Code gives a status line: shell command, JSON on
    # stdin, COLUMNS/LINES in the environment (inherited).
    proc = subprocess.run(chained, shell=True, input=data, capture_output=True)
    sys.stdout.buffer.write(proc.stdout)
    sys.exit(proc.returncode)
sys.stdout.write("switchyard-tap\n")
