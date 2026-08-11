#!/usr/bin/env bash
SERVICE_ID="c2888b66-c85e-4ede-add0-1b43d4bda204"
API_KEY="rqb_6244e7cd95e6eb3ed132091732384b9ad44a8f5aec89c78093baa9110dbc34d9"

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
