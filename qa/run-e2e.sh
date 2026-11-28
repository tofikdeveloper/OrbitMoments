#!/usr/bin/env bash
# Runs the E2E suite against a fresh QA instance. Needs the ffplay test window (see qa/README.md).
set -u
cd "$(dirname "$0")/.."
EXE="${1:-target/debug/OrbitMoments.exe}"
S="${QA_ROOT:-$PWD/work/qa-run}"
taskkill //IM OrbitMoments.exe //F >/dev/null 2>&1; sleep 1
rm -rf "$S"; mkdir -p "$S/data" "$S/clips"
cat > "$S/data/settings.json" <<JSON
{"bufferSeconds":15,"target":{"kind":"window","exe":"ffplay.exe"},"saveFolder":"$(cygpath -m "$S/clips")","storageLimitGb":5,"sound":false,"resolution":0}
JSON
export ORBIT_MOMENTS_QA_WINDOW_ONLY=1 ORBIT_MOMENTS_DATA="$(cygpath -w "$S/data")" ORBIT_MOMENTS_CDP=9471 ORBIT_MOMENTS_INSTANCE=OrbitMomentsQA ORBIT_MOMENTS_RUN_NAME=OrbitMomentsQA
"$EXE" & APP=$!
sleep 3
QA_EXE="$(cygpath -w "$EXE")" QA_DATA="$ORBIT_MOMENTS_DATA" QA_CLIPS="$(cygpath -w "$S/clips")" QA_OUT="$(cygpath -w "$PWD/work/qa")" \
  NODE_PATH="${NODE_PATH:-../orbit-rust/node_modules}" node qa/e2e.cjs
CODE=$?
powershell -NoProfile -ExecutionPolicy Bypass -File qa/win.ps1 command 104 >/dev/null
sleep 2
exit $CODE
