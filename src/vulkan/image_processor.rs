use crate::vulkan::{VulkanError, DEFAULT_LIBRARY_PATH};

use log::debug;
use std::path::Path;
use std::sync::Arc;

use vulkano::{
    instance::{Instance, InstanceCreateInfo, InstanceExtensions},
    library::{DynamicLibraryLoader, VulkanLibrary},
};

pub struct ImageProcessor {
    #[allow(dead_code)]
    instance: Arc<Instance>,
}

impl ImageProcessor {
    pub fn new(instance: Arc<Instance>) -> Result<ImageProcessor, VulkanError> {
        Ok(ImageProcessor { instance })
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
