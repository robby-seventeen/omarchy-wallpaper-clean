#!/bin/bash
# Fuzz every format in parallel, half of the time with small inputs and half with
# large ones: fuzz/run.sh SEED_DIR LOG_DIR [SECONDS]
set -u
cd "$(dirname "$0")" || exit 1
seeds=$1 logs=$2 seconds=${3:-1320}
formats=(Jpeg Png Gif Bmp WebP)
for format in "${formats[@]}"; do
  mkdir -p "corpus/$format" "artifacts/$format"
  cp "$seeds"/valid/"${format,,}"-* "$seeds"/invalid/*"-${format,,}-"* "corpus/$format/" 2>/dev/null
done
# Fuzz builds decode at most 4 MB of pixels, so a single allocation of 100 MB
# means that a size from the file was used before it was checked.
# The second half also turns off the control that keeps inputs short for longer.
for limits in "65536 100" "1048576 0"; do
  read -r size control <<<"$limits"
  for format in "${formats[@]}"; do
    FUZZ_FORMAT=$format target/x86_64-unknown-linux-gnu/release/clean "corpus/$format" -artifact_prefix="artifacts/$format/" \
      -max_total_time=$((seconds / 2)) -max_len="$size" -len_control="$control" -timeout=20 -malloc_limit_mb=100 -rss_limit_mb=1500 \
      -print_final_stats=1 >"$logs/fuzz-$format-$size.log" 2>&1 &
  done
  wait
done
for format in "${formats[@]}"; do
  echo "$format: $(cat "$logs/fuzz-$format-"*.log | grep -E 'Done|SUMMARY' | tr '\n' ' ') artifacts=$(find "artifacts/$format" -type f | wc -l)"
done
