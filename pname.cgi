#!/bin/sh
# pname.cgi —— 人物命名读写（lighttpd mod_cgi）
# 存储：/mnt/nas/apps/photo/person_names.jsonl，每行 {"id":<数字>,"name":"<名字>"}
F="${PNAME_JSONL:-/mnt/nas/apps/photo/person_names.jsonl}"
[ -f "$F" ] || : > "$F" 2>/dev/null
if [ "$REQUEST_METHOD" = "POST" ]; then
  BODY=$(head -c "${CONTENT_LENGTH:-0}")
  ID=$(printf "%s\n" "$BODY" | sed -n 's/^{"id":\([0-9][0-9]*\),.*/\1/p')
  case "$ID" in
    ''|*[!0-9]*) : ;;
    *)
      TMP=$(mktemp "$F.XXXXXX" 2>/dev/null)
      if [ -n "$TMP" ]; then
        trap 'rm -f "$TMP"' EXIT
        grep -v "^{\"id\":${ID}," "$F" > "$TMP" 2>/dev/null
        if [ $? -le 1 ]; then
          printf "%s\n" "$BODY" >> "$TMP"
          mv "$TMP" "$F"
          chmod 644 "$F"
        fi
      fi
      ;;
  esac
fi
echo "Content-Type: application/json"
echo ""
cat "$F" 2>/dev/null