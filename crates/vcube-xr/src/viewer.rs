//! The OpenXR session: a Vulkan device the runtime chooses, one quad layer, and a thread
//! that keeps the runtime's frame loop going and copies the guest's screen into the layer
//! when it changes.

use crate::{XrError, pixels, pose};
use ash::vk::{self, Handle};
use openxr as xr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Where the screen appears.
#[derive(Clone, Copy, Debug)]
pub struct ViewerOptions {
    /// From the head, in metres.
    pub distance_m: f32,
    /// The screen's width in metres; its height follows the guest's aspect ratio.
    pub width_m: f32,
    /// Above (or, negative, below) eye level as it was when the viewer started, in metres.
    pub height_offset_m: f32,
}

impl Default for ViewerOptions {
    /// A 2 m wide screen 1.6 m away: about 64° across, like a large monitor seen up close.
    fn default() -> Self {
        Self { distance_m: 1.6, width_m: 2.0, height_offset_m: 0.0 }
    }
}

/// Where a viewer is in its life.
#[derive(Clone, Debug, PartialEq)]
pub enum ViewerState {
    /// Loading OpenXR, waiting for the runtime to start the session.
    Starting,
    /// The headset shows the screen; `system` is the runtime's name for the headset.
    Running { system: String },
    /// The session ended: asked to, by the runtime, or, with `error`, because it failed.
    Stopped { error: Option<String> },
}

/// What the viewer shows: anything that has a BGRA framebuffer and a generation counter.
///
/// The viewer calls both from its own thread, at most once or twice per headset frame and
/// only when the generation changed; `with_frame` should hold whatever lock guards the
/// picture only for the call. A frame whose pixels are fewer than `width * height * 4`
/// bytes, or that is empty, is skipped.
pub trait FrameSource: Send + Sync + 'static {
    /// Increments whenever the picture changes.
    fn generation(&self) -> u64;
    /// Calls `f` with (width, height, BGRA pixels, `width * 4` bytes a row), or does nothing
    /// when there is no picture yet.
    fn with_frame(&self, f: &mut dyn FnMut(u32, u32, &[u8]));
}

struct Shared {
    state: Mutex<ViewerState>,
    stop: AtomicBool,
}

impl Shared {
    fn set(&self, state: ViewerState) {
        // A poisoned lock still holds a state to replace.
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        *s = state;
    }
}

/// A screen in the headset, shown from its own thread until [`Viewer::stop`] or drop.
pub struct Viewer {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
    /// Closed (its sender dropped) when the thread ends.
    done: Mutex<Option<mpsc::Receiver<()>>>,
}

impl Viewer {
    /// Starts the viewer on its own thread and returns at once; the state goes from
    /// [`ViewerState::Starting`] to [`ViewerState::Running`] or [`ViewerState::Stopped`].
    pub fn start(source: Arc<dyn FrameSource>, app_name: &str, options: ViewerOptions) -> Self {
        let shared = Arc::new(Shared { state: Mutex::new(ViewerState::Starting), stop: AtomicBool::new(false) });
        let s = shared.clone();
        let app_name = app_name.to_owned();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("openxr-viewer".into())
            .spawn(move || {
                let _done = done_tx;
                // A panic (in the runtime's callbacks, the frame source, or here) ends the
                // viewer like an error, instead of leaving it "running" forever.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&s, source.as_ref(), &app_name, options)));
                let error = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(panic) => {
                        let what = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default();
                        Some(format!("the viewer failed: {what}"))
                    }
                };
                if let Some(e) = &error {
                    log::warn!("VR viewer: {e}");
                }
                s.set(ViewerState::Stopped { error });
            })
            .map_err(|e| shared.set(ViewerState::Stopped { error: Some(format!("cannot start the viewer's thread: {e}")) }))
            .ok();
        Self { shared, thread: Mutex::new(thread), done: Mutex::new(Some(done_rx)) }
    }

    pub fn state(&self) -> ViewerState {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Ends the session (the thread asks the runtime to exit it) and waits up to about two
    /// seconds for the thread; a runtime that does not answer is left to finish on its own.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let Some(handle) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        let done = self.done.lock().unwrap_or_else(|e| e.into_inner()).take();
        // The thread drops its sender when it ends: recv then reports the disconnection.
        let finished = match done {
            Some(rx) => !matches!(rx.recv_timeout(Duration::from_secs(2)), Err(mpsc::RecvTimeoutError::Timeout)),
            None => handle.is_finished(),
        };
        if finished {
            let _ = handle.join();
        } else {
            log::warn!("VR viewer: the OpenXR runtime did not end the session in time");
        }
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The Vulkan objects the session renders with, destroyed in order when dropped. Declared
/// before the OpenXR session in [`run`], so the session (which uses the device) goes first.
struct Gpu {
    instance: ash::Instance,
    device: ash::Device,
    physical: vk::PhysicalDevice,
    memory: vk::PhysicalDeviceMemoryProperties,
    family: u32,
    queue: vk::Queue,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: every object was created from this device and instance, nothing else uses
        // them, and the device is idle before they go.
        unsafe {
            let _ = self.device.device_wait_idle();
            self.device.destroy_fence(self.fence, None);
            self.device.destroy_command_pool(self.pool, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

impl Gpu {
    fn memory_type(&self, bits: u32, flags: vk::MemoryPropertyFlags) -> Option<u32> {
        (0..self.memory.memory_type_count).find(|&i| bits & (1 << i) != 0 && self.memory.memory_types[i as usize].property_flags.contains(flags))
    }
}

/// The layer's swapchain and the staging buffer that fills it, for one image size.
struct Surface {
    device: ash::Device,
    swapchain: xr::Swapchain<xr::Vulkan>,
    images: Vec<vk::Image>,
    /// The guest's screen size this surface was made for.
    source: (u32, u32),
    /// The image's size: the source's, or smaller to fit the runtime's limit.
    width: u32,
    height: u32,
    rgba: bool,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    mapped: *mut u8,
    /// An image has been released once, so the layer has something to show.
    ready: bool,
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the buffer and its memory belong to this device; the upload that used them
        // waited for its fence, so the GPU is done with them.
        unsafe {
            self.device.unmap_memory(self.memory);
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
        }
    }
}

impl Surface {
    fn new(gpu: &Gpu, session: &xr::Session<xr::Vulkan>, format: vk::Format, source: (u32, u32), max: (u32, u32)) -> Result<Self, XrError> {
        let (width, height) = pixels::fit(source.0, source.1, max);
        let swapchain = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::TRANSFER_DST | xr::SwapchainUsageFlags::COLOR_ATTACHMENT | xr::SwapchainUsageFlags::SAMPLED,
                format: format.as_raw() as _,
                sample_count: 1,
                width,
                height,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .map_err(XrError::xr("creating the swapchain"))?;
        let images = swapchain.enumerate_images().map_err(XrError::xr("listing the swapchain's images"))?.into_iter().map(vk::Image::from_raw).collect();
        let size = u64::from(width) * u64::from(height) * 4;
        let device = &gpu.device;
        // SAFETY: plain object creation on a valid device; every object is owned by the
        // returned surface (or destroyed here when a later step fails).
        unsafe {
            let buffer = device
                .create_buffer(
                    &vk::BufferCreateInfo::default().size(size).usage(vk::BufferUsageFlags::TRANSFER_SRC).sharing_mode(vk::SharingMode::EXCLUSIVE),
                    None,
                )
                .map_err(XrError::vk("creating the staging buffer"))?;
            let req = device.get_buffer_memory_requirements(buffer);
            let Some(kind) = gpu.memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT) else {
                device.destroy_buffer(buffer, None);
                return Err(XrError::Unsupported("the GPU has no host-visible coherent memory".into()));
            };
            let memory = match device.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(kind), None) {
                Ok(m) => m,
                Err(e) => {
                    device.destroy_buffer(buffer, None);
                    return Err(XrError::vk("allocating the staging buffer")(e));
                }
            };
            let mapped = device
                .bind_buffer_memory(buffer, memory, 0)
                .and_then(|()| device.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty()))
                .map_err(|e| {
                    device.destroy_buffer(buffer, None);
                    device.free_memory(memory, None);
                    XrError::vk("mapping the staging buffer")(e)
                })?;
            Ok(Self {
                device: device.clone(),
                swapchain,
                images,
                source,
                width,
                height,
                rgba: pixels::is_rgba(format),
                buffer,
                memory,
                mapped: mapped.cast(),
                ready: false,
            })
        }
    }

    fn staging(&mut self) -> &mut [u8] {
        // SAFETY: `mapped` is the start of a live mapping of `width * height * 4` bytes that
        // only this surface touches, and the GPU is not reading it (uploads wait for their
        // fence before returning).
        unsafe { std::slice::from_raw_parts_mut(self.mapped, self.width as usize * self.height as usize * 4) }
    }

    /// Copies the staging buffer into the next swapchain image and releases it.
    fn upload(&mut self, gpu: &Gpu) -> Result<(), XrError> {
        let index = self.swapchain.acquire_image().map_err(XrError::xr("acquiring a swapchain image"))?;
        self.swapchain.wait_image(xr::Duration::INFINITE).map_err(XrError::xr("waiting for a swapchain image"))?;
        let Some(&image) = self.images.get(index as usize) else {
            let _ = self.swapchain.release_image();
            return Err(XrError::Unsupported(format!("the OpenXR runtime gave image {index} of {}", self.images.len())));
        };
        let range =
            vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 };
        let d = &gpu.device;
        // SAFETY: the command buffer, fence, queue and image are valid; the fence wait below
        // keeps the buffer and the command buffer from being reused while the GPU runs them.
        let result = unsafe {
            (|| -> Result<(), vk::Result> {
                d.reset_fences(&[gpu.fence])?;
                d.reset_command_buffer(gpu.cmd, vk::CommandBufferResetFlags::empty())?;
                d.begin_command_buffer(gpu.cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
                // The whole image is overwritten, so its old contents can go (UNDEFINED).
                let to_transfer = vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::empty())
                    .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(image)
                    .subresource_range(range);
                d.cmd_pipeline_barrier(
                    gpu.cmd,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[to_transfer],
                );
                let region = vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                    .image_extent(vk::Extent3D { width: self.width, height: self.height, depth: 1 });
                d.cmd_copy_buffer_to_image(gpu.cmd, self.buffer, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);
                // OpenXR expects a color swapchain image back in COLOR_ATTACHMENT_OPTIMAL.
                let to_present = to_transfer
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::SHADER_READ)
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
                d.cmd_pipeline_barrier(
                    gpu.cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[to_present],
                );
                d.end_command_buffer(gpu.cmd)?;
                d.queue_submit(gpu.queue, &[vk::SubmitInfo::default().command_buffers(&[gpu.cmd])], gpu.fence)?;
                d.wait_for_fences(&[gpu.fence], true, u64::MAX)
            })()
        };
        // Release even after a failure: a runtime waits for an acquired image to come back.
        let released = self.swapchain.release_image().map_err(XrError::xr("releasing a swapchain image"));
        result.map_err(XrError::vk("copying the screen to the headset"))?;
        released?;
        self.ready = true;
        Ok(())
    }
}

const VIEW_TYPE: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;

/// Creates the Vulkan instance and device the runtime asks for, through
/// XR_KHR_vulkan_enable2 (the runtime adds the extensions it needs and picks the GPU that
/// drives the headset).
fn create_gpu(xr_instance: &xr::Instance, system: xr::SystemId) -> Result<Gpu, XrError> {
    let reqs = xr_instance.graphics_requirements::<xr::Vulkan>(system).map_err(XrError::xr("reading the Vulkan requirements"))?;
    let target = xr::Version::new(1, 1, 0);
    if target < reqs.min_api_version_supported || target.major() > reqs.max_api_version_supported.major() {
        return Err(XrError::Unsupported(format!(
            "the OpenXR runtime needs Vulkan {} to {}.x, and the viewer uses 1.1",
            reqs.min_api_version_supported,
            reqs.max_api_version_supported.major()
        )));
    }
    // SAFETY: loading libvulkan.so.1, which must be a conforming Vulkan loader; the handles
    // below come from the runtime's own calls and are used as Vulkan requires.
    unsafe {
        let entry = ash::Entry::load().map_err(|e| XrError::Load { what: "Vulkan (libvulkan.so.1)", detail: e.to_string() })?;
        #[allow(clippy::missing_transmute_annotations)]
        let gipa = std::mem::transmute(entry.static_fn().get_instance_proc_addr);
        let app = vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 1, 0));
        let raw = xr_instance
            .create_vulkan_instance(system, gipa, &vk::InstanceCreateInfo::default().application_info(&app) as *const _ as *const _)
            .map_err(XrError::xr("creating the Vulkan instance"))?
            .map_err(|r| XrError::vk("creating the Vulkan instance")(vk::Result::from_raw(r)))?;
        let instance = ash::Instance::load(entry.static_fn(), vk::Instance::from_raw(raw as _));
        let fail = |instance: &ash::Instance, e: XrError| {
            instance.destroy_instance(None);
            e
        };
        let physical = match xr_instance.vulkan_graphics_device(system, instance.handle().as_raw() as _) {
            Ok(p) => vk::PhysicalDevice::from_raw(p as _),
            Err(e) => return Err(fail(&instance, XrError::xr("choosing the GPU")(e))),
        };
        if instance.get_physical_device_properties(physical).api_version < vk::make_api_version(0, 1, 1, 0) {
            return Err(fail(&instance, XrError::Unsupported("the headset's GPU has no Vulkan 1.1".into())));
        }
        let Some(family) = instance
            .get_physical_device_queue_family_properties(physical)
            .iter()
            .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .map(|i| i as u32)
        else {
            return Err(fail(&instance, XrError::Unsupported("the headset's GPU has no graphics queue".into())));
        };
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&[1.0])];
        let raw = match xr_instance.create_vulkan_device(
            system,
            gipa,
            physical.as_raw() as _,
            &vk::DeviceCreateInfo::default().queue_create_infos(&queues) as *const _ as *const _,
        ) {
            Ok(Ok(d)) => d,
            Ok(Err(r)) => return Err(fail(&instance, XrError::vk("creating the Vulkan device")(vk::Result::from_raw(r)))),
            Err(e) => return Err(fail(&instance, XrError::xr("creating the Vulkan device")(e))),
        };
        let device = ash::Device::load(instance.fp_v1_0(), vk::Device::from_raw(raw as _));
        let memory = instance.get_physical_device_memory_properties(physical);
        let queue = device.get_device_queue(family, 0);
        let objects = (|| -> Result<_, vk::Result> {
            let pool = device.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(family).flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )?;
            let cmd = match device.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(1)) {
                Ok(c) => c[0],
                Err(e) => {
                    device.destroy_command_pool(pool, None);
                    return Err(e);
                }
            };
            match device.create_fence(&vk::FenceCreateInfo::default(), None) {
                Ok(fence) => Ok((pool, cmd, fence)),
                Err(e) => {
                    device.destroy_command_pool(pool, None);
                    Err(e)
                }
            }
        })();
        let (pool, cmd, fence) = match objects {
            Ok(o) => o,
            Err(e) => {
                device.destroy_device(None);
                return Err(fail(&instance, XrError::vk("creating the command buffer")(e)));
            }
        };
        Ok(Gpu { instance, device, physical, memory, family, queue, pool, cmd, fence })
    }
}

/// The viewer's thread: OpenXR from loading to the end of the session.
fn run(shared: &Shared, source: &dyn FrameSource, app_name: &str, options: ViewerOptions) -> Result<(), XrError> {
    // SAFETY: loading libopenxr_loader.so.1, which must be a conforming OpenXR loader.
    let entry = unsafe { xr::Entry::load(&()) }.map_err(|e| XrError::Load { what: "the OpenXR loader (libopenxr_loader.so.1)", detail: e.to_string() })?;
    let available = entry.enumerate_extensions().map_err(|e| match e {
        xr::sys::Result::ERROR_RUNTIME_UNAVAILABLE => {
            XrError::Unsupported("no OpenXR runtime is set up: install Monado, WiVRn, ALVR or SteamVR and make it the active runtime".into())
        }
        e => XrError::xr("listing extensions")(e),
    })?;
    if !available.khr_vulkan_enable2 {
        return Err(XrError::Unsupported("the OpenXR runtime has no Vulkan support (XR_KHR_vulkan_enable2)".into()));
    }
    let mut extensions = xr::ExtensionSet::default();
    extensions.khr_vulkan_enable2 = true;
    let instance = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: app_name,
                application_version: 0,
                engine_name: "VirtualCUBE",
                engine_version: 0,
                api_version: xr::Version::new(1, 0, 0),
            },
            &extensions,
            &[],
            &(),
        )
        .map_err(|e| match e {
            xr::sys::Result::ERROR_RUNTIME_UNAVAILABLE | xr::sys::Result::ERROR_RUNTIME_FAILURE => {
                XrError::Unsupported("no OpenXR runtime is running (start Monado, WiVRn, ALVR or SteamVR and set it as the active runtime)".into())
            }
            e => XrError::xr("creating the instance")(e),
        })?;
    let system = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY).map_err(|e| match e {
        xr::sys::Result::ERROR_FORM_FACTOR_UNAVAILABLE => XrError::Unsupported("the headset is not connected".into()),
        e => XrError::xr("finding the headset")(e),
    })?;
    let props = instance.system_properties(system).map_err(XrError::xr("reading the headset's properties"))?;
    let max = (props.graphics_properties.max_swapchain_image_width, props.graphics_properties.max_swapchain_image_height);
    let blend = instance
        .enumerate_environment_blend_modes(system, VIEW_TYPE)
        .map_err(XrError::xr("listing blend modes"))?
        .first()
        .copied()
        .unwrap_or(xr::EnvironmentBlendMode::OPAQUE);

    // Dropped in reverse: the surface, the spaces and the session before the GPU.
    let gpu = create_gpu(&instance, system)?;
    // SAFETY: the handles are the live Vulkan objects of `gpu`, made for this system, and
    // the queue is used only from this thread.
    let (session, mut waiter, mut stream) = unsafe {
        instance.create_session::<xr::Vulkan>(
            system,
            &xr::vulkan::SessionCreateInfo {
                instance: gpu.instance.handle().as_raw() as _,
                physical_device: gpu.physical.as_raw() as _,
                device: gpu.device.handle().as_raw() as _,
                queue_family_index: gpu.family,
                queue_index: 0,
            },
        )
    }
    .map_err(XrError::xr("creating the session"))?;
    let local = session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY).map_err(XrError::xr("creating the room's space"))?;
    let view = session.create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY).map_err(XrError::xr("creating the head's space"))?;
    let formats = session.enumerate_swapchain_formats().map_err(XrError::xr("listing image formats"))?;
    let format = pixels::choose_format(&formats.iter().map(|&f| f as i64).collect::<Vec<_>>())
        .ok_or_else(|| XrError::Unsupported("the OpenXR runtime offers no 8-bit RGBA or BGRA image format".into()))?;

    let mut surface: Option<Surface> = None;
    let mut drawn_generation = u64::MAX;
    let mut quad: Option<xr::Posef> = None;
    let mut events = xr::EventDataBuffer::new();
    let mut running = false;
    let mut exit_requested: Option<Instant> = None;
    let mut lost: Option<&'static str> = None;

    'frames: loop {
        if shared.stop.load(Ordering::SeqCst) {
            match exit_requested {
                None => {
                    exit_requested = Some(Instant::now());
                    match session.request_exit() {
                        Ok(()) => {}
                        Err(xr::sys::Result::ERROR_SESSION_NOT_RUNNING) => break,
                        Err(e) => return Err(XrError::xr("ending the session")(e)),
                    }
                }
                // A runtime that never sends EXITING must not keep the thread forever.
                Some(at) if at.elapsed() > Duration::from_millis(1500) => break,
                Some(_) => {}
            }
        }

        while let Some(event) = instance.poll_event(&mut events).map_err(XrError::xr("reading events"))? {
            match event {
                xr::Event::SessionStateChanged(e) => match e.state() {
                    // Not begun again once the viewer is asked to stop.
                    xr::SessionState::READY if exit_requested.is_some() => break 'frames,
                    xr::SessionState::READY => {
                        session.begin(VIEW_TYPE).map_err(XrError::xr("beginning the session"))?;
                        running = true;
                        shared.set(ViewerState::Running { system: props.system_name.clone() });
                    }
                    xr::SessionState::STOPPING => {
                        session.end().map_err(XrError::xr("ending the session"))?;
                        running = false;
                        // The runtime paused the session (the headset was taken off or the
                        // runtime switched apps); it may become ready again.
                        if exit_requested.is_none() {
                            shared.set(ViewerState::Starting);
                        }
                    }
                    xr::SessionState::EXITING => break 'frames,
                    xr::SessionState::LOSS_PENDING => {
                        lost = Some("the OpenXR runtime lost the session (was the headset disconnected?)");
                        break 'frames;
                    }
                    _ => {}
                },
                xr::Event::InstanceLossPending(_) => {
                    lost = Some("the OpenXR runtime stopped");
                    break 'frames;
                }
                _ => {}
            }
        }

        if !running {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }

        let frame = waiter.wait().map_err(XrError::xr("waiting for a frame"))?;
        stream.begin().map_err(XrError::xr("beginning a frame"))?;
        if !frame.should_render {
            stream.end(frame.predicted_display_time, blend, &[]).map_err(XrError::xr("ending a frame"))?;
            continue;
        }

        // Place the screen once the head's pose is known.
        if quad.is_none() {
            let head = view.locate(&local, frame.predicted_display_time).map_err(XrError::xr("locating the head"))?;
            let valid = xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID;
            if head.location_flags.contains(valid) {
                quad = Some(pose::quad_pose(head.pose, options.distance_m, options.height_offset_m));
            }
        }

        // Copy the screen when it changed, making a new swapchain when its size did.
        let generation = source.generation();
        if generation != drawn_generation {
            // In one call when the size is the surface's; else the size is read, the surface
            // made for it, and the picture read again.
            let mut resized = None;
            let mut copied = false;
            for _ in 0..2 {
                if let Some(size) = resized.take() {
                    // The old swapchain goes before the new one is made.
                    drop(surface.take());
                    surface = Some(Surface::new(&gpu, &session, format, size, max)?);
                }
                let mut target = surface.as_mut();
                source.with_frame(&mut |w, h, px| {
                    if w == 0 || h == 0 || px.len() < w as usize * h as usize * 4 {
                        return;
                    }
                    match target.as_deref_mut() {
                        Some(s) if s.source == (w, h) => {
                            let (dw, dh, rgba) = (s.width, s.height, s.rgba);
                            pixels::convert(px, w, h, s.staging(), dw, dh, rgba);
                            copied = true;
                        }
                        _ => resized = Some((w, h)),
                    }
                });
                if resized.is_none() {
                    break;
                }
            }
            if copied && let Some(s) = surface.as_mut() {
                s.upload(&gpu)?;
            }
            // A size that changed again in between comes with the next generation.
            drawn_generation = generation;
        }

        let layer = match (&surface, quad) {
            (Some(s), Some(pose)) if s.ready => {
                let height_m = options.width_m * s.height as f32 / s.width as f32;
                Some(
                    xr::CompositionLayerQuad::new()
                        .space(&local)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(xr::SwapchainSubImage::new().swapchain(&s.swapchain).image_array_index(0).image_rect(xr::Rect2Di {
                            offset: xr::Offset2Di { x: 0, y: 0 },
                            extent: xr::Extent2Di { width: s.width as i32, height: s.height as i32 },
                        }))
                        .pose(pose)
                        .size(xr::Extent2Df { width: options.width_m, height: height_m }),
                )
            }
            _ => None,
        };
        match &layer {
            Some(layer) => stream.end(frame.predicted_display_time, blend, &[layer]),
            None => stream.end(frame.predicted_display_time, blend, &[]),
        }
        .map_err(XrError::xr("ending a frame"))?;
    }

    // Order: the surface (its swapchain and buffer), then the spaces and the session, then
    // the GPU, then the OpenXR instance.
    drop(surface);
    drop((view, local, stream, waiter, session));
    drop(gpu);
    drop(instance);
    match lost {
        Some(why) => Err(XrError::Unsupported(why.into())),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Blank;

    impl FrameSource for Blank {
        fn generation(&self) -> u64 {
            1
        }

        fn with_frame(&self, f: &mut dyn FnMut(u32, u32, &[u8])) {
            f(2, 2, &[0; 16]);
        }
    }

    /// Starts a viewer against whatever OpenXR the host has and prints how it ends. Without
    /// a headset it must stop with an error rather than hang or panic.
    #[test]
    #[ignore = "uses the host's OpenXR runtime"]
    fn smoke() {
        let viewer = Viewer::start(Arc::new(Blank), "vcube-xr test", ViewerOptions::default());
        let deadline = Instant::now() + Duration::from_secs(10);
        while viewer.state() == ViewerState::Starting && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("state: {:?}", viewer.state());
        viewer.stop();
        assert!(matches!(viewer.state(), ViewerState::Stopped { .. }));
    }
}
