#!/bin/sh
# Installs VirtualCUBE from a release archive. Run as root in the unpacked archive:
#   sudo sh install.sh [--prefix /usr/local]      install
#   sudo sh install.sh --uninstall [--prefix ...]  remove
set -eu
here=$(cd "$(dirname "$0")" && pwd)
prefix=/usr/local
action=install
while [ $# -gt 0 ]; do
    case $1 in
        --prefix) prefix=$2; shift ;;
        --uninstall) action=uninstall ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done
[ "$(id -u)" -eq 0 ] || { echo "run as root" >&2; exit 1; }

files="$prefix/bin/virtualcube $prefix/libexec/virtualcube/vcube-helper
 $prefix/share/applications/dev.nercone.VirtualCUBE.desktop
 $prefix/share/icons/hicolor/scalable/apps/dev.nercone.VirtualCUBE.svg
 /usr/share/polkit-1/actions/dev.nercone.virtualcube.policy
 $prefix/share/virtualcube/cube-guest-tools.iso"
if [ "$action" = uninstall ]; then
    rm -f $files
    rmdir "$prefix/libexec/virtualcube" "$prefix/share/virtualcube" 2>/dev/null || true
    echo "VirtualCUBE removed. Your machines are still in ~/.local/share/virtualcube."
    exit 0
fi

install -Dm755 "$here/bin/virtualcube" "$prefix/bin/virtualcube"
install -Dm755 "$here/libexec/vcube-helper" "$prefix/libexec/virtualcube/vcube-helper"
install -Dm644 "$here/share/dev.nercone.VirtualCUBE.desktop" "$prefix/share/applications/dev.nercone.VirtualCUBE.desktop"
install -Dm644 "$here/share/dev.nercone.VirtualCUBE.svg" "$prefix/share/icons/hicolor/scalable/apps/dev.nercone.VirtualCUBE.svg"
# polkit reads actions only from /usr/share; the policy names the helper's real path.
install -d /usr/share/polkit-1/actions
sed "s|/usr/libexec/virtualcube/vcube-helper|$prefix/libexec/virtualcube/vcube-helper|" \
    "$here/share/dev.nercone.virtualcube.policy" > /usr/share/polkit-1/actions/dev.nercone.virtualcube.policy
if [ -f "$here/cube-guest-tools.iso" ]; then
    install -Dm644 "$here/cube-guest-tools.iso" "$prefix/share/virtualcube/cube-guest-tools.iso"
else
    echo "note: cube-guest-tools.iso is not here; download it from the release into $prefix/share/virtualcube/"
fi

missing=""
for p in qemu-system-x86_64 qemu-img swtpm passt; do
    command -v "$p" >/dev/null || [ -x "/usr/sbin/$p" ] || [ -x "/usr/libexec/$p" ] || missing="$missing $p"
done
[ -z "$missing" ] || echo "also install:$missing (QEMU 10.1 or later, with OpenGL/virglrenderer for 3D)"
id -nG "${SUDO_USER:-root}" | grep -qw kvm || echo "note: add ${SUDO_USER:-your user} to the kvm group: usermod -aG kvm ${SUDO_USER:-USER}"
echo "VirtualCUBE installed in $prefix."
