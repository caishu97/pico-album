#!/bin/sh
# rel.cgi —— 人物关系标注读写（lighttpd mod_cgi）
# 存储：/mnt/nas/apps/photo/person_relations.jsonl
# 每行：{"a":1,"b":3,"rel":"父女"}（a<b；rel 为空=删除该对）
F="${REL_JSONL:-/mnt/nas/apps/photo/person_relations.jsonl}"
[ -f "$F" ] || : > "$F" 2>/dev/null
if [ "$REQUEST_METHOD" = "POST" ]; then
  BODY=$(head -c "${CONTENT_LENGTH:-0}")
  BODY=$(printf '%s' "$BODY" | tr -d '\n\r')
  if printf '%s\n' "$BODY" | grep -Eq '^\{"a":[0-9]{1,7},"b":[0-9]{1,7},"rel":"([^"\\]|\\.)*"\}$'; then
    A=$(printf '%s\n' "$BODY" | sed -n 's/^{"a":\([0-9][0-9]*\),"b":.*/\1/p')
    B=$(printf '%s\n' "$BODY" | sed -n 's/^{"a":[0-9][0-9]*,"b":\([0-9][0-9]*\),.*/\1/p')
    if [ -n "$A" ] && [ -n "$B" ] && [ "$A" -lt "$B" ]; then
      TMP=$(mktemp "$F.XXXXXX" 2>/dev/null)
      if [ -n "$TMP" ]; then
        trap 'rm -f "$TMP"' EXIT
        grep -vF "{\"a\":${A},\"b\":${B}," "$F" > "$TMP" 2>/dev/null
        if [ $? -le 1 ]; then
          case "$BODY" in
            *'"rel":""}'*) : ;;
            *) printf '%s\n' "$BODY" >> "$TMP" ;;
          esac
          mv "$TMP" "$F"
          chmod 644 "$F"
        fi
      fi
    fi
  fi
fi
echo "Content-Type: application/json"
echo ""
cat "$F" 2>/dev/null
