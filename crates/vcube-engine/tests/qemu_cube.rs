#![cfg(target_os = "linux")]

//! QEMU plugs the CUBE device in over vfio-user and sees its identity. Needs
//! `qemu-system-x86_64` with `vfio-user-pci` and KVM, so it is ignored by default:
//! `cargo test -p vcube-engine -- --ignored`.

use cube_protocol::pci;
use std::process::{Command, Stdio};
use std::time::Duration;
use vcube_engine::runtime::{cube_device, qmp::Qmp};

#[test]
#[ignore = "needs QEMU and KVM"]
fn qemu_sees_the_cube_device() {
    let dir = std::env::temp_dir().join(format!("vcube-qemu-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cube_sock = dir.join("cube.sock");
    let qmp_sock = dir.join("qmp.sock");
    let (device, _host, _events) = cube_device::new(pci::SHM_MIN_SIZE, cube_protocol::features::ALL).unwrap();
    let _server = cube_device::serve(&cube_sock, device).unwrap();

    let accel = if std::path::Path::new("/dev/kvm").exists() { "kvm" } else { "tcg" };
    let mut qemu = Command::new("qemu-system-x86_64")
        .args(["-nodefaults", "-no-user-config", "-display", "none", "-S", "-m", "256"])
        .args(["-machine", &format!("q35,accel={accel}")])
        .arg("-device")
        .arg(format!(r#"{{"driver":"vfio-user-pci","socket":{{"type":"unix","path":"{}"}},"bus":"pcie.0"}}"#, cube_sock.display()))
        .arg("-qmp")
        .arg(format!("unix:{},server=on,wait=off", qmp_sock.display()))
        .stdin(Stdio::null())
        .spawn()
        .expect("qemu-system-x86_64");

    let (qmp, _events) = Qmp::connect(&qmp_sock, Duration::from_secs(20)).expect("QMP");
    let pci = qmp.execute("query-pci", serde_json::Value::Null).unwrap();
    let devices = pci[0]["devices"].as_array().unwrap();
    let cube = devices
        .iter()
        .find(|d| d["id"]["vendor"] == pci::VENDOR_ID && d["id"]["device"] == pci::DEVICE_ID)
        .unwrap_or_else(|| panic!("no CUBE device in {devices:#?}"));
    assert_eq!(cube["class_info"]["class"], 0xFF00);
    let bars = cube["regions"].as_array().unwrap();
    let shm = bars.iter().find(|r| r["bar"] == 2).expect("BAR2");
    assert_eq!(shm["size"], pci::SHM_MIN_SIZE);
    assert_eq!(shm["mem_type_64"], true);
    assert_eq!(shm["prefetch"], true);
    assert!(bars.iter().any(|r| r["bar"] == 0 && r["size"] == pci::BAR_REGS_SIZE));

    let _ = qmp.execute("quit", serde_json::Value::Null);
    let _ = qemu.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
