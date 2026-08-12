#!/usr/bin/env bash
SERVICE_ID="f01b33a9-ba15-4826-8a65-5c622a7c1784"
API_KEY="rqb_ce7de876f3d2c68b13b2d5c13d6e475611ff07132082cf7e735682cc1ed810ce"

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
