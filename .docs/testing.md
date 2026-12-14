# Testing

## Every change

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

These need no virtual machine and run in CI. The Rust crates need nothing but Rust.

The window is built with CMake (see [docs/install.md](../docs/install.md#building-from-source)); CI builds it in a Fedora container, which also compiles its QML ahead of time and so checks it. Without the development packages of Qt and Kirigami (and without root to install them), they can be unpacked from the distribution's packages into a directory and given to CMake: `dnf download qt6-qtbase-devel qt6-qtbase-private-devel qt6-qtdeclarative-devel qt6-qttools-devel qt6-linguist kf6-kirigami-devel libglvnd-devel mesa-libGL-devel`, `rpm2cpio | cpio -idm` each into `SYSROOT`, link the unversioned libraries, tools and the `qml`, `plugins` and `mkspecs` directories of `SYSROOT/usr/lib64` to the installed ones, then `cmake -S gui -B build -DCMAKE_PREFIX_PATH=SYSROOT/usr`.

After changing the window's strings, run `cmake --build build --target update_translations` and translate the new ones in `gui/i18n/virtualcube_ja.ts` (Qt Linguist, or by hand). Sentences the engine sends (notices, what the host lacks) are listed in `gui/qml/EngineStrings.js` so they are translated too: add new ones there.

The Windows parts of the guest agent are checked with `cargo clippy -p cube-agent --target x86_64-pc-windows-msvc -- -D warnings`.

## Tests that need QEMU

Three tests of `vcube-engine` need QEMU 10.1 or later and KVM, so they are marked `#[ignore]`. CI's runners have no KVM: run them by hand before a release.

```sh
cargo test -p vcube-engine -- --ignored
```

- **`qemu_cube`**: QEMU plugs in the CUBE device over vfio-user and sees its identity and BARs.
- **`boot`**: `Machine::start` boots a machine without a disk to the UEFI screen (needs OVMF and passt). It checks that the display client receives a picture, that QEMU is connected to passt, and that QEMU exits cleanly when turned off.
- **`guest_agent`**: a Linux guest runs `cube-agent service` against the device, and the test checks bring-up, the agent's messages, interrupts and power-off through the agent. It needs a kernel and an initramfs:

  ```sh
  .github/scripts/guest-test/make-initramfs.sh /tmp/cube-initrd.img   # needs the x86_64-unknown-linux-musl target
  VCUBE_TEST_KERNEL=/boot/vmlinuz-$(uname -r) VCUBE_TEST_INITRD=/tmp/cube-initrd.img \
      cargo test -p vcube-engine --test guest_agent -- --ignored --nocapture
  ```

  The initramfs holds a small init (`.github/scripts/guest-test`), the agent built for musl, and the host kernel's `uio` modules.

After these, `coredumpctl list --since -10min` should list no `qemu-system-*` crash: a QEMU that crashes while shutting down passes the tests but shows a crash report on users' desktops.

## The engine and the command line

Everything the window does can be done with `vcube`, so the engine is tested end to end from a shell, in a scratch environment that leaves your own machines alone:

```sh
export XDG_DATA_HOME=/tmp/vc/data XDG_STATE_HOME=/tmp/vc/state XDG_CONFIG_HOME=/tmp/vc/config VCUBE_RUNTIME_DIR=/tmp/vc/run
export PATH=$PWD/target/debug:$PATH
vcube host
vcube create test --memory 1G --disk 2G --start
vcube screenshot test -o /tmp/vc/shot.png     # the UEFI screen
vcube snapshot create test s1                 # refused while it runs
vcube stop test --force --wait
vcube snapshot create test s1 && vcube clone test --linked && vcube engine stop
```

## The window

The window is tested by hand, in both languages (`LANG=ja_JP.UTF-8`) and with light and dark colours. To look at it without disturbing your desktop, run it off screen with a test hook:

```sh
VIRTUALCUBE_TEST=1 QT_QPA_PLATFORM=offscreen QT_QPA_PLATFORMTHEME=kde build/virtualcube &
```

With `VIRTUALCUBE_TEST` set, the window's single-instance socket (`/tmp/virtualcube-window-UID`) takes two more commands, one a line: `shot:PATH` saves a picture of the window, and `eval:CODE` runs QML JavaScript in it (`openMachine(MachineModel.find('test'))`, `openHost()`, `height = 3000` to see a whole settings page). Keyboard and pointer input is easier to try on a real session, or in a nested `kwin_wayland --virtual`.

## Windows guest

The Windows guest tools are tested by hand in a Windows 11 guest made in VirtualCUBE. Microsoft's 90-day Enterprise LTSC evaluation ISO works.

1. Download the `windows-guest-x64` artifact of a CI run: `gh run download <run> -n windows-guest-x64 -D artifact`.
2. Make a CD of `.github/scripts/windows-test` and the artifact, labelled `VCUBETEST`:

   ```sh
   xorriso -as mkisofs -J -r -V VCUBETEST -o unattend.iso <folder with autounattend.xml, setup.ps1, update.ps1, the .msi and driver/>
   ```

3. Create a Windows machine with the Windows ISO, add the CD to `cdroms` in its `vm.toml`, and set `secure_boot = false` (test signing needs it off). Start it and press a key to boot from the CD.

`autounattend.xml` installs Windows unattended (user `vcube`, password `vcube-test`, signed in automatically). At the first sign-in, `setup.ps1` turns test signing on and restarts; at the next start, as a scheduled task, it installs the MSI (which trusts the build's test certificate). The agent then connects: VirtualCUBE logs `guest agent … connected`, and the machine's Overview shows the guest. Logs are in `C:\vcube-test` in the guest. To try a new build, put it on the CD and run `update.ps1` from it as Administrator.

## Releasing

Publish a GitHub release titled "VirtualCUBE X.Y.Z" with the tag `vX.Y.Z` on `main`. The release workflow writes the version into `Cargo.toml`, builds the archives and the guest tools, and attaches them to the release.
