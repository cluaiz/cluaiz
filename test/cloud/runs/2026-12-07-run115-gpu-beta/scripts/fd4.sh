#!/usr/bin/env bash
# Run 115: is the open eventfd per request tied to the HTTP client? 50 curl requests per variant (default,
# "Connection: close", the Python urllib User-Agent, both), one at a time; the Engine's eventfd count after each.
# Usage: fd4.sh <model id> <engine pid>
M=$1; P=$2
ev() { ls -l /proc/$P/fd | grep -c eventfd; }
body="{\"model\":\"$M\",\"max_tokens\":8,\"think_mode\":\"off\",\"messages\":[{\"role\":\"user\",\"content\":\"Say a word.\"}]}"
echo "start eventfd=$(ev)"
for v in default close ua both; do
  for i in $(seq 50); do
    case $v in
      default) curl -s -o /dev/null http://127.0.0.1:8011/v1/chat/completions -H 'Content-Type: application/json' -d "$body" ;;
      close) curl -s -o /dev/null http://127.0.0.1:8011/v1/chat/completions -H 'Content-Type: application/json' -H 'Connection: close' -d "$body" ;;
      ua) curl -s -o /dev/null http://127.0.0.1:8011/v1/chat/completions -H 'Content-Type: application/json' -A 'Python-urllib/3.12' -d "$body" ;;
      both) curl -s -o /dev/null http://127.0.0.1:8011/v1/chat/completions -H 'Content-Type: application/json' -H 'Connection: close' -A 'Python-urllib/3.12' -d "$body" ;;
    esac
  done
  echo "$v x50 eventfd=$(ev)"
done
