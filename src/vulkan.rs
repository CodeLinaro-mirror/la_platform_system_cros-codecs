use thiserror::Error;

use vulkano::{
    instance::InstanceCreationError, LoadingError, OomError, VulkanError as VulkanoError,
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
    /// Out of memory.
    #[error("Out of memory: {0}")]
    OutOfMemory(#[from] OomError),
}

const DEFAULT_LIBRARY_PATH: &str = "libvulkan.so";
