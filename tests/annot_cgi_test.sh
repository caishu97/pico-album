#!/bin/sh
# annot_cgi_test.sh — annot.cgi 的 ts 注入 / 覆盖 / +1 保留 / 攻击面防护
# key 必须是 16 位十六进制（与真实照片 key 同形）
set -u
cd "$(dirname "$0")/.." || exit 1
TMP=$(mktemp); export ANN_JSONL="$TMP"
pass=0; fail=0
ok(){ echo "ok - $1"; pass=$((pass+1)); }
bad(){ echo "FAIL - $1"; fail=$((fail+1)); }
post(){ L=$(printf '%s' "$1" | wc -c | tr -d ' '); printf '%s' "$1" | CONTENT_LENGTH=$L REQUEST_METHOD=POST ANN_JSONL="$TMP" sh ./annot.cgi >/dev/null 2>&1; }
lines(){ wc -l < "$TMP" | tr -d ' '; }
KA=a111111111111111; KB=b222222222222222; KC=c333333333333333

# 正常：新标注注入 ts + user + note
post "{\"key\":\"$KA\",\"user\":\"alice\",\"note\":\"hello\",\"tags\":[\"x\"]}"
grep -q '"ts":"' "$TMP" && ok "new gets ts" || bad "new gets ts"
grep -q '"user":"alice"' "$TMP" && ok "user stored" || bad "user stored"

# 覆盖：同 key 只留一行、作者更新
post "{\"key\":\"$KA\",\"user\":\"bob\",\"note\":\"y\",\"tags\":[]}"
[ "$(lines)" -eq 1 ] && ok "overwrite one line" || bad "overwrite one line ($(lines))"
grep -q '"user":"bob"' "$TMP" && ok "overwrite author" || bad "overwrite author"

# +1：带合法 ts 重提交 → ts 保留 + plus1 写入 + 作者不变
TS1=$(sed -n 's/.*"ts":"\([^"]*\)".*/\1/p' "$TMP")
post "{\"key\":\"$KA\",\"ts\":\"$TS1\",\"user\":\"bob\",\"note\":\"y\",\"tags\":[],\"plus1\":[\"carol\"]}"
TS2=$(sed -n 's/.*"ts":"\([^"]*\)".*/\1/p' "$TMP")
[ "$TS1" = "$TS2" ] && ok "ts preserved on +1" || bad "ts preserved on +1"
grep -q '"plus1":\["carol"\]' "$TMP" && ok "plus1 updated" || bad "plus1 updated"

# 中文 + 引号 note 正确落盘（合法 JSON 可被 node 解析）
post "{\"key\":\"$KB\",\"user\":\"测试用户\",\"note\":\"他说\\\"你好\\\"第二行\",\"tags\":[\"测试\"]}"
node -e 'const l=require("fs").readFileSync(process.argv[1],"utf8").split("\n").filter(Boolean).map(JSON.parse);const o=l.find(x=>x.key===process.argv[2]);if(!o||o.note!=="他说\"你好\"第二行"||o.user!=="测试用户")process.exit(1)' "$TMP" "$KB" && ok "中文/引号 note 合法" || bad "中文/引号 note 合法"

# 攻击：key=".*" 不能清库
before=$(lines)
post '{"key":".*","user":"x","note":"wipe","tags":[]}'
[ "$(lines)" -eq "$before" ] && ok "key=.* rejected" || bad "key=.* rejected ($(lines) vs $before)"

# 攻击：key 含 & 或 / 不能破坏
post '{"key":"a&b","user":"x","note":"x","tags":[]}'
post '{"key":"a/b","user":"x","note":"x","tags":[]}'
[ "$(lines)" -eq "$before" ] && ok "key with &/ rejected" || bad "key with &/ rejected ($(lines))"
node -e 'require("fs").readFileSync(process.argv[1],"utf8").split("\n").filter(Boolean).map(JSON.parse)' "$TMP" && ok "file still valid JSON" || bad "file still valid JSON"

# 攻击：非法 ts 被拒（不落盘 XSS 载荷）
before=$(lines)
post "{\"key\":\"$KA\",\"ts\":\"<img src=x onerror=alert(1)>\",\"user\":\"x\",\"note\":\"x\",\"tags\":[]}"
[ "$(lines)" -eq "$before" ] && ok "invalid ts rejected" || bad "invalid ts rejected"
grep -q 'onerror' "$TMP" && bad "no XSS payload stored" || ok "no XSS payload stored"

# 无 key 忽略
before=$(lines)
post '{"note":"nokey"}'
[ "$(lines)" -eq "$before" ] && ok "nokey ignored" || bad "nokey ignored"

# 旧标注（无 ts）点 +1（客户端此时不发 ts）→ 注入新 ts、合法
post "{\"key\":\"$KC\",\"user\":\"甲\",\"note\":\"旧\",\"tags\":[]}"
post "{\"key\":\"$KC\",\"user\":\"甲\",\"note\":\"旧\",\"tags\":[],\"plus1\":[\"乙\"]}"
node -e 'const l=require("fs").readFileSync(process.argv[1],"utf8").split("\n").filter(Boolean).map(JSON.parse);const o=l.find(x=>x.key===process.argv[2]);if(!o||!o.ts||!o.plus1||o.plus1.indexOf("乙")<0)process.exit(1)' "$TMP" "$KC" && ok "legacy +1 gives ts" || bad "legacy +1 gives ts"

rm -f "$TMP"
echo "--- pass=$pass fail=$fail ---"
[ "$fail" -eq 0 ]
