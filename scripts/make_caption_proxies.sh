#!/bin/sh
# 为 STILL_BIG 视频生成读图代理：前 6 分钟、480p、12fps（VLM 只采样帧，代理足够）
# 代理存 /tmp/proxy_<key>.mp4，不动原文件
set -u
cd "$(dirname "$0")/.." || exit 1
xargs -P 6 -n 1 sh -c '
  k="$1"; f="site/media/$k.mp4"; out="/tmp/proxy_$k.mp4"
  ffmpeg -y -v error -t 360 -i "$f" -vf "scale=min(854\,iw):-2,fps=12" \
    -c:v libx264 -preset veryfast -crf 30 -c:a aac -b:a 64k \
    -movflags +faststart "$out" 2>/dev/null
  ns=$(stat -f "%z" "$out" 2>/dev/null || echo 0)
  if [ "$ns" -gt 0 ] && [ "$ns" -lt 20000000 ]; then echo "PROXY_OK $k ${ns}B"; else rm -f "$out"; echo "PROXY_FAIL $k ${ns}B"; fi
' _ < /tmp/stillbig_keys.txt
echo PROXY_DONE
