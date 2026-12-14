#!/bin/sh
# Installs the VirtualCUBE guest agent on Linux. Run as root from the guest tools CD's
# linux folder (or an unpacked release):
#   sh install.sh             install or update (running it again is harmless)
#   sh install.sh --uninstall remove
#   sh install.sh --no-packages  do not install distribution packages
set -eu

here=$(cd "$(dirname "$0")" && pwd)
prefix=/usr/local
packages=1
action=install
for arg in "$@"; do
    case $arg in
        --uninstall) action=uninstall ;;
        --no-packages) packages=0 ;;
        -h|--help) sed -n '2,6p' "$0"; exit 0 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

[ "$(id -u)" -eq 0 ] || { echo "run as root (sudo sh $0)" >&2; exit 1; }

# systemd is what runs the agent; without it (OpenRC, runit…) start `cube-agent service`
# as root yourself.
if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
    systemd=1
else
    systemd=0
fi

if [ "$action" = uninstall ]; then
    if [ "$systemd" -eq 1 ]; then
        systemctl disable --now cube-agent.service 2>/dev/null || true
    fi
    # The session helpers would otherwise keep trying to reach the service until logout.
    pkill -f "^$prefix/bin/cube-agent session" 2>/dev/null || true
    rm -f /etc/systemd/system/cube-agent.service /etc/xdg/autostart/cube-agent-session.desktop \
          /etc/modules-load.d/virtualcube.conf /etc/modprobe.d/virtualcube.conf \
          /etc/environment.d/90-virtualcube.conf "$prefix/bin/cube-agent" "$prefix/bin/.cube-agent.new"
    if [ "$systemd" -eq 1 ]; then
        systemctl daemon-reload || true
    fi
    echo "VirtualCUBE guest agent removed."
    exit 0
fi

arch=$(uname -m)
binary="$here/cube-agent-$arch"
[ -f "$binary" ] || binary="$here/cube-agent"
[ -f "$binary" ] || { echo "no cube-agent for $arch in $here" >&2; exit 1; }

# Installs packages with a package tool (its command and options in one word list, as
# "dnf install -y"): all at once, and when that fails (one of them is missing from the
# configured repositories), one by one, so the rest still come.
install_packages() {
    tool=$1
    shift
    # shellcheck disable=SC2086
    if ! $tool "$@" >/dev/null 2>&1; then
        for p in "$@"; do
            # shellcheck disable=SC2086
            $tool "$p" >/dev/null 2>&1 || echo "  not installed: $p"
        done
    fi
}

# What the agent and the GPU stack use, from the distribution: Mesa's Vulkan drivers
# (Venus for virtio-gpu), Rusticl for OpenCL, clipboard tools, ethtool, v4l2loopback.
if [ "$packages" -eq 1 ]; then
    echo "Installing packages…"
    if command -v dnf >/dev/null 2>&1; then
        install_packages "dnf install -y" mesa-vulkan-drivers mesa-libOpenCL wl-clipboard xclip ethtool v4l2loopback
    elif command -v apt-get >/dev/null 2>&1; then
        apt-get update -q >/dev/null 2>&1 || true
        DEBIAN_FRONTEND=noninteractive
        export DEBIAN_FRONTEND
        install_packages "apt-get install -y -q" mesa-vulkan-drivers mesa-opencl-icd wl-clipboard xclip ethtool v4l2loopback-dkms
    elif command -v pacman >/dev/null 2>&1; then
        install_packages "pacman -S --needed --noconfirm" vulkan-virtio opencl-mesa wl-clipboard xclip ethtool v4l2loopback-dkms
    elif command -v zypper >/dev/null 2>&1; then
        install_packages "zypper --non-interactive install --no-recommends" Mesa-vulkan-device-select libvulkan_virtio Mesa-libRusticlOpenCL Mesa-libOpenCL wl-clipboard xclip ethtool v4l2loopback-kmp-default
    else
        echo "unknown package manager: install Mesa (Vulkan, OpenCL), wl-clipboard or xclip, and ethtool yourself"
    fi
fi

# Replace the binary by renaming a new file over it: writing into the file of a running
# agent fails ("text file busy").
install -d "$prefix/bin"
install -m755 "$binary" "$prefix/bin/.cube-agent.new"
mv -f "$prefix/bin/.cube-agent.new" "$prefix/bin/cube-agent"

if [ "$systemd" -eq 1 ]; then
    install -Dm644 "$here/cube-agent.service" /etc/systemd/system/cube-agent.service
    sed -i "s|/usr/local/bin/cube-agent|$prefix/bin/cube-agent|g" /etc/systemd/system/cube-agent.service
fi
install -Dm644 "$here/cube-agent-session.desktop" /etc/xdg/autostart/cube-agent-session.desktop
sed -i "s|/usr/local/bin/cube-agent|$prefix/bin/cube-agent|g" /etc/xdg/autostart/cube-agent-session.desktop
install -Dm644 "$here/modules-load.conf" /etc/modules-load.d/virtualcube.conf
install -Dm644 "$here/modprobe.conf" /etc/modprobe.d/virtualcube.conf

# On virtio-gpu, OpenCL comes from Rusticl on Zink on Venus.
for driver in /sys/class/drm/renderD*/device/driver; do
    case $(readlink "$driver" 2>/dev/null || true) in
        *virtio*)
            install -d /etc/environment.d
            echo "RUSTICL_ENABLE=zink" > /etc/environment.d/90-virtualcube.conf
            ;;
    esac
done

modprobe uio_pci_generic 2>/dev/null || true
modprobe v4l2loopback 2>/dev/null || true
if [ "$systemd" -eq 1 ]; then
    systemctl daemon-reload
    systemctl enable cube-agent.service
    systemctl restart cube-agent.service || echo "cube-agent.service did not start: see journalctl -u cube-agent"
else
    echo "No systemd: run '$prefix/bin/cube-agent service' as root at boot."
fi
echo "VirtualCUBE guest agent installed. Log out and in again for clipboard sharing."
"$prefix/bin/cube-agent" status || true
