#!/bin/sh
# Installs VirtualCUBE from a release archive. Run as root in the unpacked archive:
#   sudo sh install.sh [--prefix /usr/local]      install (again, to update)
#   sudo sh install.sh --uninstall [--prefix ...]  remove
# Packagers: DESTDIR=/tmp/pkg sh install.sh --prefix /usr stages the files without root.
#
# What goes where:
#   bin/vcube                         the command line
#   bin/virtualcube                   the window (Qt and Kirigami), when the archive has it
#   libexec/virtualcube/vcubed        the engine, which the two start when needed
#   libexec/virtualcube/vcube-helper  the root helper, run through pkexec
#   lib/systemd/user/vcubed.*         the engine as a user service (optional)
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
        -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done
case $prefix in
    /*) ;;
    *) echo "the prefix must be an absolute path: $prefix" >&2; exit 2 ;;
esac
# The prefix goes into the polkit policy (XML), the user units and a sed replacement.
case $prefix in
    *[\&\<\>\"\'\|\\]*|*' '*) echo "the prefix must not contain spaces or any of & < > \" ' | \\: $prefix" >&2; exit 2 ;;
esac
prefix=${prefix%/}
[ -n "$prefix" ] || prefix=/
if [ -z "$destdir" ] && [ "$(id -u)" -ne 0 ]; then
    echo "run as root (or set DESTDIR to stage the files)" >&2
    exit 1
fi

libexec=$prefix/libexec/virtualcube
helper=$libexec/vcube-helper
policy=/usr/share/polkit-1/actions/dev.nercone.virtualcube.policy
# systemd reads user units from /usr/lib/systemd/user (and /usr/local/lib/systemd/user).
units=$prefix/lib/systemd/user

refresh_caches() {
    [ -z "$destdir" ] || return 0
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$prefix/share/applications" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" 2>/dev/null || true
    command -v systemctl >/dev/null 2>&1 && systemctl --global daemon-reload 2>/dev/null || true
}

if [ "$action" = uninstall ]; then
    for f in "$prefix/bin/virtualcube" "$prefix/bin/vcube" "$libexec/vcubed" "$helper" \
        "$units/vcubed.service" "$units/vcubed.socket" \
        "$prefix/share/applications/dev.nercone.VirtualCUBE.desktop" \
        "$prefix/share/icons/hicolor/scalable/apps/dev.nercone.VirtualCUBE.svg" \
        "$prefix/share/bash-completion/completions/vcube" \
        "$prefix/share/zsh/site-functions/_vcube" \
        "$prefix/share/fish/vendor_completions.d/vcube.fish" \
        "$policy" \
        "$prefix/share/virtualcube/cube-guest-tools.iso"; do
        rm -f "$destdir$f"
    done
    rmdir "$destdir$libexec" "$destdir$prefix/share/virtualcube" 2>/dev/null || true
    refresh_caches
    echo "VirtualCUBE removed. Your machines are still in ~/.local/share/virtualcube."
    exit 0
fi

for f in bin/vcube libexec/vcubed libexec/vcube-helper share/dev.nercone.VirtualCUBE.desktop share/dev.nercone.VirtualCUBE.svg \
    share/dev.nercone.virtualcube.policy share/vcubed.service share/vcubed.socket; do
    [ -f "$here/$f" ] || { echo "$here/$f is missing: run install.sh from the unpacked release" >&2; exit 1; }
done

# As root, owned by root whatever owns the unpacked archive.
owner=""
[ "$(id -u)" -ne 0 ] || owner="-o root -g root"
# shellcheck disable=SC2086
{
    install -d $owner -m755 "$destdir$prefix/bin" "$destdir$libexec" "$destdir$units" \
        "$destdir$prefix/share/applications" "$destdir$prefix/share/icons/hicolor/scalable/apps" \
        "$destdir$prefix/share/virtualcube" "$destdir/usr/share/polkit-1/actions"
    install $owner -m755 "$here/bin/vcube" "$destdir$prefix/bin/vcube"
    install $owner -m755 "$here/libexec/vcubed" "$destdir$libexec/vcubed"
    install $owner -m755 "$here/libexec/vcube-helper" "$destdir$helper"
    install $owner -m644 "$here/share/dev.nercone.VirtualCUBE.svg" "$destdir$prefix/share/icons/hicolor/scalable/apps/dev.nercone.VirtualCUBE.svg"
}
if [ -f "$here/bin/virtualcube" ]; then
    # shellcheck disable=SC2086
    {
        install $owner -m755 "$here/bin/virtualcube" "$destdir$prefix/bin/virtualcube"
        install $owner -m644 "$here/share/dev.nercone.VirtualCUBE.desktop" "$destdir$prefix/share/applications/dev.nercone.VirtualCUBE.desktop"
    }
else
    echo "note: the window (bin/virtualcube) is not in this archive; build it from gui/ (docs/install.md)"
fi
for u in vcubed.service vcubed.socket; do
    sed "s|/usr/libexec/virtualcube/vcubed|$libexec/vcubed|" "$here/share/$u" > "$destdir$units/$u"
    chmod 644 "$destdir$units/$u"
done

# polkit reads actions only from /usr/share; the policy names the helper's real path, which
# pkexec compares with the program it is asked to run. Written beside and renamed over, so
# polkit never reads half a file.
tmp=$destdir$policy.tmp.$$
sed "s|/usr/libexec/virtualcube/vcube-helper|$helper|" "$here/share/dev.nercone.virtualcube.policy" > "$tmp"
chmod 644 "$tmp"
mv -f "$tmp" "$destdir$policy"

# Shell completions, from the command line itself.
for shell in bash zsh fish; do
    case $shell in
        bash) dir=$prefix/share/bash-completion/completions; file=vcube ;;
        zsh) dir=$prefix/share/zsh/site-functions; file=_vcube ;;
        fish) dir=$prefix/share/fish/vendor_completions.d; file=vcube.fish ;;
    esac
    mkdir -p "$destdir$dir"
    "$here/bin/vcube" completions "$shell" > "$destdir$dir/$file" 2>/dev/null || rm -f "$destdir$dir/$file"
done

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
    for p in "$qemu" qemu-img; do
        command -v "$p" >/dev/null 2>&1 || [ -x "/usr/libexec/qemu-kvm" ] || missing="$missing $p"
    done
    [ -z "$missing" ] || echo "also install:$missing (QEMU 10.1 or later)"
    echo "VirtualCUBE finds what else the host lacks (3D graphics, TPM, networking…) and installs it from Host Setup, or: vcube host fix --all"
fi
echo "VirtualCUBE installed in $destdir$prefix."
echo "To keep the engine running for the whole session (and start machines at login):"
echo "  systemctl --user enable --now vcubed.socket vcubed.service"
