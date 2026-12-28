#!/bin/bash
# Time each file, best of 3: time.sh BIN DIR
for file in "$2"/[48]k*; do
  [[ $file == *.clean ]] && continue
  best=$(for _ in 1 2 3; do /usr/bin/time -f '%e %M' "$1" "$file" "$file.clean" 2>&1; done | sort -n | head -1)
  read -r seconds kb <<<"$best"
  printf '%-22s in=%6.1fMB out=%6.1fMB %5ss %4dMB\n' "${file##*/}" "$(stat -c %s "$file" | awk '{print $1/1e6}')" "$(stat -c %s "$file.clean" | awk '{print $1/1e6}')" "$seconds" $((kb / 1024))
done
