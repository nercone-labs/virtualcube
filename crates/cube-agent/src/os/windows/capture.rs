//! Screen capture with DXGI Desktop Duplication, into the CUBE device's surface slots.
//!
//! For a guest whose screen is a passed-through GPU: the frame goes from the GPU to a
//! staging texture, and from there straight into the shared memory the host reads, one
//! copy each.

use crate::link::Transport;
use crate::session::Sender;
use cube_protocol::Message;
use cube_protocol::layout::{HEADER_BYTES, Layout, ShmHeader};
use cube_protocol::message::PixelFormat;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_POINTER, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource};
use windows::core::Interface;

/// The device's shared memory, mapped in this (session) process for its slots only: the
/// service owns the rings.
struct Slots {
    _transport: crate::transport::windows::WindowsTransport,
    base: *mut u8,
    layout: Layout,
}

unsafe impl Send for Slots {}

impl Slots {
    fn open() -> io::Result<Self> {
        let t = crate::transport::windows::WindowsTransport::open()?;
        let (base, size) = t.shm();
        if size < HEADER_BYTES {
            return Err(io::Error::other("the shared memory mapping is smaller than its header"));
        }
        // Copied out once: the host could change the header while it is checked.
        let mut header_bytes = [0u8; HEADER_BYTES];
        // SAFETY: the driver mapped `size` >= HEADER_BYTES bytes.
        unsafe { std::ptr::copy_nonoverlapping(base.as_ptr(), header_bytes.as_mut_ptr(), HEADER_BYTES) };
        let header = ShmHeader::read(&header_bytes, size as u64).map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self { base: base.as_ptr(), layout: header.layout, _transport: t })
    }

    fn slot(&self, index: u32) -> Option<*mut u8> {
        // SAFETY: the offset of a validated slot.
        self.layout.slot_offset(index).map(|o| unsafe { self.base.add(o as usize) })
    }
}

pub struct Capture {
    stop: Arc<AtomicBool>,
    busy: Arc<Mutex<Vec<bool>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Capture {
    pub fn start(max_fps: u32, send: Sender) -> io::Result<Self> {
        let slots = Slots::open()?;
        let count = slots.layout.capture_slots().end as usize;
        if count == 0 {
            return Err(io::Error::other("no surface slots"));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let busy = Arc::new(Mutex::new(vec![false; count]));
        let (s, b) = (stop.clone(), busy.clone());
        let thread = std::thread::spawn(move || {
            // Duplication fails over and over while the secure desktop (UAC, the lock screen)
            // is up: said a few times, not twice a second.
            let mut failures = crate::service::Throttle::new();
            while !s.load(Ordering::SeqCst) {
                if let Err(e) = run(&slots, &s, &b, max_fps.clamp(1, 240), &send) {
                    if failures.allow() {
                        log::warn!("capture: {e}; restarting");
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        });
        Ok(Self { stop, busy, thread: Some(thread) })
    }

    pub fn release(&self, slot: u32) {
        if let Some(b) = crate::session::lock(&self.busy).get_mut(slot as usize) {
            *b = false;
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn duplicate() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, IDXGIOutputDuplication)> {
    super::desktop::follow_input_desktop();
    // SAFETY: COM calls; every interface is owned by the returned values.
    unsafe {
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let (Some(device), Some(context)) = (device, context) else { return Err(E_POINTER.into()) };
        let dxgi: IDXGIDevice = device.cast()?;
        let adapter = dxgi.GetAdapter()?;
        let output: IDXGIOutput1 = adapter.EnumOutputs(0)?.cast()?;
        let dup = output.DuplicateOutput(&device)?;
        Ok((device, context, dup))
    }
}

fn run(slots: &Slots, stop: &AtomicBool, busy: &Mutex<Vec<bool>>, max_fps: u32, send: &Sender) -> windows::core::Result<()> {
    let (device, context, dup) = duplicate()?;
    let mut staging: Option<(ID3D11Texture2D, u32, u32)> = None;
    let interval = Duration::from_micros(1_000_000 / max_fps as u64);
    let mut seq = 0u64;
    let mut last: Option<Instant> = None;
    let mut warned_format = false;
    while !stop.load(Ordering::SeqCst) {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY: COM calls on owned interfaces; the frame is released below.
        let acquired = unsafe { dup.AcquireNextFrame(100, &mut info, &mut resource) };
        match acquired {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
            // DXGI_ERROR_ACCESS_LOST (the input desktop or the display mode changed) among
            // them: the caller starts over with a new duplication.
            Err(e) => return Err(e),
        }
        let result = (|| -> windows::core::Result<()> {
            // Only new pictures matter; a frame with only a pointer move has none.
            if info.LastPresentTime == 0 || last.is_some_and(|t| t.elapsed() < interval) {
                return Ok(());
            }
            let Some(resource) = resource.as_ref() else { return Ok(()) };
            let texture: ID3D11Texture2D = resource.cast()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: COM calls on owned interfaces; the mapping is released below.
            unsafe {
                texture.GetDesc(&mut desc);
                // Desktop Duplication gives BGRA unless the desktop is HDR or wide gamut
                // (FP16), which the host cannot show as it is.
                if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM && desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM_SRGB {
                    if !warned_format {
                        log::warn!("the desktop's pixel format {:?} is not BGRA; not capturing (turn HDR off)", desc.Format);
                        warned_format = true;
                    }
                    return Ok(());
                }
                if staging.as_ref().is_none_or(|(_, w, h)| *w != desc.Width || *h != desc.Height) {
                    let sdesc = D3D11_TEXTURE2D_DESC {
                        Usage: D3D11_USAGE_STAGING,
                        BindFlags: 0,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        MiscFlags: 0,
                        MipLevels: 1,
                        ArraySize: 1,
                        ..desc
                    };
                    let mut tex = None;
                    device.CreateTexture2D(&sdesc, None, Some(&mut tex))?;
                    staging = Some((tex.ok_or(E_POINTER)?, desc.Width, desc.Height));
                }
                let Some((stage, w, h)) = staging.as_ref() else { return Ok(()) };
                context.CopyResource(stage, &texture);

                let row = *w as usize * 4;
                if row * *h as usize > slots.layout.slot_size as usize {
                    return Ok(());
                }
                // A free slot, taken until the host releases it (or the frame is not sent).
                let (slot, dst) = {
                    let mut b = crate::session::lock(busy);
                    let Some(i) = b.iter().position(|x| !x) else { return Ok(()) };
                    let Some(dst) = slots.slot(i as u32) else { return Ok(()) };
                    b[i] = true;
                    (i as u32, dst)
                };
                let free = || crate::session::lock(busy)[slot as usize] = false;
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                if let Err(e) = context.Map(stage, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) {
                    free();
                    return Err(e);
                }
                if mapped.pData.is_null() || (mapped.RowPitch as usize) < row {
                    context.Unmap(stage, 0);
                    free();
                    return Ok(());
                }
                for y in 0..*h as usize {
                    std::ptr::copy_nonoverlapping((mapped.pData as *const u8).add(y * mapped.RowPitch as usize), dst.add(y * row), row);
                }
                context.Unmap(stage, 0);
                seq += 1;
                last = Some(Instant::now());
                let ok = send.send(&Message::FrameReady {
                    slot,
                    width: *w,
                    height: *h,
                    stride: row as u32,
                    format: PixelFormat::Bgra8,
                    seq,
                    damage: [0, 0, *w, *h],
                });
                if !ok {
                    free();
                }
            }
            Ok(())
        })();
        // SAFETY: the frame acquired above.
        unsafe {
            let _ = dup.ReleaseFrame();
        }
        result?;
    }
    Ok(())
}
