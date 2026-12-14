#!/bin/sh
# 重编码失败视频：>19MB 的转成 720p/<18.5MB 网页版（服务端请求体限制 ~32MB，base64 后不能超）
# 并行 6 路；CRF28 还超就 CRF32 再压
set -u
cd "$(dirname "$0")/.." || exit 1
RECODE=/tmp/vid_reencode.txt
echo "需重编码: $(wc -l < "$RECODE" | tr -d ' ') 个"

xargs -P 6 -n 1 sh -c '
  k="$1"; f="site/media/$k.mp4"; out="/tmp/re_$k.mp4"
  ffmpeg -y -v error -i "$f" -vf "scale=min(1280\,iw):-2" \
    -c:v libx264 -preset veryfast -crf 28 -c:a aac -b:a 96k \
    -movflags +faststart "$out" 2>/dev/null
  ns=$(stat -f "%z" "$out" 2>/dev/null || echo 0)
  if [ "$ns" -gt 18500000 ]; then
    ffmpeg -y -v error -i "$f" -vf "scale=min(1280\,iw):-2" \
      -c:v libx264 -preset veryfast -crf 32 -c:a aac -b:a 64k \
      -movflags +faststart "$out" 2>/dev/null
    ns=$(stat -f "%z" "$out" 2>/dev/null || echo 0)
  fi
  if [ "$ns" -gt 0 ] && [ "$ns" -lt 19000000 ]; then
    mv "$out" "$f"; echo "OK $k ${ns}B"
  else
    rm -f "$out"; echo "STILL_BIG $k ${ns}B"
  fi
' _ < "$RECODE"
echo "RECODE_DONE"
