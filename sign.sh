#!/usr/bin/env bash
SERVICE_ID="2a417e54-e27f-4f97-beec-1ade8dcf1ed3"
API_KEY="rqb_13e453cf87c5f661d4fab0c1211666baf3c80a6f543572701bca09ff3c8a81bd"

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
