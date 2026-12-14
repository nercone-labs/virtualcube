#!/bin/sh
# Installs VirtualCUBE from a release archive. Run as root in the unpacked archive:
#   sudo sh install.sh [--prefix /usr/local]      install (again, to update)
#   sudo sh install.sh --uninstall [--prefix ...]  remove
# Packagers: DESTDIR=/tmp/pkg sh install.sh --prefix /usr stages the files without root.
set -eu
# Nothing installed here may be writable by anyone but root: polkit runs the helper as root.
umask 022
here=$(cd "$(dirname "$0")" && pwd)
prefix=/usr/local
action=install
destdir=${DESTDIR:-}
while [ $# -gt 0 ]; do
    case $1 in
        --prefix)
            [ $# -ge 2 ] || { echo "--prefix needs a directory" >&2; exit 2; }
            prefix=$2; shift ;;
        --prefix=*) prefix=${1#--prefix=} ;;
        --uninstall) action=uninstall ;;
        -h|--help) sed -n '2,6p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done
case $prefix in
    /*) ;;
    *) echo "the prefix must be an absolute path: $prefix" >&2; exit 2 ;;
esac
# The prefix goes into the polkit policy (XML) and a sed replacement.
case $prefix in
    *[\&\<\>\"\'\|\\]*|*' '*) echo "the prefix must not contain spaces or any of & < > \" ' | \\: $prefix" >&2; exit 2 ;;
esac
prefix=${prefix%/}
[ -n "$prefix" ] || prefix=/
if [ -z "$destdir" ] && [ "$(id -u)" -ne 0 ]; then
    echo "run as root (or set DESTDIR to stage the files)" >&2
    exit 1
fi

helper=$prefix/libexec/virtualcube/vcube-helper
policy=/usr/share/polkit-1/actions/dev.nercone.virtualcube.policy

refresh_caches() {
    [ -z "$destdir" ] || return 0
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$prefix/share/applications" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" 2>/dev/null || true
}

if [ "$action" = uninstall ]; then
    for f in "$prefix/bin/virtualcube" "$helper" \
        "$prefix/share/applications/dev.nercone.VirtualCUBE.desktop" \
        "$prefix/share/icons/hicolor/scalable/apps/dev.nercone.VirtualCUBE.svg" \
        "$policy" \
        "$prefix/share/virtualcube/cube-guest-tools.iso"; do
        rm -f "$destdir$f"
    done
    rmdir "$destdir$prefix/libexec/virtualcube" "$destdir$prefix/share/virtualcube" 2>/dev/null || true
    refresh_caches
    echo "VirtualCUBE removed. Your machines are still in ~/.local/share/virtualcube."
    exit 0
fi

for f in bin/virtualcube libexec/vcube-helper share/dev.nercone.VirtualCUBE.desktop share/dev.nercone.VirtualCUBE.svg share/dev.nercone.virtualcube.policy; do
    [ -f "$here/$f" ] || { echo "$here/$f is missing: run install.sh from the unpacked release" >&2; exit 1; }
done

# As root, owned by root whatever owns the unpacked archive.
owner=""
[ "$(id -u)" -ne 0 ] || owner="-o root -g root"
# shellcheck disable=SC2086
{
    install -d $owner -m755 "$destdir$prefix/bin" "$destdir$prefix/libexec/virtualcube" \
        "$destdir$prefix/share/applications" "$destdir$prefix/share/icons/hicolor/scalable/apps" \
        "$destdir$prefix/share/virtualcube" "$destdir/usr/share/polkit-1/actions"
    install $owner -m755 "$here/bin/virtualcube" "$destdir$prefix/bin/virtualcube"
    install $owner -m755 "$here/libexec/vcube-helper" "$destdir$helper"
    install $owner -m644 "$here/share/dev.nercone.VirtualCUBE.desktop" "$destdir$prefix/share/applications/dev.nercone.VirtualCUBE.desktop"
    install $owner -m644 "$here/share/dev.nercone.VirtualCUBE.svg" "$destdir$prefix/share/icons/hicolor/scalable/apps/dev.nercone.VirtualCUBE.svg"
}

# polkit reads actions only from /usr/share; the policy names the helper's real path, which
# pkexec compares with the program it is asked to run. Written beside and renamed over, so
# polkit never reads half a file.
tmp=$destdir$policy.tmp.$$
sed "s|/usr/libexec/virtualcube/vcube-helper|$helper|" "$here/share/dev.nercone.virtualcube.policy" > "$tmp"
chmod 644 "$tmp"
mv -f "$tmp" "$destdir$policy"

if [ -f "$here/cube-guest-tools.iso" ]; then
    # shellcheck disable=SC2086
    install $owner -m644 "$here/cube-guest-tools.iso" "$destdir$prefix/share/virtualcube/cube-guest-tools.iso"
else
    echo "note: cube-guest-tools.iso is not here; download it from the release into $prefix/share/virtualcube/"
fi
refresh_caches

if [ -z "$destdir" ]; then
    case $(uname -m) in
        aarch64|arm64) qemu=qemu-system-aarch64 ;;
        *) qemu=qemu-system-x86_64 ;;
    esac
    missing=""
    for p in "$qemu" qemu-img swtpm passt; do
        command -v "$p" >/dev/null 2>&1 || [ -x "/usr/sbin/$p" ] || [ -x "/usr/libexec/$p" ] || missing="$missing $p"
    done
    [ -z "$missing" ] || echo "also install:$missing (QEMU 10.1 or later, with OpenGL/virglrenderer for 3D)"
    user=${SUDO_USER:-}
    if [ -z "$user" ] && [ -n "${PKEXEC_UID:-}" ]; then
        user=$(id -nu "$PKEXEC_UID" 2>/dev/null || true)
    fi
    if [ -n "$user" ] && [ "$user" != root ]; then
        groups=$(id -nG "$user" 2>/dev/null || true)
        for g in kvm render; do
            case " $groups " in
                *" $g "*) ;;
                *) getent group "$g" >/dev/null 2>&1 && echo "note: add $user to the $g group: usermod -aG $g $user" ;;
            esac
        done
    fi
fi
echo "VirtualCUBE installed in $destdir$prefix."
