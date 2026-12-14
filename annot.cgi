#!/bin/sh
# annot.cgi —— 相册用户标注读写（lighttpd mod_cgi）
# 安全点：
#  - key 只接受 16 位十六进制，挡住 .*/&// 等注入（防清库/破坏 JSON）
#  - 带 ts 的重提交（+1）必须是合法 ISO 时间，否则拒绝（防 XSS 载荷落盘）
#  - 覆盖用 grep -F 精确匹配、检查退出码（读失败不覆盖）
#  - mktemp 同目录临时文件 + mv（同文件系统原子替换，防并发/半截读）
F="${ANN_JSONL:-/mnt/nas/apps/photo/annotations.jsonl}"
[ -f "$F" ] || : > "$F" 2>/dev/null
if [ "$REQUEST_METHOD" = "POST" ]; then
  BODY=$(head -c "${CONTENT_LENGTH:-0}")
  KEY=$(printf "%s\n" "$BODY" | sed -n 's/^{"key":"\([^"]*\)".*/\1/p')
  WRITE=0
  case "$KEY" in
    ''|*[!0-9a-fA-F]*) : ;;
    *)
      if [ "${#KEY}" -eq 16 ]; then
        if printf "%s\n" "$BODY" | grep -q '"ts":"'; then
          # 重提交（+1）：ts 必须合法 ISO，否则拒绝
          printf "%s\n" "$BODY" | grep -q '"ts":"[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9][+-][0-9][0-9][0-9][0-9]"' && WRITE=1
        else
          # 新标注：注入服务端时间戳
          TS=$(date +%Y-%m-%dT%H:%M:%S%z)
          BODY=$(printf "%s\n" "$BODY" | sed "1s/^{\"key\":\"[^\"]*\",/{\"key\":\"${KEY}\",\"ts\":\"${TS}\",/")
          WRITE=1
        fi
      fi
      ;;
  esac
  if [ "$WRITE" = 1 ]; then
    TMP=$(mktemp "$F.XXXXXX" 2>/dev/null)
    if [ -n "$TMP" ]; then
      trap 'rm -f "$TMP"' EXIT
      grep -vF "{\"key\":\"$KEY\"," "$F" > "$TMP" 2>/dev/null
      if [ $? -le 1 ]; then
        printf "%s\n" "$BODY" >> "$TMP"
        mv "$TMP" "$F"
        chmod 644 "$F"
      fi
    fi
  fi
fi
echo "Content-Type: application/json"
echo ""
cat "$F" 2>/dev/null