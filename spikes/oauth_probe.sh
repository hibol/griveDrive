#!/usr/bin/env bash
# THROWAWAY spike (milestone 0, probe 2): drive `rclone authorize` with YOUR OAuth client.
#
# The client id/secret are read from the environment, so they never appear in
# the chat, in this file, or in the shell history. The token that rclone prints
# is written to a private temp file (mode 0600) and only its SHAPE is shown
# (key names and lengths, never the values).
#
# Usage (preferred): point it at the JSON file downloaded from Google Cloud.
#   spikes/oauth_probe.sh ~/Desktop/client_secret_XXXX.json
# Usage (alternative): export CLOUDSAVE_CLIENT_ID and CLOUDSAVE_CLIENT_SECRET first.
set -euo pipefail

if [[ $# -ge 1 ]]; then
  # Read id/secret from the JSON file inside python; values are never printed.
  # "installed" is the key Google uses for "Desktop app" clients.
  creds="$(python3 -I - "$1" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
c = d.get("installed") or d.get("web") or {}
print(c["client_id"]); print(c["client_secret"])
PY
)"
  CLOUDSAVE_CLIENT_ID="$(sed -n 1p <<<"$creds")"
  CLOUDSAVE_CLIENT_SECRET="$(sed -n 2p <<<"$creds")"
  unset creds
fi
: "${CLOUDSAVE_CLIENT_ID:?pass the JSON file path, or export CLOUDSAVE_CLIENT_ID}"
: "${CLOUDSAVE_CLIENT_SECRET:?pass the JSON file path, or export CLOUDSAVE_CLIENT_SECRET}"

work="$(mktemp -d)"           # private directory, removed at the end
chmod 700 "$work"
trap 'rm -rf "$work"' EXIT

echo "1/3  rclone authorize: your browser should open; log in and accept."
# The secret is passed as an argument here only because rclone 1.60.1 requires it.
# It is visible in `ps` for the duration of this command (noted in docs/spikes.md).
# stderr is kept so we can observe the messages, but with the state= value masked.
umask 077
rclone authorize drive "$CLOUDSAVE_CLIENT_ID" "$CLOUDSAVE_CLIENT_SECRET" \
  >"$work/stdout.txt" 2> >(sed -E 's/(state=)[A-Za-z0-9_-]+/\1<masked>/' >"$work/stderr.txt") || {
  echo "rclone authorize failed (exit $?). stderr:"; cat "$work/stderr.txt"; exit 1; }

echo
echo "2/3  What rclone printed on stderr (masked):"
cat "$work/stderr.txt"

echo
echo "3/3  Shape of stdout (values hidden):"
python3 -I - "$work/stdout.txt" <<'PY'
import json, re, sys
text = open(sys.argv[1]).read()
print(f"  total length: {len(text)} chars, {text.count(chr(10))} newline(s)")
# The token JSON is a {...} blob somewhere in the output.
m = re.search(r"\{.*\}", text, re.S)
if not m:
    print("  no {...} JSON blob found; first 40 chars are hidden on purpose")
    sys.exit(0)
try:
    data = json.loads(m.group(0))
except Exception as e:
    print("  a {...} blob exists but is not valid JSON:", type(e).__name__)
    sys.exit(0)
print("  JSON blob found. Keys and value lengths:")
for k, v in data.items():
    print(f"    {k}: {type(v).__name__}, length {len(str(v))}")
print("  surrounding text (outside the blob):", repr((text[:m.start()] + text[m.end():]).strip()[:80]))
PY
echo
echo "Done. Temp files are deleted; nothing was written to rclone.conf."
