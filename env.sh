# Source this to use the project-local Rust toolchain.
root=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
export RUSTUP_HOME=$root/.toolchain/rustup
export CARGO_HOME=$root/.toolchain/cargo
export PATH="$CARGO_HOME/bin:$PATH"
export TMPDIR=$root/work/tmp
mkdir -p "$TMPDIR"
unset root
