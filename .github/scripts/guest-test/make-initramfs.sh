#!/usr/bin/env bash
# Builds an initramfs for the guest test: a static init, cube-agent (musl), and the host
# kernel's uio modules. Usage: make-initramfs.sh OUTPUT [KERNEL_RELEASE]
set -euo pipefail
out=$(realpath -m "$1")
release=${2:-$(uname -r)}
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
target=x86_64-unknown-linux-musl
cargo build --release --target "$target" --manifest-path "$here/Cargo.toml"
cargo build --release --target "$target" --manifest-path "$repo/Cargo.toml" -p cube-agent
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir -p "$root/etc" "$root/dev"
cp "$here/target/$target/release/guest-init" "$root/init"
cp "$repo/target/$target/release/cube-agent" "$root/cube-agent"
for m in uio uio_pci_generic; do
    cp "/lib/modules/$release/kernel/drivers/uio/$m.ko"* "$root/$m.ko.xz"
done
(cd "$root" && find . | cpio -o -H newc --quiet) > "$out"
echo "$out"
