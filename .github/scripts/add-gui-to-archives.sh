#!/bin/sh
# Adds the window (bin/virtualcube) to the Linux archives of release TAG, from the
# gui-ARCH artifacts in ARTIFACTS, and the release's guest tools CD (cube-guest-tools.iso,
# which install.sh installs where the engine looks for it), and attaches them again in
# place of the originals, with SHA256SUMS brought up to date. GH_REPO names the repository (the work happens
# outside the checkout, where gh cannot tell).
#   add-gui-to-archives.sh TAG ARTIFACTS
set -eu
tag=$1
artifacts=$(cd "$2" && pwd)
: "${GH_REPO:=$(gh repo view --json nameWithOwner -q .nameWithOwner)}"
export GH_REPO
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
gh release download "$tag" --pattern '*-linux.tar.*' --pattern SHA256SUMS --dir orig
gh release download "$tag" --pattern cube-guest-tools.iso --dir tools
for archive in orig/*-linux.tar.*; do
    name=$(basename "$archive")
    case $name in
        *x86_64*) arch=x86_64 ;;
        *aarch64*) arch=aarch64 ;;
        *) echo "skipping $name: unknown architecture"; continue ;;
    esac
    gui="$artifacts/gui-$arch/virtualcube"
    [ -f "$gui" ] || { echo "no window built for $arch" >&2; exit 1; }
    rm -rf unpacked && mkdir unpacked
    tar -xf "$archive" -C unpacked
    # The archive holds one folder (or the files themselves); install.sh marks its root.
    root=$(dirname "$(find unpacked -name install.sh -print | head -n 1)")
    mkdir -p "$root/bin"
    install -m755 "$gui" "$root/bin/virtualcube"
    install -m644 tools/cube-guest-tools.iso "$root/cube-guest-tools.iso"
    # The shared workflow's archives lose the executable bit; put it back for everything.
    chmod 755 "$root"/bin/* "$root"/libexec/* 2>/dev/null || true
    # The entries keep the original order: the folder first.
    entries=$(tar -tf "$archive" | head -n 1 | cut -d/ -f1)
    case $name in
        *.tar.gz) tar -C unpacked --owner=0 --group=0 -czf "$name" "$entries" ;;
        *.tar.xz) tar -C unpacked --owner=0 --group=0 -cJf "$name" "$entries" ;;
    esac
    echo "added the window and the guest tools CD to $name"
done
# The checksums of the archives made again, the others as they were.
if [ -f orig/SHA256SUMS ]; then
    cp orig/SHA256SUMS SHA256SUMS
    for archive in *-linux.tar.*; do
        grep -v "  $archive\$" SHA256SUMS > sums.tmp || true
        sha256sum "$archive" >> sums.tmp
        mv sums.tmp SHA256SUMS
    done
    sort -k2 SHA256SUMS -o SHA256SUMS
fi
gh release upload "$tag" ./*-linux.tar.* $( [ -f SHA256SUMS ] && echo SHA256SUMS ) --clobber
