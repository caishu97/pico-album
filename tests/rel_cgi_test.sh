#!/bin/sh
# rel_cgi_test.sh — rel.cgi 读写/去重/删除/校验
set -u
cd "$(dirname "$0")/.." || exit 1
TMP=$(mktemp); export REL_JSONL="$TMP"
pass=0; fail=0
ok(){ echo "ok - $1"; pass=$((pass+1)); }
bad(){ echo "FAIL - $1"; fail=$((fail+1)); }
post(){ L=$(printf '%s' "$1" | wc -c | tr -d ' '); printf '%s' "$1" | CONTENT_LENGTH=$L REQUEST_METHOD=POST REL_JSONL="$TMP" sh ./rel.cgi >/dev/null 2>&1; }
lines(){ wc -l < "$TMP" | tr -d ' '; }

post '{"a":1,"b":3,"rel":"父女"}'
[ "$(lines)" -eq 1 ] && ok "insert" || bad "insert"
post '{"a":1,"b":3,"rel":"父女"}'
[ "$(lines)" -eq 1 ] && ok "dedupe same pair" || bad "dedupe same pair"
post '{"a":1,"b":3,"rel":"朋友"}'
grep -q '"rel":"朋友"' "$TMP" && [ "$(lines)" -eq 1 ] && ok "overwrite" || bad "overwrite"
post '{"a":1,"b":2,"rel":"母女"}'
[ "$(lines)" -eq 2 ] && ok "second pair" || bad "second pair"
post '{"a":1,"b":3,"rel":""}'
grep -q '"a":1,"b":3' "$TMP" && bad "delete" || ok "delete"
[ "$(lines)" -eq 1 ] && ok "delete leaves one line" || bad "delete leaves one line ($(lines))"
post '{"a":3,"b":1,"rel":"x"}'
[ "$(lines)" -eq 1 ] && ok "a>=b rejected" || bad "a>=b rejected"
post '{"a":1,"b":"x","rel":"x"}'
[ "$(lines)" -eq 1 ] && ok "non-numeric rejected" || bad "non-numeric rejected"
post '{"a":1,"b":4,"rel":"他说\"你好\""}'
node -e 'const l=require("fs").readFileSync(process.argv[1],"utf8").split("\n").filter(Boolean).map(JSON.parse);const o=l.find(x=>x.a===1&&x.b===4);if(!o||o.rel!=="他说\"你好\"")process.exit(1)' "$TMP" && ok "quotes JSON valid" || bad "quotes JSON valid"
post '{"a":1,"b":5,"rel":"x"}'$'\n{"a":9,"b":8,"rel":"y"}'
[ "$(lines)" -eq 2 ] && ok "newline injection rejected" || bad "newline injection rejected ($(lines))"
GET=$(REQUEST_METHOD=GET REL_JSONL="$TMP" sh ./rel.cgi)
printf "%s" "$GET" | grep -q 'Content-Type: application/json' && ok "GET content-type" || bad "GET content-type"
printf "%s" "$GET" | grep -q '"b":4' && ok "GET returns data" || bad "GET returns data"
rm -f "$TMP"
echo "--- pass=$pass fail=$fail ---"
[ "$fail" -eq 0 ]
