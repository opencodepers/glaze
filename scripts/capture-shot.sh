#!/usr/bin/env bash
# Guarded screenshot capture for CI editor steps.
#
# Usage: scripts/capture-shot.sh <output.png> <command> [args...]
#
# The glaze-app screenshot path under Xvfb with Mesa llvmpipe (software
# Vulkan) can crash with SIGSEGV (exit 139) during startup or teardown,
# intermittently. This guard runs the command, removes stale output before
# each try, and accepts a screenshot only when the command exits 0 and the
# file exists, is non-empty and starts with the PNG signature. Failed tries
# are retried up to CAPTURE_SHOT_ATTEMPTS (default 3) with a delay of
# CAPTURE_SHOT_RETRY_DELAY seconds (default 1) between tries.
#
# It only wraps the command, so callers keep their own xvfb-run wrapper, for
# example:
#   xvfb-run -a -s "-screen 0 1280x800x24" \
#     scripts/capture-shot.sh ci-out/editor/x.png \
#     ./target/debug/glaze-app --preset brick_wall --view open \
#       --size 1280x800 --screenshot ci-out/editor/x.png
set -euo pipefail

if [ "$#" -lt 2 ]; then
  echo "usage: $0 <output.png> <command> [args...]" >&2
  exit 2
fi

OUT="$1"
shift
ATTEMPTS="${CAPTURE_SHOT_ATTEMPTS:-3}"
DELAY="${CAPTURE_SHOT_RETRY_DELAY:-1}"

case "$ATTEMPTS" in
  ''|*[!0-9]*) echo "capture-shot: CAPTURE_SHOT_ATTEMPTS must be a positive integer, got '$ATTEMPTS'" >&2; exit 2 ;;
esac
if [ "$ATTEMPTS" -lt 1 ]; then
  echo "capture-shot: CAPTURE_SHOT_ATTEMPTS must be at least 1, got '$ATTEMPTS'" >&2
  exit 2
fi

png_signature_ok() {
  local file="$1"
  [ -s "$file" ] || return 1
  local sig
  sig="$(od -An -tx1 -N8 "$file" 2>/dev/null | tr -d ' \n')"
  [ "$sig" = "89504e470d0a1a0a" ]
}

last_reason=""
last_code=1
attempt=1
while [ "$attempt" -le "$ATTEMPTS" ]; do
  rm -f "$OUT"
  mkdir -p "$(dirname "$OUT")"
  set +e
  "$@"
  code=$?
  set -e
  last_code=$code
  if [ "$code" -eq 0 ]; then
    if png_signature_ok "$OUT"; then
      echo "capture-shot: $OUT ok on attempt $attempt/$ATTEMPTS"
      exit 0
    fi
    if [ -s "$OUT" ]; then
      last_reason="output '$OUT' is not a valid PNG (bad signature)"
    else
      last_reason="output '$OUT' is missing or empty"
    fi
  else
    if [ "$code" -eq 139 ] || [ "$code" -eq 134 ] || [ "$code" -eq 135 ]; then
      last_reason="command died from a signal (exit $code)"
    else
      last_reason="command exited with code $code"
    fi
  fi
  echo "capture-shot: attempt $attempt/$ATTEMPTS failed for $OUT (exit $code); $last_reason" >&2
  if [ "$attempt" -lt "$ATTEMPTS" ]; then
    sleep "$DELAY"
  fi
  attempt=$((attempt + 1))
done

echo "capture-shot: giving up on $OUT after $ATTEMPTS attempt(s): $last_reason" >&2
if [ "$last_code" -ne 0 ]; then
  exit "$last_code"
fi
exit 1
