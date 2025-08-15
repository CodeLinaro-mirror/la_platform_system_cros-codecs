use thiserror::Error;

use vulkano::{
    device::DeviceCreationError, instance::InstanceCreationError, LoadingError, OomError,
    VulkanError as VulkanoError,
};

pub mod image_processor;

#[derive(Error, Debug)]
pub enum VulkanError {
    /// Error during Vulkan instance creation.
    #[error("Vulkan Instance creation failed: {0}")]
    InstanceCreation(#[from] InstanceCreationError),
    /// Error during Vulkan library loading.
    #[error("Vulkan library loading failed: {0}")]
    LibraryLoading(#[from] LoadingError),
    /// No physical device found.
    #[error("No physical device found.")]
    NoPhysicalDeviceFound,
    #[error("Failed to create logical device: {0}")]
    DeviceCreation(#[from] DeviceCreationError),
    /// Error during device enumeration.
    #[error("Failed to enumerate physical devices: {0}")]
    DeviceEnumeration(VulkanoError),
    /// Queue creation failed.
    #[error("Failed to create device queue.")]
    QueueCreationError,
    /// Out of memory.
    #[error("Out of memory: {0}")]
    OutOfMemory(#[from] OomError),
}

const DEFAULT_LIBRARY_PATH: &str = "libvulkan.so";
