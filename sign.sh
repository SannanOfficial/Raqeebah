#!/usr/bin/env bash
SERVICE_ID="c4789667-c0e1-4a4f-b5e5-b6e90b5abbec"
API_KEY="rqb_f4ed78536c353556b83db3439bb844c19d1f43446444ace69fae46b2ed0e8c6c"

BODY="$1"
PATH_SUFFIX="${2:-/events}"
TS=$(date +%s)

KEY_HASH=$(printf '%s' "$API_KEY" | sha256sum | cut -d' ' -f1)
SIG=$(printf '%s%s' "$TS" "$BODY" | openssl dgst -sha256 -hmac "$KEY_HASH" -hex | sed 's/^.* //')

curl -s -X POST "http://localhost:3000$PATH_SUFFIX" \
  -H "X-Service-Id: $SERVICE_ID" \
  -H "X-Timestamp: $TS" \
  -H "X-Signature: $SIG" \
  -H 'Content-Type: application/json' \
  -d "$BODY"
echo
