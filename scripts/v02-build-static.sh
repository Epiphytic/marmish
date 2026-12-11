#!/usr/bin/env bash
# Build and package the native musl release on a matching Linux runner.
set -euo pipefail
umask 077
export LC_ALL=C

if [[ $# != 3 ]]; then
    echo 'usage: v02-build-static.sh WORK_DIR OUTPUT_DIR EXISTING_LICENSES' >&2
    exit 64
fi
work=$1
output=$2
licenses=$3
zig_version=0.15.2
case "$(uname -s)/$(uname -m)" in
    Linux/x86_64)
        arch=x86_64
        elf_machine='Advanced Micro Devices X86-64'
        archive_size=53733924
        archive_sha=02aa270f183da276e5b5920b1dac44a63f1a49e55050ebde3aecc9eb82f93239
        ;;
    Linux/aarch64)
        arch=aarch64
        elf_machine=AArch64
        archive_size=49471996
        archive_sha=958ed7d1e00d0ea76590d27666efbf7a932281b3d7ba0c6b01b0ff26498f667f
        ;;
    *) echo 'unsupported native static build architecture' >&2; exit 64 ;;
esac
target=$arch-unknown-linux-musl
target_env=${target//-/_}
rust_target_env=${target_env^^}
test "${MARMISH_BUILD_COMMIT:-}" = "$(git rev-parse HEAD)"
test "$(id -u)" -ne 0
mkdir "$work"
work=$(realpath "$work")
archive="zig-$arch-linux-$zig_version.tar.xz"
curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
    --connect-timeout 20 --max-time 300 --retry 2 --max-filesize "$archive_size" \
    "https://ziglang.org/download/$zig_version/$archive" -o "$work/$archive"
test "$(wc -c < "$work/$archive")" -eq "$archive_size"
printf '%s  %s\n' "$archive_sha" "$work/$archive" | sha256sum --check --status
mkdir "$work/zig" "$work/input" "$work/zig-global" "$work/zig-local"
tar -xJf "$work/$archive" -C "$work/zig" --strip-components=1 --no-same-owner
test "$("$work/zig/zig" version)" = "$zig_version"
export ZIG_GLOBAL_CACHE_DIR="$work/zig-global" ZIG_LOCAL_CACHE_DIR="$work/zig-local"
export MARMISH_STATIC_ZIG="$work/zig/zig" MARMISH_STATIC_RUST_TARGET="$target"
export MARMISH_STATIC_ZIG_TARGET="$arch-linux-musl"

cat > "$work/zig-cc" <<'EOF'
#!/usr/bin/env bash
set -eu
args=()
for arg; do
    case "$arg" in
        --target="$MARMISH_STATIC_RUST_TARGET") ;;
        --target|--target=*|-target|-target=*)
            echo 'conflicting static C target' >&2
            exit 64
            ;;
        *) args+=("$arg") ;;
    esac
done
exec "$MARMISH_STATIC_ZIG" cc -target "$MARMISH_STATIC_ZIG_TARGET" "${args[@]}" -fno-sanitize=all
EOF
cat > "$work/zig-ar" <<'EOF'
#!/bin/sh
exec "$MARMISH_STATIC_ZIG" ar "$@"
EOF
chmod 0700 "$work/zig-cc" "$work/zig-ar"

rustup target add "$target"
rustc -vV
/usr/bin/cc --version
printf 'Static C compilation: Zig %s (%s); final link: system cc and Rust self-contained musl CRT.\n' \
    "$zig_version" "$MARMISH_STATIC_ZIG_TARGET"
printf 'Rust and Zig toolchain musl sources: 1.2.5 base; Rust supplies the linked CRT.\n'
env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
    "CC_$target_env=$work/zig-cc" "AR_$target_env=$work/zig-ar" \
    "CARGO_TARGET_${rust_target_env}_LINKER=/usr/bin/cc" \
    "CARGO_TARGET_${rust_target_env}_RUSTFLAGS=-C target-feature=+crt-static -C link-self-contained=yes" \
    sh scripts/v02-ci-timed.sh static-product-release cargo build --locked --release \
        --target "$target" --target-dir "$work/target" --jobs 4 -p marmish-native --bins
compiled="$work/target/$target/release"
for name in marmish marmishd marmish-worker; do
    file="$work/input/$name"
    strip --strip-unneeded -o "$file" "$compiled/$name"
    readelf -hW "$file" > "$work/elf-header"
    readelf -lW "$file" > "$work/elf-program"
    readelf -dW "$file" > "$work/elf-dynamic"
    grep -Eq "^  Class:[[:space:]]+ELF64$" "$work/elf-header"
    grep -Eq "^  Machine:[[:space:]]+$elf_machine$" "$work/elf-header"
    if grep -Eq '^[[:space:]]+INTERP[[:space:]]' "$work/elf-program" ||
       grep -Fq '(NEEDED)' "$work/elf-dynamic"; then
        echo "unexpected dynamic dependence: $name" >&2
        exit 1
    fi
    printf 'Static %s bytes: %s\n' "$name" "$(wc -c < "$file")"
done

# The Zig 0.15.2 source notice is identical to the musl 1.2.5 upstream
# notice for the runtime bundled by Rust 1.97.1.
musl_notice="$work/zig/lib/libc/musl/COPYRIGHT"
if [[ ! -f "$musl_notice" ]]; then
    musl_notice="$work/musl-COPYRIGHT"
    curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
        --connect-timeout 20 --max-time 60 --max-filesize 65536 \
        "https://raw.githubusercontent.com/ziglang/zig/$zig_version/lib/libc/musl/COPYRIGHT" \
        -o "$musl_notice"
fi
printf '%s  %s\n' f9bc4423732350eb0b3f7ed7e91d530298476f8fec0c6c427a1c04ade22655af \
    "$musl_notice" | sha256sum --check --status
rust_notices="$(rustc --print sysroot)/share/doc/rust/licenses"
{
    cat "$licenses"
    printf '\n\n==== musl libc (Rust 1.97.1 bundled CRT) ====\n\n'
    cat "$musl_notice"
    printf '\n\n==== LLVM compiler support and libunwind ====\n\n'
    cat "$rust_notices/Apache-2.0.txt" "$rust_notices/LLVM-exception.txt" "$rust_notices/NCSA.txt"
    printf '\n\n==== GCC CRT support ====\n\n'
    cat "$rust_notices/GPL-3.0-or-later.txt" "$rust_notices/GCC-exception-3.1.txt"
} > "$work/THIRD-PARTY-LICENSES"
"$compiled/marmish-release-tool" package --input-dir "$work/input" \
    --output-dir "$output" --licenses "$work/THIRD-PARTY-LICENSES" \
    --signing none --minimum libc=static
git diff --quiet HEAD --
