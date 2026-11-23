#!/usr/bin/env bash
# notarize.sh — Submit one file to Apple's notary service and fail unless
# the result is "Accepted".
#
# Usage:
#   bash installer/macos/notarize.sh <file.zip|file.dmg> <notarytool auth args...>
#
# Examples:
#   notarize.sh app.zip --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD"
#   notarize.sh app.zip --keychain-profile nexus-notary
#
# Do not trust the exit code of `notarytool submit --wait` alone to mean
# "Accepted". The status is read from the JSON output and checked here.
# On failure the notary log is printed to help find the rejected binary.

set -euo pipefail

FILE="${1:?Usage: $0 <file> <notarytool auth args...>}"
shift

OUT="$(xcrun notarytool submit "${FILE}" "$@" --wait --output-format json)" || {
  echo "::error::notarytool submit failed for ${FILE}"
  echo "${OUT:-}"
  exit 1
}
STATUS="$(printf '%s' "${OUT}" | /usr/bin/plutil -extract status raw -o - - 2>/dev/null || true)"
ID="$(printf '%s' "${OUT}" | /usr/bin/plutil -extract id raw -o - - 2>/dev/null || true)"
echo "notarytool: ${FILE} id=${ID} status=${STATUS}"
if [[ "${STATUS}" == "Accepted" && -n "${ID}" ]]; then
  LOG="$(xcrun notarytool log "${ID}" "$@" 2>/dev/null || true)"
  WARN="$(printf '%s' "${LOG}" | python3 -c 'import json,sys
try: print(len(json.load(sys.stdin).get("issues") or []))
except Exception: print("unknown")' 2>/dev/null || echo unknown)"
  echo "notarytool: ${FILE} notary log warnings count=${WARN}"
fi
if [[ "${STATUS}" != "Accepted" ]]; then
  echo "::error::Notarization of ${FILE} ended with status '${STATUS}'"
  if [[ -n "${ID}" ]]; then
    xcrun notarytool log "${ID}" "$@" || true
  fi
  exit 1
fi
