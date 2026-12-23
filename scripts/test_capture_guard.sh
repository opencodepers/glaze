#!/usr/bin/env bash
# Tests for scripts/capture-shot.sh: SIGSEGV retry, permanent failure,
# invalid/empty output rejection and no-retry success. Run from anywhere:
#   bash scripts/test_capture_guard.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GUARD="$ROOT/scripts/capture-shot.sh"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/glaze-capture-guard-test.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

# Build a tiny valid 1x1 PNG once for the helpers to copy.
VALID_PNG="$TMP/valid.png"
printf '\211PNG\r\n\032\n\000\000\000\rIHDR\000\000\000\001\000\000\000\001\010\006\000\000\000\037\025\304\211\000\000\000\nIDATx\234c\140\000\000\000\002\000\001\342!\274\063\000\000\000\000IEND\256B\140\202' > "$VALID_PNG"

# Helper: counts invocations, crumbs on the first try, writes a valid PNG on the second.
cat > "$TMP/flaky.sh" <<'EOF'
#!/usr/bin/env bash
out="$1"
state="$2"
count=0
[ -f "$state" ] && count="$(cat "$state")"
count=$((count + 1))
printf '%s' "$count" > "$state"
if [ "$count" -eq 1 ]; then
  kill -SEGV $$
fi
cp "$3" "$out"
EOF
chmod +x "$TMP/flaky.sh"

# (a) First attempt SIGSEGV (139), second writes a valid PNG -> success, 2 attempts.
echo "== (a) retry after SIGSEGV"
STATE="$TMP/a.count"
OUT="$TMP/a.png"
CAPTURE_SHOT_ATTEMPTS=3 CAPTURE_SHOT_RETRY_DELAY=0 \
  bash "$GUARD" "$OUT" "$TMP/flaky.sh" "$OUT" "$STATE" "$VALID_PNG" \
  > "$TMP/a.log" 2>&1 || fail "(a) guard did not succeed after retry: $(cat "$TMP/a.log")"
[ -s "$OUT" ] || fail "(a) output PNG missing"
[ "$(cat "$STATE")" = "2" ] || fail "(a) expected 2 attempts, got $(cat "$STATE")"
grep -q "ok on attempt 2/3" "$TMP/a.log" || fail "(a) success line missing: $(cat "$TMP/a.log")"
grep -q "exit 139" "$TMP/a.log" || fail "(a) first failure not reported with exit 139: $(cat "$TMP/a.log")"
echo "   ok: retried after exit 139 and accepted attempt 2"

# (b) Always crashes -> non-zero exit after CAPTURE_SHOT_ATTEMPTS tries.
echo "== (b) permanent failure respects attempt cap"
cat > "$TMP/crash.sh" <<'EOF'
#!/usr/bin/env bash
out="$1"
state="$2"
count=0
[ -f "$state" ] && count="$(cat "$state")"
count=$((count + 1))
printf '%s' "$count" > "$state"
rm -f "$out"
kill -SEGV $$
EOF
chmod +x "$TMP/crash.sh"
STATE="$TMP/b.count"
OUT="$TMP/b.png"
set +e
CAPTURE_SHOT_ATTEMPTS=3 CAPTURE_SHOT_RETRY_DELAY=0 \
  bash "$GUARD" "$OUT" "$TMP/crash.sh" "$OUT" "$STATE" \
  > "$TMP/b.log" 2>&1
CODE=$?
set -e
[ "$CODE" -ne 0 ] || fail "(b) guard returned 0 on permanent failure"
[ "$CODE" -eq 139 ] || fail "(b) expected exit code 139, got $CODE"
[ "$(cat "$STATE")" = "3" ] || fail "(b) expected 3 attempts, got $(cat "$STATE")"
grep -q "giving up" "$TMP/b.log" || fail "(b) giving-up line missing: $(cat "$TMP/b.log")"
echo "   ok: failed with exit $CODE after 3 attempts"

# (c) Command exits 0 but writes an empty or invalid file -> rejected and retried/failed.
echo "== (c) reject empty and invalid PNG output"
cat > "$TMP/bad.sh" <<'EOF'
#!/usr/bin/env bash
out="$1"
state="$2"
mode="$3"
count=0
[ -f "$state" ] && count="$(cat "$state")"
count=$((count + 1))
printf '%s' "$count" > "$state"
if [ "$mode" = "empty" ]; then
  : > "$out"
else
  printf 'not a png' > "$out"
fi
exit 0
EOF
chmod +x "$TMP/bad.sh"
for mode in empty invalid; do
  STATE="$TMP/c-$mode.count"
  OUT="$TMP/c-$mode.png"
  set +e
  CAPTURE_SHOT_ATTEMPTS=3 CAPTURE_SHOT_RETRY_DELAY=0 \
    bash "$GUARD" "$OUT" "$TMP/bad.sh" "$OUT" "$STATE" "$mode" \
    > "$TMP/c-$mode.log" 2>&1
  CODE=$?
  set -e
  [ "$CODE" -ne 0 ] || fail "(c/$mode) guard accepted a $mode file"
  [ "$(cat "$STATE")" = "3" ] || fail "(c/$mode) expected 3 attempts, got $(cat "$STATE")"
  grep -q "attempt 3/3 failed" "$TMP/c-$mode.log" || fail "(c/$mode) retry lines missing: $(cat "$TMP/c-$mode.log")"
  if [ "$mode" = "empty" ]; then
    grep -q "missing or empty" "$TMP/c-$mode.log" || fail "(c/empty) reason missing: $(cat "$TMP/c-$mode.log")"
  else
    grep -q "not a valid PNG" "$TMP/c-$mode.log" || fail "(c/invalid) reason missing: $(cat "$TMP/c-$mode.log")"
  fi
  echo "   ok: $mode output rejected after 3 attempts (exit $CODE)"
done

# (d) Valid PNG on first attempt -> exactly one invocation, no retry.
echo "== (d) valid PNG succeeds on first attempt"
cat > "$TMP/ok.sh" <<'EOF'
#!/usr/bin/env bash
out="$1"
state="$2"
count=0
[ -f "$state" ] && count="$(cat "$state")"
printf '%s' "$((count + 1))" > "$state"
cp "$3" "$out"
EOF
chmod +x "$TMP/ok.sh"
STATE="$TMP/d.count"
OUT="$TMP/d.png"
CAPTURE_SHOT_ATTEMPTS=3 CAPTURE_SHOT_RETRY_DELAY=5 \
  bash "$GUARD" "$OUT" "$TMP/ok.sh" "$OUT" "$STATE" "$VALID_PNG" \
  > "$TMP/d.log" 2>&1 || fail "(d) guard failed on first-try success: $(cat "$TMP/d.log")"
[ "$(cat "$STATE")" = "1" ] || fail "(d) expected 1 attempt, got $(cat "$STATE")"
grep -q "ok on attempt 1/3" "$TMP/d.log" || fail "(d) success line missing: $(cat "$TMP/d.log")"
echo "   ok: accepted on attempt 1 with no retry"

echo "PASS: capture-shot guard tests (retry, cap, invalid output, first-try success)"
