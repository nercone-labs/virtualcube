# Testing

## Every change

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

These need no virtual machine and run in CI. The application crate links against `libxcb` and `libxkbcommon`; without their development packages, point `LIBRARY_PATH` at a directory of symlinks to the runtime libraries (`libxcb.so`, `libxkbcommon.so`, `libxkbcommon-x11.so`).

The Windows parts of the guest agent are checked with `cargo clippy -p cube-agent --target x86_64-pc-windows-msvc -- -D warnings`.

## Tests that need QEMU

Three tests of `vcube-vmm` need QEMU 10.1 or later and KVM, so they are marked `#[ignore]`. CI's runners have no KVM: run them by hand before a release.

```sh
cargo test -p vcube-vmm -- --ignored
```

- **`qemu_cube`**: QEMU plugs in the CUBE device over vfio-user and sees its identity and BARs.
- **`boot`**: `Machine::start` boots a machine without a disk to the UEFI screen (needs OVMF and passt). It checks that the display client receives a picture, that QEMU is connected to passt, and that QEMU exits cleanly when turned off.
- **`guest_agent`**: a Linux guest runs `cube-agent service` against the device, and the test checks bring-up, the agent's messages, interrupts and power-off through the agent. It needs a kernel and an initramfs:

  ```sh
  .github/scripts/guest-test/make-initramfs.sh /tmp/cube-initrd.img   # needs the x86_64-unknown-linux-musl target
  VCUBE_TEST_KERNEL=/boot/vmlinuz-$(uname -r) VCUBE_TEST_INITRD=/tmp/cube-initrd.img \
      cargo test -p vcube-vmm --test guest_agent -- --ignored --nocapture
  ```

  The initramfs holds a small init (`.github/scripts/guest-test`), the agent built for musl, and the host kernel's `uio` modules.

After these, `coredumpctl list --since -10min` should list no `qemu-system-*` crash: a QEMU that crashes while shutting down passes the tests but shows a crash report on users' desktops.

## The interface

The interface is tested by hand. To drive it without disturbing your own desktop, run it in a nested, headless session: `kwin_wayland --virtual` inside `dbus-run-session`, a rootful `Xwayland` on a spare display, VirtualCUBE with `DISPLAY` set to it (and `VK_ICD_FILENAMES` pointing at lavapipe if the GPU is not reachable there), and input through XTest. Check both languages and both themes.

## Windows guest

The Windows guest tools are tested by hand in a Windows 11 guest made in VirtualCUBE. Microsoft's 90-day Enterprise LTSC evaluation ISO works.

1. Download the `windows-guest-x64` artifact of a CI run: `gh run download <run> -n windows-guest-x64 -D artifact`.
2. Make a CD of `.github/scripts/windows-test` and the artifact, labelled `VCUBETEST`:

   ```sh
   xorriso -as mkisofs -J -r -V VCUBETEST -o unattend.iso <folder with autounattend.xml, setup.ps1, update.ps1, the .msi and driver/>
   ```

3. Create a Windows machine with the Windows ISO, add the CD to `cdroms` in its `vm.toml`, and set `secure_boot = false` (test signing needs it off). Start it and press a key to boot from the CD.

`autounattend.xml` installs Windows unattended (user `vcube`, password `vcube-test`, signed in automatically). At the first sign-in, `setup.ps1` turns test signing on, trusts the build's test certificate, installs the MSI and restarts. The agent then connects: VirtualCUBE logs `guest agent … connected`, and the machine's Overview shows the guest. Logs are in `C:\vcube-test` in the guest. To try a new build, put it on the CD and run `update.ps1` from it as Administrator.

## Releasing

Publish a GitHub release titled "VirtualCUBE X.Y.Z" with the tag `vX.Y.Z` on `main`. The release workflow writes the version into `Cargo.toml`, builds the archives and the guest tools, and attaches them to the release.
