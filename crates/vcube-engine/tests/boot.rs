//! Boots a machine with no disk (to the UEFI firmware's screen) through `Machine::start`, so
//! the generated QEMU command line, passt, the CUBE device, QMP and the display are all
//! exercised.
//! Needs QEMU, KVM and OVMF: `cargo test -p vcube-engine -- --ignored`.

#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};
use vcube_engine::config::*;
use vcube_engine::host::HostCapabilities;
use vcube_engine::runtime::machine::{Install, StartContext};
use vcube_engine::runtime::{Machine, MachineEvent};
use vcube_engine::store::Store;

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

    let caps = HostCapabilities::detect(None);
    let (machine, events) = Machine::start(entry, &StartContext { install: &Install { tools_iso: None }, caps: &caps }).expect("machine starts");
    assert_eq!(events.recv_timeout(Duration::from_secs(5)).unwrap(), MachineEvent::Running);
    assert!(machine.qmp.running().unwrap());

    // The firmware draws something that is not black.
    let deadline = Instant::now() + Duration::from_secs(30);
    let display = machine.display.clone().expect("the machine has a display");
    loop {
        let lit = display.with_frame(|w, _, px| w >= 640 && px.as_chunks::<4>().0.iter().any(|p| p[0] > 16 || p[1] > 16 || p[2] > 16));
        if lit {
            break;
        }
        assert!(Instant::now() < deadline, "no picture after 30 s (generation {})", display.generation());
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(display.qemu_connected());
    assert!(machine.usage().memory > 0);
    // QEMU's stream netdev shows its peer once it has connected to passt.
    let net = machine.qmp.execute("human-monitor-command", serde_json::json!({"command-line": "info network"})).unwrap();
    assert!(net.as_str().is_some_and(|n| n.contains("type=stream,unix:")), "not connected to passt: {net}");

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
    // QEMU quit by itself, and cleanly: a crash while it shuts down (QEMU's own passt back
    // end did that) shows in the desktop's crash reporter, although the guest ran fine.
    let status = machine.qemu_exit_status().expect("QEMU has exited");
    assert!(status.success(), "QEMU exited with {status}");
    let _ = std::fs::remove_dir_all(&root);
}
