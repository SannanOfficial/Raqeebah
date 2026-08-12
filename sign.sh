#!/usr/bin/env bash
SERVICE_ID="afb10fb7-63e1-4890-aa03-5326e1688841"
API_KEY="rqb_d4104c5b7ba41f76509e82b1afee4fde8d4777c3818e924596fe88c6f1e181f9"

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
