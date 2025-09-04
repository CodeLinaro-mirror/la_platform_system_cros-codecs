// Copyright 2025 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::collections::HashMap;
use std::mem::size_of;
use std::rc::Rc;

use libva::{
    Context, Display, MappedProtectedSessionExecuteBuffer, ProtectedSession, VAConfigAttrib,
    VAEncryptionParameters, VAEntrypoint, VAProfile, VaError,
};
use thiserror::Error;
use zerocopy::{Immutable, IntoBytes};

use crate::decoder::stateless::StatelessBackendError;
use crate::utils;
use crate::CryptoInfo;
use crate::EncryptionScheme;
use crate::EncryptionSubsample;

/// Error returned by ProtectedSessionWrapper and ProtectedSessionManager.
#[derive(Debug, Error)]
pub enum ProtectedSessionError {
    #[error("invalid argument")]
    InvalidArgument(String),
    #[error("invalid state")]
    InvalidState(String),
    #[error("libva error")]
    VaError(libva::VaError),
    #[error("other error")]
    Other(String),
}

impl From<libva::VaError> for ProtectedSessionError {
    fn from(error: libva::VaError) -> Self {
        ProtectedSessionError::VaError(error)
    }
}

impl From<ProtectedSessionError> for StatelessBackendError {
    fn from(error: ProtectedSessionError) -> Self {
        Self::Other(anyhow::Error::new(error))
    }
}

/// Result type returned by methods of ProtectedSessionWrapper and ProtectedSessionManager.
pub type ProtectedSessionResult<T> = Result<T, ProtectedSessionError>;

/// A wrapper around `libva::ProtectedSession` that also keeps track of the `Display` and `Context`
/// that it is associated with. This struct provides utility functions for the VA-API protected
/// session.
pub struct ProtectedSessionWrapper {
    display: Rc<Display>,
    context: Rc<Context>,

    protected_session: ProtectedSession,
    hw_identifier: Vec<u8>,
}

impl ProtectedSessionWrapper {
    pub fn new(
        display: Rc<Display>,
        context: Rc<Context>,
        encryption_scheme: EncryptionScheme,
    ) -> ProtectedSessionResult<Self> {
        if !encryption_scheme.is_encrypted() {
            return Err(ProtectedSessionError::InvalidArgument(
                "Cannot create protected session for unencrypted stream.".to_string(),
            ));
        }

        let config = display.create_config(
            vec![
                VAConfigAttrib {
                    type_: libva::VAConfigAttribType::VAConfigAttribProtectedContentUsage,
                    value: libva::VA_PC_USAGE_WIDEVINE,
                },
                VAConfigAttrib {
                    type_: libva::VAConfigAttribType::VAConfigAttribProtectedContentCipherAlgorithm,
                    value: libva::VA_PC_CIPHER_AES,
                },
                VAConfigAttrib {
                    type_: libva::VAConfigAttribType::VAConfigAttribProtectedContentCipherBlockSize,
                    value: libva::VA_PC_BLOCK_SIZE_128,
                },
                VAConfigAttrib {
                    type_: libva::VAConfigAttribType::VAConfigAttribProtectedContentCipherMode,
                    value: if encryption_scheme == EncryptionScheme::AesCbc {
                        libva::VA_ENCRYPTION_TYPE_SUBSAMPLE_CBC
                    } else {
                        libva::VA_ENCRYPTION_TYPE_SUBSAMPLE_CTR
                    },
                },
            ],
            VAProfile::VAProfileProtected,
            VAEntrypoint::VAEntrypointProtectedContent,
        )?;

        let mut protected_session = display.create_protected_session(&config)?;

        protected_session.attach(&context)?;

        const HW_CONFIG_DATA_MAX_SIZE: usize = 64; // This is not exact size but larger enough.

        // TODO(b/440393831): Replace "3" with
        // libva::_VA_TEE_EXEC_EXT_FUNCTION_ID_VA_TEE_EXEC_TEE_FUNCID_GET_VIDEO_POLICY_INFO
        // if it's defined in header.
        const GET_POLICY_INFO_FUNCTION_ID: u32 = 3;
        let hw_config_data = Self::execute_internal(
            &mut protected_session,
            GET_POLICY_INFO_FUNCTION_ID,
            &[],
            HW_CONFIG_DATA_MAX_SIZE,
        )?;

        const HW_IDENTIFIER_MAX_SIZE: usize = 64; // This is not exact size but larger enough.

        const HW_UPDATE_FUNCTION_ID: u32 =
            libva::_VA_TEE_EXEC_EXT_FUNCTION_ID_VA_TEE_EXEC_TEE_FUNCID_HW_UPDATE as u32;
        let hw_identifier = Self::execute_internal(
            &mut protected_session,
            HW_UPDATE_FUNCTION_ID,
            &hw_config_data,
            HW_IDENTIFIER_MAX_SIZE,
        )?;
        if hw_identifier.is_empty() {
            return Err(ProtectedSessionError::Other("Hw identifier is empty.".to_string()));
        }

        Ok(Self { display, context, protected_session, hw_identifier })
    }

    /// A helper function to execute a protected session function.
    /// * `function_id` - The ID of the function to execute.
    /// * `input` - The input data for the function.
    /// * `output_max_size` - The maximum size of the output data.
    /// Returns a `Result` containing the output data as a `Vec<u8>` on success,
    /// or `ProtectedSessionError` on failure.
    fn execute_internal(
        protected_session: &mut ProtectedSession,
        function_id: u32,
        input: &[u8],
        output_max_size: usize,
    ) -> ProtectedSessionResult<Vec<u8>> {
        let mut output_buf = vec![0u8; output_max_size];
        let input_buffer =
            libva::ProtectedSessionBuffer::new(input.len() as u32, input.len() as u32, &input);
        let output_buffer = libva::ProtectedSessionBuffer::new(
            output_buf.len() as u32,
            output_buf.len() as u32,
            &output_buf,
        );

        let execute_buffer =
            protected_session.create_execute_buffer(function_id, input_buffer, output_buffer, 0)?;
        protected_session.execute(&execute_buffer)?;
        // TODO(b/438752040): Shall we check vaProtectedSessionExecuteBuffer.status?
        let mapped_execute_buffer = execute_buffer.map()?;
        let output = mapped_execute_buffer.get_output().to_vec();
        Ok(output)
    }

    /// Wrapper function of `execution_internal()` for others to call `execute()`.
    pub(crate) fn execute(
        &mut self,
        function_id: u32,
        input: &[u8],
        output_max_size: usize,
    ) -> ProtectedSessionResult<Vec<u8>> {
        Self::execute_internal(&mut self.protected_session, function_id, input, output_max_size)
    }

    /// Detach the existing context and attach the given context.
    pub(crate) fn replace_context(&mut self, context: Rc<Context>) -> ProtectedSessionResult<()> {
        self.protected_session.detach()?;
        Ok(self.protected_session.attach(&context)?)
    }

    pub(crate) fn is_session_alive(&mut self) -> ProtectedSessionResult<bool> {
        const SESSION_ALIVE_OUTPUT_MAX_SIZE: usize = 1;
        const IS_SESSION_ALIVE_FUNCTION_ID: u32 =
            libva::_VA_TEE_EXEC_EXT_FUNCTION_ID_VA_TEE_EXEC_TEE_FUNCID_IS_SESSION_ALIVE as u32;
        let execute_result =
            self.execute(IS_SESSION_ALIVE_FUNCTION_ID, &[], SESSION_ALIVE_OUTPUT_MAX_SIZE)?;

        Ok(execute_result[0] > 0)
    }

    pub(crate) fn hw_identifier(&self) -> &Vec<u8> {
        &self.hw_identifier
    }
}

/// Manages the VA-API protected session.
/// This struct is responsible for creating and managing the `ProtectedSessionWrapper`,
/// filling the encryption parameters, and managing key data for the protected session.
pub struct ProtectedSessionManager {
    protected_session_wrapper: ProtectedSessionWrapper,
    encryption_scheme: EncryptionScheme,

    // The table from the key id to wrapped key blob.
    key_data_map: HashMap<[u8; 16], Vec<u8>>,

    // `encryption_params` references the pointer to `encryption_segments``.
    // Therefore, `encryption_segments` must not be invalidated until processing
    // using `encryption_params` is compelete.
    encryption_params: Option<libva::VAEncryptionParameters>,
    encryption_segments: Vec<libva::VAEncryptionSegmentInfo>,
}

pub type ProtectedSessionManagerResult<T> = Result<T, ProtectedSessionManager>;

impl ProtectedSessionManager {
    pub fn new(
        display: Rc<Display>,
        context: Rc<Context>,
        encryption_scheme: EncryptionScheme,
    ) -> ProtectedSessionResult<Self> {
        Ok(Self {
            protected_session_wrapper: ProtectedSessionWrapper::new(
                display,
                context,
                encryption_scheme,
            )?,
            encryption_scheme,
            key_data_map: HashMap::new(),
            encryption_params: None,
            encryption_segments: Vec::new(),
        })
    }

    /// Takes `encryption_params`. This is invoked right before submitting
    /// the current frame to VA-API driver.
    pub fn take_encryption_params(&mut self) -> Option<libva::VAEncryptionParameters> {
        self.encryption_params.take()
    }

    pub(crate) fn replace_context(&mut self, context: Rc<Context>) -> ProtectedSessionResult<()> {
        self.protected_session_wrapper.replace_context(context)
    }

    pub(crate) fn is_session_alive(&mut self) -> ProtectedSessionResult<bool> {
        self.protected_session_wrapper.is_session_alive()
    }

    /// Updates the encryption parameters for the current frame with a current slice or frame.
    /// This function is called for each slice in H264 and H265, and only once with the
    /// frame in VP9 and AV1
    pub fn update_encryption_params(
        &mut self,
        crypto_info: &CryptoInfo,
        key_handle: &Vec<u8>,
        frame_size: usize,
        current_subsamples: &[EncryptionSubsample],
    ) -> ProtectedSessionResult<()> {
        // TODO(b/441790118): |full_sample| needs to be false for H264 encrypted slice header
        // parsing in CENCv1.
        let full_sample: bool = false;

        if self.encryption_scheme != crypto_info.scheme {
            return Err(ProtectedSessionError::InvalidState(format!(
                "Encryption scheme mismatch. Expected {:?}, got {:?}",
                self.encryption_scheme, crypto_info.scheme
            )));
        }
        if self.encryption_params.is_none() {
            // The first slice for the picture.
            self.encryption_params = Some(libva::VAEncryptionParameters::default());
            // Clear the segments used for the previous `encryption_params`.
            self.encryption_segments.clear();
        }

        let wrapped_key_data = self.get_key_data(crypto_info.key_id, &key_handle)?;

        let mut crypto_params = self.encryption_params.as_mut().unwrap();

        // For multi-slice case, we need to accumulate the offsets.
        let mut offset = 0;
        for &segment in &self.encryption_segments {
            offset += segment.segment_length as usize;
        }

        crypto_params.wrapped_decrypt_blob.copy_from_slice(&wrapped_key_data);
        crypto_params.key_blob_size = wrapped_key_data.len() as u32;

        // If the pattern has no skip blocks, which means the entire thing is
        // encrypted, then don't specify a pattern at all as Intel's implementation
        // does not expect that.
        if let Some(p) = crypto_info.pattern {
            if p.skip_blocks > 0 {
                crypto_params.blocks_stripe_encrypted = p.encrypt_blocks;
                crypto_params.blocks_stripe_clear = p.skip_blocks;
            }
        }

        crypto_params.encryption_type = match crypto_info.scheme {
            EncryptionScheme::AesCtr => match full_sample {
                true => libva::VA_ENCRYPTION_TYPE_FULLSAMPLE_CTR,
                false => libva::VA_ENCRYPTION_TYPE_SUBSAMPLE_CTR,
            },
            EncryptionScheme::AesCbc => match full_sample {
                true => libva::VA_ENCRYPTION_TYPE_FULLSAMPLE_CBC,
                false => libva::VA_ENCRYPTION_TYPE_SUBSAMPLE_CBC,
            },
            _ => {
                return Err(ProtectedSessionError::InvalidArgument(
                    "Unsupported encryption scheme".to_string(),
                ))
            }
        };

        // update_encryption_param() is called for each slice in H264 and H265. However, the values
        // filled above are not dependent on slice. Therefore, if we fill them in the first slice,
        // we don't need to fill any more.

        // Hereafter is the actually necessary code for each slice.

        if current_subsamples.is_empty()
            || (current_subsamples.len() == 1 && current_subsamples[0].encrypted_bytes == 0)
        {
            // We still need to specify the crypto params to the driver for some reason
            // and indicate the entire content is clear.
            let mut segment_info = libva::VAEncryptionSegmentInfo {
                segment_start_offset: offset as u32,
                segment_length: frame_size as u32,
                init_byte_length: frame_size as u32,
                ..Default::default()
            };
            segment_info.aes_cbc_iv_or_ctr.copy_from_slice(&crypto_info.iv);

            self.encryption_segments.push(segment_info);
            crypto_params.segment_info = self.encryption_segments.as_ptr() as *mut _;
            crypto_params.num_segments = self.encryption_segments.len() as u32;
            return Ok(());
        }

        let mut next_subsample_iv = crypto_info.iv.clone();
        let mut total_encrypted_size = 0;
        for &subsample in current_subsamples {
            let subsample_length = subsample.clear_bytes + subsample.encrypted_bytes;
            let mut segment_info = libva::VAEncryptionSegmentInfo {
                segment_start_offset: offset as u32,
                segment_length: subsample_length as u32,
                init_byte_length: subsample.clear_bytes as u32,
                ..Default::default()
            };
            segment_info.aes_cbc_iv_or_ctr.copy_from_slice(&next_subsample_iv);
            if (crypto_info.scheme == EncryptionScheme::AesCtr) {
                // Note: The following code for a sub-sample which is not aligned by the block size
                // is for H264 and H265. Each subsample must be aligned by the block size in VP9
                // and AV1.
                // VP9: https://www.webmproject.org/vp9/mp4/#common-encryption
                // AV1: https://aomediacodec.github.io/av1-isobmff/#subsample-encryption
                const BLOCK_SIZE: usize = 16;
                total_encrypted_size += subsample.encrypted_bytes;
                let total_num_blocks = total_encrypted_size / BLOCK_SIZE;
                next_subsample_iv =
                    utils::increment_iv(crypto_info.iv.clone(), total_num_blocks as u64);
            }

            offset += subsample_length;

            self.encryption_segments.push(segment_info);
        }
        if !self.encryption_segments.is_empty() {
            crypto_params.segment_info = self.encryption_segments.as_ptr() as *mut _;
            crypto_params.num_segments = self.encryption_segments.len() as u32;
        }

        Ok(())
    }

    /// Retrieves the wrapped key blob for the given key ID and key handle (session id).
    /// If the key data is already cached, it returns the cached data. Otherwise, it
    /// calls the protected session to get the key data and caches it.
    fn get_key_data(
        &mut self,
        key_id: [u8; 16],
        key_handle: &Vec<u8>,
    ) -> ProtectedSessionResult<Vec<u8>> {
        let hw_identifier = self.protected_session_wrapper.hw_identifier();
        if let Some(wrapped_key_blob) = self.key_data_map.get(&key_id) {
            // TODO(b/433520841): See if |key_handle| can be changed while encryption scheme
            // is the same and handle protected session re-creation.
            return Ok(wrapped_key_blob.clone());
        }

        #[repr(C)]
        #[derive(Debug, Immutable, IntoBytes)]
        struct GetKeyDataInput {
            session_id: u32,
            app_id: u32,
            key_id_size: usize,
            key_id: [u8; 128],
        };
        let mut key_id_array = [0u8; 128];
        key_id_array.copy_from_slice(&key_id);
        let get_key_data_input = GetKeyDataInput {
            session_id: u32::from_be_bytes(key_handle.to_vec().try_into().map_err(|_| {
                ProtectedSessionError::InvalidArgument(
                    "Invalid key handle, not 32-bits.".to_string(),
                )
            })?),
            app_id: hw_identifier[0] as u32, // app id is hw_identifier's first element.
            key_id_size: key_id.len(),
            key_id: key_id_array,
        };
        let get_key_data_input_blob = get_key_data_input.as_bytes();

        // TODO(b/440393831): Remove in favor of libva _VA_TEE_EXEC_EXT_FUNCTION_ID if it's defined in
        // header.
        const GET_KEY_DATA_FUNCTION_ID: u32 = 3;

        const WRAPPED_KEY_BLOB_MAX_SIZE: usize = 64; // This is not exact size but larger enough.
        let wrapped_key_blob = self.protected_session_wrapper.execute(
            GET_KEY_DATA_FUNCTION_ID,
            &get_key_data_input_blob,
            WRAPPED_KEY_BLOB_MAX_SIZE,
        )?;

        self.key_data_map.insert(key_id, wrapped_key_blob.clone());
        Ok(wrapped_key_blob)
    }
}
