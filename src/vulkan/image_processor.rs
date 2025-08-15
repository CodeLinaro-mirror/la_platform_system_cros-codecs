use crate::vulkan::{VulkanError, DEFAULT_LIBRARY_PATH};

use log::debug;
use std::path::Path;
use std::sync::Arc;

use vulkano::{
    device::physical::{PhysicalDevice, PhysicalDeviceType},
    device::{Device, DeviceCreateInfo, DeviceExtensions, Queue, QueueCreateInfo, QueueFlags},
    instance::{Instance, InstanceCreateInfo, InstanceExtensions},
    library::{DynamicLibraryLoader, VulkanLibrary},
};

pub struct ImageProcessor {
    #[allow(dead_code)]
    instance: Arc<Instance>,
    pub device: Arc<Device>,
    pub queue: Arc<Queue>,
}

impl ImageProcessor {
    pub fn new(instance: Arc<Instance>) -> Result<ImageProcessor, VulkanError> {
        let (device, queue) = Self::create_logical_device_and_queue(&instance)?;
        Ok(ImageProcessor { instance, device, queue })
    }

    pub fn initialize_vulkan_instance() -> Result<Arc<Instance>, VulkanError> {
        let library = {
            // SAFETY: "libvulkan.so" is the default Vulkan library path on Android.
            let loader = unsafe { DynamicLibraryLoader::new(Path::new(DEFAULT_LIBRARY_PATH))? };
            VulkanLibrary::with_loader(loader)?
        };
        debug!("Loaded Vulkan library: {}.", library.api_version());

        let mut enabled_extensions =
            InstanceExtensions { khr_surface: true, ..InstanceExtensions::empty() };

        const VALIDATION_LAYER_NAME: &str = "VK_LAYER_KHRONOS_validation";
        let mut enabled_layers = vec![];
        if library.layer_properties()?.any(|l| l.name() == VALIDATION_LAYER_NAME) {
            enabled_layers.push(VALIDATION_LAYER_NAME.to_string());
            enabled_extensions.ext_debug_utils = true;
        }

        let instance = Instance::new(
            library,
            InstanceCreateInfo { enabled_extensions, enabled_layers, ..Default::default() },
        )?;

        debug!("Created Vulkan instance with api version {}.", instance.api_version());
        Ok(instance)
    }

    fn select_physical_device(
        instance: &Arc<Instance>,
    ) -> Result<(Arc<PhysicalDevice>, u32), VulkanError> {
        instance
            .enumerate_physical_devices()
            .map_err(VulkanError::DeviceEnumeration)?
            .filter_map(|p| {
                // Find a queue family that supports graphics operations.
                p.queue_family_properties()
                    .iter()
                    .position(|q| q.queue_flags.contains(QueueFlags::GRAPHICS))
                    .map(|i| (p, i as u32))
            })
            .min_by_key(|(p, _)| {
                // Score devices by type, preferring discrete GPUs.
                match p.properties().device_type {
                    PhysicalDeviceType::DiscreteGpu => 0,
                    PhysicalDeviceType::IntegratedGpu => 1,
                    PhysicalDeviceType::VirtualGpu => 2,
                    PhysicalDeviceType::Cpu => 3,
                    PhysicalDeviceType::Other => 4,
                    _ => 5,
                }
            })
            .ok_or(VulkanError::NoPhysicalDeviceFound)
    }

    fn create_logical_device_and_queue(
        instance: &Arc<Instance>,
    ) -> Result<(Arc<Device>, Arc<Queue>), VulkanError> {
        let (physical_device, queue_family_index) = Self::select_physical_device(instance)?;
        debug!(
            "Selected physical device: {} (type: {:?})",
            physical_device.properties().device_name,
            physical_device.properties().device_type
        );

        let queue_create_infos = vec![QueueCreateInfo { queue_family_index, ..Default::default() }];

        let enabled_extensions = DeviceExtensions {
            // Required for importing DMA-BUF buffers into Vulkan.
            ext_external_memory_dma_buf: true,
            // Required for importing DRM modifiers into Vulkan.
            ext_image_drm_format_modifier: true,
            // Required for importing Android AHardwareBuffers into Vulkan.
            ext_queue_family_foreign: true,
            // Required for synchronization mechanisms.
            khr_external_semaphore: true,
            khr_external_semaphore_fd: true,
            // Required for DMA-BUF buffers from Android.
            khr_external_memory: true,
            khr_external_memory_fd: true,
            ..Default::default()
        };

        let device_info =
            DeviceCreateInfo { enabled_extensions, queue_create_infos, ..Default::default() };

        let (device, mut queue_iterator) = Device::new(physical_device.clone(), device_info)
            .map_err(VulkanError::DeviceCreation)?;

        let queue = queue_iterator.next().ok_or(VulkanError::QueueCreationError)?;
        Ok((device, queue))
    }
}

// Device tests require Vulkan to be available.
#[cfg(test)]
mod tests {
    use super::*;

    // Helper function to initialize Vulkan instance for tests,
    // returning None if the Vulkan library is not available on device.
    fn try_initialize_vulkan_instance_for_test() -> Option<Arc<Instance>> {
        match ImageProcessor::initialize_vulkan_instance() {
            Ok(inst) => Some(inst),
            Err(VulkanError::LibraryLoading(_)) => {
                println!("Skipping test: Vulkan library not available.");
                None
            }
            Err(e) => {
                panic!("Failed to initialize Vulkan Instance: {:?}", e);
            }
        }
    }

    #[test]
    fn image_processor_initialization() {
        let Some(instance) = try_initialize_vulkan_instance_for_test() else {
            return; // Test skipped
        };
        let result = ImageProcessor::new(instance);
        assert!(result.is_ok(), "Failed to create ImageProcessor: {:?}.", result.err());
    }
}
