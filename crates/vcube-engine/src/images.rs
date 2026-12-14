//! Disk images, through `qemu-img`: creating, inspecting, growing, snapshots and copies.

use crate::config::DiskFormat;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("qemu-img is not installed (install it from Host setup)")]
    NoQemuImg,
    #[error("{0}")]
    Failed(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

fn qemu_img() -> Result<PathBuf, ImageError> {
    crate::host::find_program("qemu-img").ok_or(ImageError::NoQemuImg)
}

/// Runs `qemu-img` and returns what it printed, or what it said went wrong.
fn run(args: &[&std::ffi::OsStr]) -> Result<String, ImageError> {
    let out = Command::new(qemu_img()?).args(args).env("LC_ALL", "C").stdin(Stdio::null()).output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(ImageError::Failed(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("qemu-img: ").to_owned()))
    }
}

macro_rules! args {
    ($($a:expr),* $(,)?) => { &[$(std::ffi::OsStr::new($a)),*] };
}

/// Creates an image: qcow2 with lazy refcounts and preallocated metadata, which grows
/// without the cost of allocating metadata at write time.
pub fn create(path: &Path, size_gib: u64, format: DiskFormat) -> Result<(), ImageError> {
    if path.exists() {
        return Err(ImageError::Failed(format!("{} exists", path.display())));
    }
    let size = format!("{size_gib}G");
    if format == DiskFormat::Raw {
        return run(args!["create", "-q", "-f", "raw", path.as_os_str(), &size]).map(|_| ());
    }
    // zstd compression needs QEMU 5.1 built with zstd; without either, the image is made
    // with the default compression instead of not at all.
    let mut last = None;
    for o in [
        "cluster_size=64k,lazy_refcounts=on,preallocation=metadata,compression_type=zstd",
        "cluster_size=64k,lazy_refcounts=on,preallocation=metadata",
        "cluster_size=64k",
    ] {
        match run(args!["create", "-q", "-f", "qcow2", "-o", o, path.as_os_str(), &size]) {
            Ok(_) => return Ok(()),
            Err(e) => {
                let _ = std::fs::remove_file(path);
                last = Some(e);
            }
        }
    }
    Err(last.expect("tried"))
}

/// What `qemu-img info` says about an image.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: String,
    pub virtual_size: u64,
    pub actual_size: u64,
    pub snapshots: Vec<(String, u64)>,
    pub backing_file: Option<String>,
}

#[derive(Deserialize)]
struct InfoJson {
    format: String,
    #[serde(rename = "virtual-size")]
    virtual_size: u64,
    #[serde(rename = "actual-size", default)]
    actual_size: u64,
    #[serde(default)]
    snapshots: Vec<SnapshotJson>,
    #[serde(rename = "backing-filename", default)]
    backing_filename: Option<String>,
}

#[derive(Deserialize)]
struct SnapshotJson {
    name: String,
    #[serde(rename = "date-sec", default)]
    date_sec: u64,
}

/// Reads an image's format, sizes and snapshots. `-U` reads it also while a machine has it
/// open.
pub fn info(path: &Path) -> Result<ImageInfo, ImageError> {
    let text = run(args!["info", "-U", "--output=json", path.as_os_str()])?;
    parse_info(&text)
}

fn parse_info(text: &str) -> Result<ImageInfo, ImageError> {
    let j: InfoJson = serde_json::from_str(text).map_err(|e| ImageError::Failed(format!("qemu-img info: {e}")))?;
    Ok(ImageInfo {
        format: j.format,
        virtual_size: j.virtual_size,
        actual_size: j.actual_size,
        snapshots: j.snapshots.into_iter().map(|s| (s.name, s.date_sec)).collect(),
        backing_file: j.backing_filename,
    })
}

/// Grows an image of a stopped machine to `size_gib`. Shrinking is refused: it would cut off
/// whatever the guest keeps at the end.
pub fn grow(path: &Path, format: DiskFormat, size_gib: u64) -> Result<(), ImageError> {
    let current = info(path)?.virtual_size;
    let bytes = size_gib << 30;
    if bytes < current {
        return Err(ImageError::Failed(format!("the disk is {:.1} GiB: it can only grow", current as f64 / (1u64 << 30) as f64)));
    }
    if bytes == current {
        return Ok(());
    }
    run(args!["resize", "-q", "-f", format.as_str(), path.as_os_str(), &format!("{size_gib}G")]).map(|_| ())
}

/// A snapshot name qemu-img and the command line take as it is.
pub fn valid_snapshot_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_alphanumeric() || " ._-:".contains(c)) && !name.starts_with('-')
}

pub fn snapshot_create(path: &Path, name: &str) -> Result<(), ImageError> {
    run(args!["snapshot", "-q", "-c", name, path.as_os_str()]).map(|_| ())
}

pub fn snapshot_apply(path: &Path, name: &str) -> Result<(), ImageError> {
    run(args!["snapshot", "-q", "-a", name, path.as_os_str()]).map(|_| ())
}

pub fn snapshot_delete(path: &Path, name: &str) -> Result<(), ImageError> {
    run(args!["snapshot", "-q", "-d", name, path.as_os_str()]).map(|_| ())
}

/// Copies an image to `dst`: a linked copy (qcow2 on top of `src`, which must then stay as
/// it is) or a full one (sparse, and with reflinks where the file system has them).
pub fn copy(src: &Path, src_format: DiskFormat, dst: &Path, linked: bool) -> Result<(), ImageError> {
    if dst.exists() {
        return Err(ImageError::Failed(format!("{} exists", dst.display())));
    }
    if linked {
        return run(args!["create", "-q", "-f", "qcow2", "-F", src_format.as_str(), "-b", src.as_os_str(), dst.as_os_str()]).map(|_| ());
    }
    // cp makes a reflink (instant, no space) on btrfs and XFS, and keeps holes elsewhere.
    let cp = Command::new("cp").args(["--reflink=auto", "--sparse=always", "--"]).arg(src).arg(dst).stdin(Stdio::null()).output();
    match cp {
        Ok(o) if o.status.success() => Ok(()),
        _ => {
            let _ = std::fs::remove_file(dst);
            let fmt = src_format.as_str();
            run(args!["convert", "-q", "-f", fmt, "-O", fmt, src.as_os_str(), dst.as_os_str()]).map(|_| ())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_json() {
        let i = parse_info(
            r#"{"virtual-size": 68719476736, "filename": "d.qcow2", "format": "qcow2", "actual-size": 200704,
               "snapshots": [{"id": "1", "name": "clean", "date-sec": 1700000000, "vm-state-size": 0}], "dirty-flag": false}"#,
        )
        .unwrap();
        assert_eq!(i.virtual_size, 64 << 30);
        assert_eq!(i.snapshots, [("clean".to_owned(), 1700000000)]);
        assert!(valid_snapshot_name("before update 2026-12-14"));
        assert!(!valid_snapshot_name("-x") && !valid_snapshot_name("a/b") && !valid_snapshot_name(""));
    }

    #[test]
    #[ignore = "runs qemu-img"]
    fn create_grow_snapshot_copy() {
        let dir = std::env::temp_dir().join(format!("vcube-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.qcow2");
        create(&a, 1, DiskFormat::Qcow2).unwrap();
        assert_eq!(info(&a).unwrap().virtual_size, 1 << 30);
        grow(&a, DiskFormat::Qcow2, 2).unwrap();
        assert!(grow(&a, DiskFormat::Qcow2, 1).is_err());
        snapshot_create(&a, "s 1").unwrap();
        assert_eq!(info(&a).unwrap().snapshots.len(), 1);
        snapshot_apply(&a, "s 1").unwrap();
        snapshot_delete(&a, "s 1").unwrap();
        copy(&a, DiskFormat::Qcow2, &dir.join("b.qcow2"), false).unwrap();
        copy(&a, DiskFormat::Qcow2, &dir.join("c.qcow2"), true).unwrap();
        assert!(info(&dir.join("c.qcow2")).unwrap().backing_file.is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
