//! Boots a machine with no disk (to the UEFI firmware's screen) through `Machine::start`, so
//! the generated QEMU command line, the CUBE device, QMP and the display are all exercised.
//! Needs QEMU, KVM and OVMF: `cargo test -p vcube-vmm -- --ignored`.

#![cfg(target_os = "linux")]

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vcube_core::config::*;
use vcube_core::store::Store;
use vcube_vmm::{Install, Machine, MachineEvent};

#[test]
#[ignore = "needs QEMU, KVM and UEFI firmware"]
fn boots_to_firmware_screen() {
    let root = std::env::temp_dir().join(format!("vcube-boot-{}", std::process::id()));
    let store = Store::at(&root);
    let mut config = VmConfig::new("boot test", GuestOs::Linux);
    config.cpu.vcpus = 2;
    config.memory.size_mib = 512;
    config.gpu.mode = GpuMode::Basic;
    config.audio.enabled = false;
    config.cube.tools_iso = false;
    store.save(&config).unwrap();
    let entry = store.load(config.id).unwrap();

    let (machine, events) = Machine::start(entry, &Install { tools_iso: None }).expect("machine starts");
    assert_eq!(events.recv_timeout(Duration::from_secs(5)).unwrap(), MachineEvent::Running);
    assert!(machine.qmp.running().unwrap());

    // The firmware draws something that is not black.
    let deadline = Instant::now() + Duration::from_secs(30);
    let display = machine.display.lock().clone().expect("display connected");
    loop {
        {
            let fb = display.framebuffer.lock();
            if fb.width >= 640 && fb.pixels.as_chunks::<4>().0.iter().any(|p| p[0] > 16 || p[1] > 16 || p[2] > 16) {
                break;
            }
        }
        assert!(Instant::now() < deadline, "no picture after 30 s (generation {})", display.generation.load(Ordering::SeqCst));
        std::thread::sleep(Duration::from_millis(200));
    }

    machine.force_off();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match events.recv_timeout(Duration::from_secs(10)) {
            Ok(MachineEvent::Stopped { .. }) => break,
            Ok(_) => {}
            Err(e) => panic!("no stop event: {e}"),
        }
        assert!(Instant::now() < deadline);
    }
    assert!(!machine.run.dir.exists(), "runtime directory removed");
    let _ = std::fs::remove_dir_all(&root);
}
