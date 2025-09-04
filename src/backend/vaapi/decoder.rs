// Copyright 2023 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::anyhow;
use anyhow::Context as AnyhowContext;
use libva::{
    Buffer, Context, Display, Picture, PictureEnd, PictureNew, PictureSync, Surface,
    SurfaceMemoryDescriptor, VaError,
};

#[cfg(feature = "intel-protected-content")]
use crate::backend::vaapi::protected_session_manager::ProtectedSessionManager;
use crate::decoder::stateless::StatelessBackendError;
use crate::decoder::stateless::StatelessBackendResult;
use crate::decoder::stateless::StatelessCodec;
use crate::decoder::stateless::StatelessDecoderBackend;
use crate::decoder::stateless::StatelessDecoderBackendPicture;
use crate::decoder::DecodedHandle as DecodedHandleTrait;
use crate::decoder::StreamInfo;
use crate::video_frame::VideoFrame;
use crate::ColorPrimaries;
use crate::ColorRange;
use crate::CryptoInfo;
use crate::DecodedFormat;
use crate::EncryptionScheme;
use crate::EncryptionSubsample;
use crate::MatrixCoefficients;
use crate::Rect;
use crate::Resolution;
use crate::TransferFunction;

/// A decoded frame handle.
pub(crate) type DecodedHandle<V> = Rc<RefCell<VaapiDecodedHandle<V>>>;

/// Gets the VASurfaceID for the given `picture`.
pub(crate) fn va_surface_id<V: VideoFrame>(
    handle: &Option<DecodedHandle<V>>,
) -> libva::VASurfaceID {
    match handle {
        None => libva::VA_INVALID_SURFACE,
        Some(handle) => handle.borrow().surface().id(),
    }
}

impl<V: VideoFrame> DecodedHandleTrait for DecodedHandle<V> {
    type Frame = V;

    fn video_frame(&self) -> Arc<Self::Frame> {
        self.borrow().backing_frame.clone()
    }

    fn coded_resolution(&self) -> Resolution {
        self.borrow().surface().size().into()
    }

    fn display_rect(&self) -> Rect {
        self.borrow().display_rect
    }

    fn timestamp(&self) -> u64 {
        self.borrow().timestamp()
    }

    fn is_ready(&self) -> bool {
        self.borrow().state.is_ready().unwrap_or(true)
    }

    fn sync(&self) -> anyhow::Result<()> {
        self.borrow_mut().sync().context("while syncing picture")?;

        Ok(())
    }
}

/// A trait for providing the basic information needed to setup libva for decoding.
pub(crate) trait VaStreamInfo {
    /// Returns the VA profile of the stream.
    fn va_profile(&self) -> anyhow::Result<i32>;
    /// Returns the RT format of the stream.
    #[allow(dead_code)]
    fn rt_format(&self) -> anyhow::Result<u32>;
    /// Returns the minimum number of surfaces required to decode the stream.
    fn min_num_surfaces(&self) -> usize;
    /// Returns the coded size of the surfaces required to decode the stream.
    fn coded_size(&self) -> Resolution;
    /// Returns the visible rectangle within the coded size for the stream.
    fn visible_rect(&self) -> Rect;
    /// Returns the bit depth of the stream.
    fn bit_depth(&self) -> usize;
    /// The following are used for exposing color aspect information for the stream.
    fn range(&self) -> ColorRange;
    fn primaries(&self) -> ColorPrimaries;
    fn transfer(&self) -> TransferFunction;
    fn matrix(&self) -> MatrixCoefficients;
}

/// Rendering state of a VA picture.
enum PictureState<M: SurfaceMemoryDescriptor> {
    Ready(Picture<PictureSync, Surface<M>>),
    Pending(Picture<PictureEnd, Surface<M>>),
    ShowExisting(Picture<PictureNew, Surface<M>>),
    FilmGrain(Rc<Surface<M>>, u64),
    // Only set in sync when we take ownership of the VA picture.
    Invalid,
}

impl<M: SurfaceMemoryDescriptor> PictureState<M> {
    /// Make sure that all pending operations on the picture have completed.
    fn sync(&mut self) -> Result<(), VaError> {
        let res;

        (*self, res) = match std::mem::replace(self, PictureState::Invalid) {
            // The backing frame is the same as a picture that was already sync'd(), so we should
            // be ok.
            state @ PictureState::ShowExisting(_) => (state, Ok(())),
            state @ PictureState::Ready(_) => (state, Ok(())),
            PictureState::Pending(picture) => match picture.sync() {
                Ok(picture) => (PictureState::Ready(picture), Ok(())),
                Err((e, picture)) => (PictureState::Pending(picture), Err(e)),
            },
            PictureState::FilmGrain(surface, timestamp) => {
                let res = surface.sync();
                (PictureState::FilmGrain(surface, timestamp), res)
            }

            PictureState::Invalid => unreachable!(),
        };

        res
    }

    fn surface(&self) -> &Surface<M> {
        match self {
            PictureState::Ready(picture) => picture.surface(),
            PictureState::Pending(picture) => picture.surface(),
            PictureState::ShowExisting(picture) => picture.surface(),
            PictureState::FilmGrain(surface, _) => surface,
            PictureState::Invalid => unreachable!(),
        }
    }

    fn timestamp(&self) -> u64 {
        match self {
            PictureState::Ready(picture) => picture.timestamp(),
            PictureState::Pending(picture) => picture.timestamp(),
            PictureState::ShowExisting(picture) => picture.timestamp(),
            PictureState::FilmGrain(_, timestamp) => *timestamp,
            PictureState::Invalid => unreachable!(),
        }
    }

    fn is_ready(&self) -> Result<bool, VaError> {
        match self {
            PictureState::Ready(_) | PictureState::ShowExisting(_) => Ok(true),
            PictureState::Pending(picture) => picture
                .surface()
                .query_status()
                .map(|s| s == libva::VASurfaceStatus::VASurfaceReady),
            PictureState::FilmGrain(surface, _) => {
                surface.query_status().map(|s| s == libva::VASurfaceStatus::VASurfaceReady)
            }
            PictureState::Invalid => unreachable!(),
        }
    }

    fn new_from_same_surface(&self, timestamp: u64) -> Picture<PictureNew, Surface<M>> {
        match &self {
            PictureState::ShowExisting(picture) => {
                Picture::new_from_same_surface(timestamp, picture)
            }
            PictureState::Ready(picture) => Picture::new_from_same_surface(timestamp, picture),
            PictureState::Pending(picture) => Picture::new_from_same_surface(timestamp, picture),
            PictureState::FilmGrain(_, _) | PictureState::Invalid => unreachable!(),
        }
    }
}

/// VA-API backend handle.
///
/// This includes the VA picture which can be pending rendering or complete, as well as useful
/// meta-information.
pub struct VaapiDecodedHandle<V: VideoFrame> {
    backing_frame: Arc<V>,
    state: PictureState<<V as VideoFrame>::MemDescriptor>,
    /// Actual visible rectangle in the decoded buffer.
    display_rect: Rect,
}

impl<V: VideoFrame> VaapiDecodedHandle<V> {
    /// Creates a new pending handle on `surface_id`.
    fn new(picture: VaapiPicture<V>, display_rect: Rect) -> anyhow::Result<Self> {
        let backing_frame = picture.backing_frame;
        let picture = picture.picture.begin().context("picture.begin()")?;
        let picture = picture.render().context("picture.render()")?;
        let picture = picture.end().context("picture.end()")?;
        Ok(Self {
            backing_frame: backing_frame,
            state: PictureState::Pending(picture),
            display_rect,
        })
    }

    fn sync(&mut self) -> Result<(), VaError> {
        self.state.sync()
    }

    /// Creates a new picture from the surface backing the current one. Useful for interlaced
    /// decoding.
    pub(crate) fn new_picture_from_same_surface(&self, timestamp: u64) -> VaapiPicture<V> {
        VaapiPicture {
            picture: self.state.new_from_same_surface(timestamp),
            backing_frame: self.backing_frame.clone(),
        }
    }

    /// Similar to above function, but produces a VaapiDecodedHandle. Useful for AV1 and VP9
    /// "show_existing_frame=true" feature.
    pub(crate) fn new_handle_from_same_surface(&self, timestamp: u64) -> anyhow::Result<Self> {
        Ok(Self {
            backing_frame: self.backing_frame.clone(),
            state: if let PictureState::FilmGrain(surface, _) = &self.state {
                PictureState::FilmGrain(surface.clone(), timestamp)
            } else {
                PictureState::ShowExisting(self.state.new_from_same_surface(timestamp))
            },
            display_rect: self.display_rect.clone(),
        })
    }

    pub(crate) fn surface(&self) -> &Surface<<V as VideoFrame>::MemDescriptor> {
        self.state.surface()
    }

    /// Returns the timestamp of this handle.
    fn timestamp(&self) -> u64 {
        self.state.timestamp()
    }
}

pub struct VaapiBackend<V: VideoFrame> {
    pub display: Rc<Display>,
    pub context: Rc<Context>,
    stream_info: StreamInfo,

    // Variables used only in protected content playback.
    #[cfg(feature = "intel-protected-content")]
    protected_session_manager: Option<ProtectedSessionManager>,

    // TODO: We should try to support context reuse
    _supports_context_reuse: bool,
    _phantom_data: PhantomData<V>,
}

impl<V: VideoFrame> VaapiBackend<V> {
    pub(crate) fn new(display: Rc<libva::Display>, supports_context_reuse: bool) -> Self {
        let init_stream_info = StreamInfo {
            format: DecodedFormat::NV12,
            coded_resolution: Resolution::from((16, 16)),
            display_rect: Rect::from(((0, 0), (16, 16))),
            min_num_frames: 1,
            range: Default::default(),
            primaries: Default::default(),
            transfer: Default::default(),
            matrix: Default::default(),
            linear: false,
            encryption_scheme: EncryptionScheme::Unencrypted,
        };
        let config = display
            .create_config(
                vec![libva::VAConfigAttrib {
                    type_: libva::VAConfigAttribType::VAConfigAttribRTFormat,
                    value: libva::VA_RT_FORMAT_YUV420,
                }],
                libva::VAProfile::VAProfileH264Main,
                libva::VAEntrypoint::VAEntrypointVLD,
            )
            .expect("Could not create initial VAConfig!");
        let context = display
            .create_context::<<V as VideoFrame>::MemDescriptor>(
                &config,
                init_stream_info.coded_resolution.width,
                init_stream_info.coded_resolution.height,
                None,
                true,
            )
            .expect("Could not create initial VAContext!");
        Self {
            display: display,
            context: context,
            _supports_context_reuse: supports_context_reuse,
            stream_info: init_stream_info,
            #[cfg(feature = "intel-protected-content")]
            protected_session_manager: None,
            _phantom_data: Default::default(),
        }
    }

    pub(crate) fn new_sequence<StreamData>(
        &mut self,
        stream_params: &StreamData,
        encryption_scheme: EncryptionScheme,
    ) -> StatelessBackendResult<()>
    where
        for<'a> &'a StreamData: VaStreamInfo,
    {
        self.stream_info.display_rect = stream_params.visible_rect();
        self.stream_info.coded_resolution = stream_params.coded_size();
        self.stream_info.min_num_frames = stream_params.min_num_surfaces();
        let rt_format = if stream_params.bit_depth() == 10 {
            self.stream_info.format = DecodedFormat::P010;
            libva::VA_RT_FORMAT_YUV420_10
        } else {
            self.stream_info.format = DecodedFormat::NV12;
            libva::VA_RT_FORMAT_YUV420
        };
        self.stream_info.range = stream_params.range();
        self.stream_info.primaries = stream_params.primaries();
        self.stream_info.transfer = stream_params.transfer();
        self.stream_info.matrix = stream_params.matrix();

        let encryption_scheme_switch = self.stream_info.encryption_scheme != encryption_scheme;
        self.stream_info.encryption_scheme = encryption_scheme;

        // TODO: Handle context re-use
        // TODO: We should obtain RT_FORMAT from stream_info
        let config = self
            .display
            .create_config(
                Self::config_attribs(rt_format, self.stream_info.encryption_scheme),
                stream_params.va_profile().map_err(|_| anyhow!("Could not get VAProfile!"))?,
                libva::VAEntrypoint::VAEntrypointVLD,
            )
            .map_err(|_| anyhow!("Could not create VAConfig!"))?;
        let context = self
            .display
            .create_context::<<V as VideoFrame>::MemDescriptor>(
                &config,
                self.stream_info.coded_resolution.width,
                self.stream_info.coded_resolution.height,
                None,
                true,
            )
            .map_err(|_| anyhow!("Could not create VAContext!"))?;

        // TODO(b/438752040): Check if this flow works.
        // ChromeOS flow:
        // 1. vaDetachProtectedSession() -> 2. vaDestroyContext() -> 3. vaDestroyProtectedSession()
        // -> 4. vaCreateContext() -> 5. vaCreateProtectedSession() -> 6. vaAttachProtectedSession().
        // This code flow:
        // 4. vaCreateContext() [new] -> 1. vaDetachProtectedSession() [old]
        // -> 5. vaCreateProtectedSession() [new] -> 3. vaDestroyProtectedSession() [old]
        // -> 6. vaAttachProtectedSession() [new] -> 2. vaDestroyContext() [old]
        #[cfg(feature = "intel-protected-content")]
        self.update_protected_session_manager(
            &context,
            self.stream_info.encryption_scheme,
            encryption_scheme_switch,
        );

        self.context = context;

        Ok(())
    }

    // Returns the VAConfigAttrib for vaCreateConfig() for decoding.
    fn config_attribs(
        rt_format: u32,
        encryption_scheme: EncryptionScheme,
    ) -> Vec<libva::VAConfigAttrib> {
        let mut attribs = vec![libva::VAConfigAttrib {
            type_: libva::VAConfigAttribType::VAConfigAttribRTFormat,
            value: rt_format,
        }];

        if (encryption_scheme.is_encrypted()) {
            attribs.push(libva::VAConfigAttrib {
                type_: libva::VAConfigAttribType::VAConfigAttribEncryption,
                value: if encryption_scheme == EncryptionScheme::AesCbc {
                    libva::VA_ENCRYPTION_TYPE_SUBSAMPLE_CBC
                } else {
                    libva::VA_ENCRYPTION_TYPE_SUBSAMPLE_CTR
                },
            });
        }

        attribs
    }

    pub(crate) fn process_picture<Codec: StatelessCodec>(
        &mut self,
        picture: VaapiPicture<V>,
    ) -> StatelessBackendResult<<Self as StatelessDecoderBackend>::Handle>
    where
        Self: StatelessDecoderBackendPicture<Codec>,
        for<'a> &'a Codec::FormatInfo: VaStreamInfo,
    {
        Ok(Rc::new(RefCell::new(VaapiDecodedHandle::new(
            picture,
            self.stream_info.display_rect.clone(),
        )?)))
    }

    pub(crate) fn process_film_grain_picture<Codec: StatelessCodec>(
        &self,
        picture: VaapiPicture<V>,
    ) -> StatelessBackendResult<<Self as StatelessDecoderBackend>::Handle>
    where
        Self: StatelessDecoderBackendPicture<Codec>,
        for<'a> &'a Codec::FormatInfo: VaStreamInfo,
    {
        let timestamp = picture.picture.timestamp();
        Ok(Rc::new(RefCell::new(VaapiDecodedHandle {
            backing_frame: picture.backing_frame.clone(),
            state: PictureState::FilmGrain(
                Rc::new(picture.picture.take_surface().map_err(|_| {
                    StatelessBackendError::Other(anyhow!(
                        "Attempted to process film grain frame twice!"
                    ))
                })?),
                timestamp,
            ),
            display_rect: self.stream_info.display_rect.clone(),
        })))
    }

    /// Update self.protected_session_manager with a new encryption scheme.
    /// The protected session manager is attached to the new context, after
    /// it is detached from the previous context.
    #[cfg(feature = "intel-protected-content")]
    fn update_protected_session_manager(
        &mut self,
        context: &Rc<Context>,
        new_encryption_scheme: EncryptionScheme,
        encryption_scheme_switch: bool,
    ) -> StatelessBackendResult<()> {
        if !new_encryption_scheme.is_encrypted() {
            self.protected_session_manager = None;
            return Ok(());
        }
        if encryption_scheme_switch || self.protected_session_manager.is_none() {
            self.protected_session_manager = Some(ProtectedSessionManager::new(
                self.display.clone(),
                context.clone(),
                self.stream_info.encryption_scheme,
            )?);
        } else {
            self.protected_session_manager.as_mut().unwrap().replace_context(context.clone())?
        }

        Ok(())
    }

    /// Update encryption parameters for the current slice or frame during protected content playback.
    /// See [ProtectedSessionManager::update_encryption_params] for the details.
    pub(crate) fn update_encryption_params(
        &mut self,
        crypto_info: &Option<CryptoInfo>,
        key_handle: &Vec<u8>,
        frame_size: usize,
        current_subsamples: &[EncryptionSubsample],
    ) -> StatelessBackendResult<()> {
        // TODO(b/438752040): Check scheme doesn't become Unencrypted during
        // protected content playback after the encrypted bitstream part starts.
        #[cfg(feature = "intel-protected-content")]
        if let Some(crypto_info) = crypto_info {
            let protected_session_manager = self
                .protected_session_manager
                .as_mut()
                .context("ProtectedSessionManager is not initialized")?;

            protected_session_manager.update_encryption_params(
                crypto_info,
                key_handle,
                frame_size,
                &crypto_info.subsamples,
            )?;
        }
        Ok(())
    }

    /// Add the VABuffer for encryption parameters to Picture when the parameter is
    /// set by [`update_encryption_params``].
    pub(crate) fn add_encryption_params_buffer(
        &mut self,
        picture: &mut VaapiPicture<V>,
    ) -> StatelessBackendResult<()> {
        #[cfg(feature = "intel-protected-content")]
        if let Some(protected_session_manager) = &mut self.protected_session_manager {
            let encryption_params = protected_session_manager.take_encryption_params();
            if encryption_params.is_none() {
                // Check if this is a real error or not.
                log::warn!("No encryption params is set");
                return Ok(());
            }
            let encryption_params_buf = self
                .context
                .create_buffer(libva::BufferType::EncryptionParameters(encryption_params.unwrap()))
                .context("while creating encryption parameters buffer")?;
            picture.add_buffer(encryption_params_buf);
        }
        Ok(())
    }

    /// Check if the protected session is expired.
    pub(crate) fn is_protected_session_expired(&mut self) -> bool {
        #[cfg(feature = "intel-protected-content")]
        match self.protected_session_manager.as_mut().map_or(Ok(true), |m| m.is_session_alive()) {
            Ok(alive) => return !alive,
            Err(e) => {
                log::error!("failed acquring the session state: {}", e);
                // When is_session_alive() fails, we regard it as the session is expired.
                return true;
            }
        }
        false
    }
}

/// Shortcut for pictures used for the VAAPI backend.
pub struct VaapiPicture<V: VideoFrame> {
    picture: Picture<PictureNew, Surface<V::MemDescriptor>>,
    backing_frame: Arc<V>,
}

impl<V: VideoFrame> VaapiPicture<V> {
    pub fn new(timestamp: u64, context: Rc<Context>, backing_frame: V) -> Self {
        let display = context.display();
        let surface = backing_frame
            .to_native_handle(display)
            .expect("Failed to export video frame to vaapi picture!")
            .into();
        Self {
            backing_frame: Arc::new(backing_frame),
            picture: Picture::new(timestamp, context, surface),
        }
    }

    pub fn surface(&self) -> &Surface<V::MemDescriptor> {
        self.picture.surface()
    }

    pub fn add_buffer(&mut self, buffer: Buffer) {
        self.picture.add_buffer(buffer)
    }
}

impl<V: VideoFrame> StatelessDecoderBackend for VaapiBackend<V> {
    type Handle = DecodedHandle<V>;

    fn stream_info(&self) -> Option<&StreamInfo> {
        Some(&self.stream_info)
    }

    fn reset_backend(&mut self) -> anyhow::Result<()> {
        //TODO(bchoobineh): Implement VAAPI DRC
        Ok(())
    }
}
