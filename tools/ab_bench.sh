#!/bin/sh
# usage: tools/ab_bench.sh <level> <binA> <binB> [runs=10] [frames=300]
# Alternates A,B,A,B... (cancels slow drift from other GPU/CPU load), prints per-run avg_fps/p95 and the MEDIAN of each, plus load average.
set -eu
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; LVL="$1"; A="$2"; B="$3"; N="${4:-10}"; F="${5:-300}"
OUT="$(mktemp)"; trap 'rm -f "$OUT"' EXIT
i=0
while [ "$i" -lt "$N" ]; do
  i=$((i+1))
  for w in A B; do
    BIN=$A; [ "$w" = B ] && BIN=$B
    L=$(CHEESE_BIN="$BIN" "$ROOT/tools/bench.sh" "$LVL" --bench-frames "$F" | sed -n 's/.*avg_fps=\([0-9.]*\).*p95=\([0-9.]*\).*/\1 \2/p')
    [ -n "$L" ] || continue
    echo "$w $L" >> "$OUT"; echo "run $i $w: $L (fps p95ms)"
  done
done
for w in A B; do
  awk -v w="$w" '$1==w{f[++n]=$2;p[n]=$3} END{if(!n){print w": no data";exit}
    for(i=1;i<=n;i++)for(j=i+1;j<=n;j++){if(f[j]<f[i]){t=f[i];f[i]=f[j];f[j]=t} if(p[j]<p[i]){t=p[i];p[i]=p[j];p[j]=t}}
    m=int((n+1)/2); printf "%s: n=%d median_fps=%.1f (min %.1f max %.1f) median_p95=%.1f ms\n",w,n,f[m],f[1],f[n],p[m]}' "$OUT"
done
echo "load: $(cut -d' ' -f1-3 /proc/loadavg)  (A=$A B=$B)"
