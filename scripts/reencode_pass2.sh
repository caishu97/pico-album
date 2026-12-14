#!/bin/sh
# 二次重编码 STILL_BIG：720p + fps24（杀高帧率）+ CRF30
# ≤17MB 直接替换；仍超的留给代理片段方案
set -u
cd "$(dirname "$0")/.." || exit 1
xargs -P 6 -n 1 sh -c '
  k="$1"; f="site/media/$k.mp4"; out="/tmp/re2_$k.mp4"
  ffmpeg -y -v error -i "$f" -vf "scale=min(1280\,iw):-2,fps=24" \
    -c:v libx264 -preset veryfast -crf 30 -c:a aac -b:a 96k \
    -movflags +faststart "$out" 2>/dev/null
  ns=$(stat -f "%z" "$out" 2>/dev/null || echo 0)
  if [ "$ns" -gt 0 ] && [ "$ns" -lt 17000000 ]; then
    mv "$out" "$f"; echo "OK $k ${ns}B"
  else
    rm -f "$out"; echo "BIG $k ${ns}B"
  fi
' _ < /tmp/stillbig_keys.txt
echo PASS2_DONE
