#!/usr/bin/env bash
# Builds the guest tools CD that VirtualCUBE attaches to its machines.
#   make-guest-tools-iso.sh OUTPUT.iso STAGING
# STAGING holds linux/cube-agent-<arch> (static, musl) and windows/ (the MSI, cube-agent.exe
# and driver/); the installers and README come from the repository.
set -euo pipefail
out=$(realpath -m "$1")
staging=$(realpath "$2")
repo=$(cd "$(dirname "$0")/../.." && pwd)
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT

mkdir -p "$root/linux" "$root/windows"
cp "$staging"/linux/cube-agent-* "$root/linux/"
cp "$repo"/guest/linux/{install.sh,cube-agent.service,cube-agent-session.desktop,modules-load.conf,modprobe.conf} "$root/linux/"
cp -r "$staging"/windows/. "$root/windows/"
cp "$repo"/guest/windows/installer/{install.ps1,driver.ps1} "$root/windows/"
cat > "$root/README.txt" <<'TXT'
VirtualCUBE Guest Tools

Windows: run windows\VirtualCUBE-GuestTools-x64.msi (or windows\install.ps1 as Administrator).
         Its driver is test-signed for now: turn Secure Boot off in the machine's settings,
         run "bcdedit /set testsigning on" as Administrator and restart Windows first.
Linux:   sudo sh /path/to/this/cd/linux/install.sh

The guest agent connects the machine to VirtualCUBE through the CUBE device: clipboard,
display size, time, power, GPU information, screen capture for passed-through GPUs, and
the host's camera.
TXT
printf '[autorun]\r\nopen=windows\\VirtualCUBE-GuestTools-x64.msi\r\nlabel=VirtualCUBE Guest Tools\r\n' > "$root/autorun.inf"
xorriso -as mkisofs -quiet -J -joliet-long -R -V CUBE_TOOLS -o "$out" "$root"
echo "$out"
