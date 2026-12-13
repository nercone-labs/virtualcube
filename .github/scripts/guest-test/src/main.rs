//! The init of the guest test (`.docs/testing.md`): mounts the kernel file systems, loads
//! uio_pci_generic, runs `cube-agent service`, and powers off when it ends.
use std::ffi::CString;
fn mount(src: &str, dst: &str, ty: &str) {
    let _ = std::fs::create_dir_all(dst);
    let (s, d, t) = (CString::new(src).unwrap(), CString::new(dst).unwrap(), CString::new(ty).unwrap());
    unsafe { libc::mount(s.as_ptr(), d.as_ptr(), t.as_ptr(), 0, std::ptr::null()) };
}
fn insmod(path: &str) {
    let f = std::fs::File::open(path).unwrap();
    use std::os::fd::AsRawFd;
    // Compressed modules need MODULE_INIT_COMPRESSED_FILE (4); plain ones fail with it.
    let mut r = unsafe { libc::syscall(libc::SYS_finit_module, f.as_raw_fd(), c"".as_ptr(), 4) };
    if r != 0 {
        r = unsafe { libc::syscall(libc::SYS_finit_module, f.as_raw_fd(), c"".as_ptr(), 0) };
    }
    println!("guest-init: insmod {path}: {}", if r == 0 { "ok".to_string() } else { std::io::Error::last_os_error().to_string() });
}
fn main() {
    mount("proc", "/proc", "proc");
    mount("sysfs", "/sys", "sysfs");
    mount("devtmpfs", "/dev", "devtmpfs");
    mount("tmpfs", "/run", "tmpfs");
    insmod("/uio.ko.xz");
    insmod("/uio_pci_generic.ko.xz");
    std::fs::write("/etc/os-release", "PRETTY_NAME=\"CUBE test guest\"\n").ok();
    let status = std::process::Command::new("/cube-agent").arg("service").env("RUST_LOG", "debug").status();
    println!("guest-init: agent exited: {status:?}");
    unsafe { libc::reboot(libc::RB_POWER_OFF) };
}
