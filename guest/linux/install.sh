#!/bin/sh
# Installs the VirtualCUBE guest agent on Linux. Run as root from the guest tools CD's
# linux folder (or an unpacked release):
#   sh install.sh             install or update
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

if [ "$action" = uninstall ]; then
    systemctl disable --now cube-agent.service 2>/dev/null || true
    rm -f /etc/systemd/system/cube-agent.service /etc/xdg/autostart/cube-agent-session.desktop \
          /etc/modules-load.d/virtualcube.conf /etc/modprobe.d/virtualcube.conf \
          /etc/environment.d/90-virtualcube.conf "$prefix/bin/cube-agent"
    systemctl daemon-reload
    echo "VirtualCUBE guest agent removed."
    exit 0
fi

arch=$(uname -m)
binary="$here/cube-agent-$arch"
[ -f "$binary" ] || binary="$here/cube-agent"
[ -f "$binary" ] || { echo "no cube-agent for $arch in $here" >&2; exit 1; }

# What the agent and the GPU stack use, from the distribution: Mesa's Vulkan drivers
# (Venus for virtio-gpu), Rusticl for OpenCL, clipboard tools, ethtool, v4l2loopback.
if [ "$packages" -eq 1 ]; then
    if command -v dnf >/dev/null; then
        dnf install -y mesa-vulkan-drivers mesa-libOpenCL wl-clipboard xclip ethtool v4l2loopback || \
        dnf install -y mesa-vulkan-drivers mesa-libOpenCL wl-clipboard xclip ethtool || true
    elif command -v apt-get >/dev/null; then
        apt-get update -q
        apt-get install -y mesa-vulkan-drivers mesa-opencl-icd wl-clipboard xclip ethtool v4l2loopback-dkms || \
        apt-get install -y mesa-vulkan-drivers mesa-opencl-icd wl-clipboard xclip ethtool || true
    elif command -v pacman >/dev/null; then
        pacman -S --needed --noconfirm vulkan-virtio opencl-mesa wl-clipboard xclip ethtool v4l2loopback-dkms || true
    elif command -v zypper >/dev/null; then
        zypper --non-interactive install Mesa-vulkan-device-select libvulkan_virtio Mesa-libOpenCL wl-clipboard xclip ethtool v4l2loopback-kmp-default || true
    else
        echo "unknown package manager: install Mesa (Vulkan, OpenCL), wl-clipboard or xclip, and ethtool yourself"
    fi
fi

install -Dm755 "$binary" "$prefix/bin/cube-agent"
install -Dm644 "$here/cube-agent.service" /etc/systemd/system/cube-agent.service
sed -i "s|/usr/local/bin/cube-agent|$prefix/bin/cube-agent|" /etc/systemd/system/cube-agent.service
install -Dm644 "$here/cube-agent-session.desktop" /etc/xdg/autostart/cube-agent-session.desktop
install -Dm644 "$here/modules-load.conf" /etc/modules-load.d/virtualcube.conf
install -Dm644 "$here/modprobe.conf" /etc/modprobe.d/virtualcube.conf

# On virtio-gpu, OpenCL comes from Rusticl on Zink on Venus.
for driver in /sys/class/drm/renderD*/device/driver; do
    case $(readlink "$driver" 2>/dev/null) in
        *virtio*)
            install -d /etc/environment.d
            echo "RUSTICL_ENABLE=zink" > /etc/environment.d/90-virtualcube.conf
            ;;
    esac
done

modprobe uio_pci_generic 2>/dev/null || true
modprobe v4l2loopback 2>/dev/null || true
systemctl daemon-reload
systemctl enable --now cube-agent.service
systemctl restart cube-agent.service
echo "VirtualCUBE guest agent installed. Log out and in again for clipboard sharing."
"$prefix/bin/cube-agent" status || true
