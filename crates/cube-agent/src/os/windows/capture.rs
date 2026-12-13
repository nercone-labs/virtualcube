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
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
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
        // SAFETY: the driver mapped `size` bytes.
        let header =
            ShmHeader::read(unsafe { std::slice::from_raw_parts(base.as_ptr(), HEADER_BYTES) }, size as u64).map_err(|e| io::Error::other(e.to_string()))?;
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
            while !s.load(Ordering::SeqCst) {
                if let Err(e) = run(&slots, &s, &b, max_fps.clamp(1, 240), &send) {
                    log::warn!("capture: {e}; restarting");
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        });
        Ok(Self { stop, busy, thread: Some(thread) })
    }

    pub fn release(&self, slot: u32) {
        if let Some(b) = self.busy.lock().unwrap().get_mut(slot as usize) {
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
        let device = device.unwrap();
        let context = context.unwrap();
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
    let mut last = Instant::now() - interval;
    while !stop.load(Ordering::SeqCst) {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY: COM calls on owned interfaces; the frame is released below.
        let acquired = unsafe { dup.AcquireNextFrame(100, &mut info, &mut resource) };
        match acquired {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => return Err(e),
            Err(e) => return Err(e),
        }
        let result = (|| -> windows::core::Result<()> {
            // Only new pictures matter; a frame with only a pointer move has none.
            if info.LastPresentTime == 0 || last.elapsed() < interval {
                return Ok(());
            }
            let texture: ID3D11Texture2D = resource.as_ref().unwrap().cast()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: COM calls on owned interfaces; the mapping is released below.
            unsafe {
                texture.GetDesc(&mut desc);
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
                    staging = Some((tex.unwrap(), desc.Width, desc.Height));
                }
                let (stage, w, h) = staging.as_ref().unwrap();
                context.CopyResource(stage, &texture);

                let slot = {
                    let mut b = busy.lock().unwrap();
                    let Some(i) = b.iter().position(|x| !x) else { return Ok(()) };
                    b[i] = true;
                    i as u32
                };
                let row = *w as usize * 4;
                if row * *h as usize > slots.layout.slot_size as usize {
                    busy.lock().unwrap()[slot as usize] = false;
                    return Ok(());
                }
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                context.Map(stage, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let dst = slots.slot(slot).unwrap();
                for y in 0..*h as usize {
                    std::ptr::copy_nonoverlapping((mapped.pData as *const u8).add(y * mapped.RowPitch as usize), dst.add(y * row), row);
                }
                context.Unmap(stage, 0);
                seq += 1;
                last = Instant::now();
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
                    busy.lock().unwrap()[slot as usize] = false;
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
