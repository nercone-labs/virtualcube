#!/bin/sh
# Adds the window (bin/virtualcube) to the Linux archives of release TAG, from the
# gui-ARCH artifacts in ARTIFACTS, and attaches them again in place of the originals.
#   add-gui-to-archives.sh TAG ARTIFACTS
set -eu
tag=$1
artifacts=$(cd "$2" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
gh release download "$tag" --pattern '*-linux.tar.*' --dir orig
for archive in orig/*; do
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
    # The shared workflow's archives lose the executable bit; put it back for everything.
    chmod 755 "$root"/bin/* "$root"/libexec/* 2>/dev/null || true
    case $name in
        *.tar.gz) tar -C unpacked -czf "$name" . ;;
        *.tar.xz) tar -C unpacked -cJf "$name" . ;;
    esac
    gh release upload "$tag" "$name" --clobber
    echo "added the window to $name"
done
