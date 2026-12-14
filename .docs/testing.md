# Tests that need QEMU

`cargo test --workspace` runs everything that needs no virtual machine. Three tests of `vcube-vmm` need QEMU (10.1 or later) and KVM, and are marked `#[ignore]`:

```sh
cargo test -p vcube-vmm -- --ignored
```

- `qemu_cube`: QEMU plugs in the CUBE device over vfio-user and sees its identity and BARs.
- `boot`: `Machine::start` boots a machine without a disk to the UEFI screen (needs OVMF), and the display client receives a picture.
- `guest_agent`: a Linux guest runs `cube-agent service` against the device. It needs a kernel and an initramfs:

```sh
.github/scripts/guest-test/make-initramfs.sh /tmp/cube-initrd.img   # needs the x86_64-unknown-linux-musl target
VCUBE_TEST_KERNEL=/boot/vmlinuz-$(uname -r) VCUBE_TEST_INITRD=/tmp/cube-initrd.img \
    cargo test -p vcube-vmm --test guest_agent -- --ignored --nocapture
```

The initramfs holds a small init (`.github/scripts/guest-test`), the agent built for musl, and the host kernel's `uio` modules. The test checks bring-up, the agent's messages, interrupts and power-off through the agent.

CI's runners have no KVM for these, so they run by hand before a release.

## Windows guest

The Windows guest tools are tested by hand in a Windows 11 guest (the 90-day Enterprise LTSC evaluation ISO from Microsoft's Evaluation Center works), made in VirtualCUBE:

1. Download the `windows-guest-x64` artifact of a CI run (`gh run download <run> -n windows-guest-x64 -D artifact`).
2. Make a CD of `.github/scripts/windows-test` and the artifact, labelled `VCUBETEST`:
   `xorriso -as mkisofs -J -r -V VCUBETEST -o unattend.iso <folder with autounattend.xml, setup.ps1, update.ps1, the .msi and driver/>`
3. Create a Windows machine with the Windows ISO, add the CD to `cdroms` in its `vm.toml`, and set `secure_boot = false` (test signing needs it off). Start it and press a key for "boot from CD".

`autounattend.xml` installs Windows without questions (user `vcube`, password `vcube-test`, signed in automatically), and at the first sign-in `setup.ps1` turns test signing on, trusts the build's test certificate, installs the MSI and restarts. The agent then connects: VirtualCUBE logs `guest agent … connected`, and the machine's Overview settings page shows the guest. Logs are in `C:\vcube-test` in the guest. To try a new build, put it on the CD and run `update.ps1` from it as Administrator.
