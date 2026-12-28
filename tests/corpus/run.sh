#!/bin/bash
# Clean every corpus file: run.sh BIN CORPUS_DIR OUT_DIR. Checks exit codes and leftovers.
set -uo pipefail
bin=$1 corpus=$2 out=$3
mkdir -p "$out/valid" "$out/real" "$out/invalid"
export bin out
for kind in valid real; do
  export kind
  find "$corpus/$kind" -type f -print0 | xargs -0 -P 6 -I{} bash -c '"$bin" "$1" "$out/$kind/${1##*/}.png" || echo "FAILED $? $1"' _ {}
done
for file in "$corpus"/invalid/*; do
  name=${file##*/}
  rm -f "$out/invalid/$name.png"
  "$bin" "$file" "$out/invalid/$name.png" 2>"$out/err"
  code=$?
  [[ $code == "${name%%-*}" && ! -e $out/invalid/$name.png && -s $out/err ]] || echo "WRONG code $code for $name: $(<"$out/err")"
done
find "$out" -name '*.tmp' -printf 'LEFTOVER %p\n'
echo "exit code check finished"
