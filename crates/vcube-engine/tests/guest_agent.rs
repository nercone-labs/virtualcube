//! The guest agent and the host talk through a real CUBE device: a Linux kernel boots with an
//! initramfs whose init runs `cube-agent service`. Give the kernel and the initramfs in
//! `VCUBE_TEST_KERNEL` and `VCUBE_TEST_INITRD` (see `.docs/testing.md`), then
//! `cargo test -p vcube-engine --test guest_agent -- --ignored`.

#![cfg(target_os = "linux")]

use cube_protocol::message::{OsFamily, PowerAction, Role};
use cube_protocol::{Message, PROTOCOL_VERSION, features, pci};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vcube_engine::runtime::cube_device::{self, CubeEvent};

#[test]
#[ignore = "needs QEMU, KVM, a kernel and an initramfs with the agent"]
fn agent_talks_to_host() {
    let (Ok(kernel), Ok(initrd)) = (std::env::var("VCUBE_TEST_KERNEL"), std::env::var("VCUBE_TEST_INITRD")) else {
        eprintln!("VCUBE_TEST_KERNEL and VCUBE_TEST_INITRD are not set; skipping");
        return;
    };
    let dir = std::env::temp_dir().join(format!("vcube-agent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("cube.sock");
    let (device, host, events) = cube_device::new(pci::SHM_DEFAULT_SIZE, features::ALL).unwrap();
    let _server = cube_device::serve(&sock, device).unwrap();
    let console = dir.join("console.log");
    let mut qemu = Command::new("qemu-system-x86_64")
        .args(["-nodefaults", "-no-user-config", "-display", "none", "-m", "512", "-smp", "2"])
        .args(["-machine", "q35,accel=kvm", "-cpu", "host", "-kernel", &kernel, "-initrd", &initrd])
        .args(["-append", "console=ttyS0 panic=-1"])
        .arg("-serial")
        .arg(format!("file:{}", console.display()))
        .arg("-device")
        .arg(format!(r#"{{"driver":"vfio-user-pci","socket":{{"type":"unix","path":"{}"}},"bus":"pcie.0"}}"#, sock.display()))
        .arg("-no-reboot")
        .stdin(Stdio::null())
        .spawn()
        .expect("qemu-system-x86_64");

    let log = || std::fs::read_to_string(&console).unwrap_or_default();
    // QEMU resets the device as the machine starts; then the agent brings it up.
    let features = loop {
        match events.recv_timeout(Duration::from_secs(60)) {
            Ok(CubeEvent::GuestReady { features }) => break features,
            Ok(CubeEvent::GuestReset) => continue,
            Err(e) => panic!("no guest: {e}\n{}", log()),
        }
    };
    assert!(features & features::CLIPBOARD != 0 && features & features::POWER != 0, "{features:#x}");

    let mut buf = Vec::new();
    let mut next = |timeout: Duration| -> Option<Vec<u8>> { host.recv(&mut buf, timeout).unwrap().map(|n| buf[..n].to_vec()) };
    let hello = next(Duration::from_secs(10)).expect("hello");
    match Message::decode(&hello).unwrap() {
        Message::Hello { version, role, software, .. } => {
            assert_eq!(version, PROTOCOL_VERSION);
            assert_eq!(role, Role::GuestService);
            assert!(software.starts_with("cube-agent"));
        }
        other => panic!("expected Hello, got {other:?}"),
    }
    host.send(&Message::Hello { version: PROTOCOL_VERSION, role: Role::Host, features, software: "test" }, Duration::from_secs(1)).unwrap();

    // The agent reports itself; ask again and wait for the answer among heartbeats.
    host.send(&Message::QueryInfo, Duration::from_secs(1)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut infos = 0;
    let mut beats = 0;
    while Instant::now() < deadline && (infos < 2 || beats < 2) {
        let Some(bytes) = next(Duration::from_secs(2)) else { continue };
        match Message::decode(&bytes).unwrap() {
            Message::GuestInfo { os, os_name, kernel, .. } => {
                assert_eq!(os, OsFamily::Linux);
                assert_eq!(os_name, "CUBE test guest");
                assert!(!kernel.is_empty());
                infos += 1;
            }
            Message::Heartbeat { .. } => beats += 1,
            _ => {}
        }
    }
    assert!(infos >= 2 && beats >= 2, "infos {infos}, heartbeats {beats}\n{}", log());

    // Shutting down through the agent ends QEMU.
    host.send(&Message::Power { action: PowerAction::Shutdown }, Duration::from_secs(1)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if qemu.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() > deadline {
            let _ = qemu.kill();
            panic!("the guest did not power off\n{}", log());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("{}", log());
    let _ = std::fs::remove_dir_all(&dir);
}
