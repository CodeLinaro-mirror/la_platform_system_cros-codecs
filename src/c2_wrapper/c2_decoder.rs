// Copyright 2025 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use drm_fourcc::DrmModifier;
use nix::errno::Errno;
use nix::sys::epoll::Epoll;
use nix::sys::epoll::EpollCreateFlags;
use nix::sys::epoll::EpollEvent;
use nix::sys::epoll::EpollFlags;
use nix::sys::epoll::EpollTimeout;
use nix::sys::eventfd::EventFd;

use std::collections::VecDeque;
use std::marker::PhantomData;
use std::os::fd::AsFd;
#[cfg(feature = "vaapi")]
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use thiserror::Error;

use crate::c2_wrapper::C2DecodeJob;
use crate::c2_wrapper::C2State;
use crate::c2_wrapper::C2Status;
use crate::c2_wrapper::C2Worker;
use crate::c2_wrapper::DrainMode;
use crate::c2_wrapper::Job;
use crate::decoder::stateless::DecodeError;
use crate::decoder::stateless::DynStatelessVideoDecoder;
use crate::decoder::DecoderEvent;
use crate::decoder::ReadyFrame;
use crate::decoder::StreamInfo;
use crate::image_processing::convert_video_frame;
use crate::image_processing::detile_y_tile;
use crate::image_processing::modifier_conversion;
use crate::image_processing::p010_to_nv12;
#[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
use crate::image_processing::y_detile_p010_to_nv12;
use crate::image_processing::{DRM_MODIFIER_4_TILE, Y_TILE_HEIGHT, Y_TILE_WIDTH};
use crate::utils::align_up;
use crate::video_frame::auxiliary_video_frame::AuxiliaryVideoFrame;
use crate::video_frame::frame_pool::FramePool;
use crate::video_frame::frame_pool::PooledVideoFrame;
#[cfg(feature = "vaapi")]
use crate::video_frame::gbm_video_frame::{GbmDevice, GbmUsage, GbmVideoFrame};
#[cfg(feature = "vaapi")]
use crate::video_frame::generic_dma_video_frame::GenericDmaVideoFrame;
#[cfg(feature = "v4l2")]
use crate::video_frame::v4l2_mmap_video_frame::V4l2MmapVideoFrame;
use crate::video_frame::VideoFrame;
use crate::video_frame::{UV_PLANE, Y_PLANE};
use crate::DecodedFormat;
use crate::EncodedFormat;
use crate::Fourcc;
use crate::Resolution;

#[derive(Debug, Error)]
pub enum C2DecoderPollErrorWrapper {
    #[error("failed to create Epoll: {0}")]
    Epoll(Errno),
    #[error("failed to add poll FDs to Epoll: {0}")]
    EpollAdd(Errno),
}

pub trait C2DecoderBackend {
    type DecoderOptions: Clone + Send + 'static;

    fn new(options: Self::DecoderOptions) -> Result<Self, String>
    where
        Self: Sized;
    fn supported_output_formats(&self, fourcc: Fourcc) -> Result<Vec<Fourcc>, String>;
    fn modifier(&self) -> u64;
    // TODO: Support stateful video decoders.
    fn get_decoder<V: VideoFrame + 'static>(
        &mut self,
        input_format: EncodedFormat,
    ) -> Result<DynStatelessVideoDecoder<V>, String>;
}

// TODO(b/416546169): Switch this back to GbmVideoFrame once b/416546169 is fixed.
#[cfg(feature = "vaapi")]
type InternalAuxiliaryVideoFrame = GenericDmaVideoFrame<()>;
#[cfg(feature = "v4l2")]
type InternalAuxiliaryVideoFrame = V4l2MmapVideoFrame;

// An "importing decoder" can directly import the DMA bufs we are getting, while a "converting
// decoder" is used for performing image processing routines to convert between the video hardware
// output and a pixel format that can be consumed by the GPU and display controller.
// TODO: Come up with a better name for these?
//
// The second element of this tuple is a scratch frame, used for performing conversions between two
// formats with compatible "shapes". This is useful, for example, for linearizing a tiled video
// frame. The layout and pixel format is the same between both source and destination, so it's a
// waste to allocate an entire auxiliary frame pool, so we just need a single extra "scratch" frame
// in the same pool. The scratch frame needs to be allocated from the same frame pool as the
// reference frames in order for this to work, so we bundle the scratch frame with the decoder to
// ensure the types match.
enum C2Decoder<V: VideoFrame> {
    ImportingDecoder(DynStatelessVideoDecoder<V>, VecDeque<V>),
    ConvertingDecoder(
        DynStatelessVideoDecoder<
            AuxiliaryVideoFrame<PooledVideoFrame<InternalAuxiliaryVideoFrame>, V>,
        >,
        VecDeque<PooledVideoFrame<InternalAuxiliaryVideoFrame>>,
    ),
}

// TODO: Empirically this seems to work, but we may need to reserve more scratch frames.
const SCRATCH_QUEUE_SIZE: usize = 2;

pub struct C2DecoderWorker<V, B>
where
    V: VideoFrame,
    B: C2DecoderBackend,
{
    decoder: C2Decoder<V>,
    epoll_fd: Epoll,
    awaiting_job_event: Arc<EventFd>,
    auxiliary_frame_pool: Option<FramePool<InternalAuxiliaryVideoFrame>>,
    error_cb: Arc<Mutex<dyn FnMut(C2Status) + Send + 'static>>,
    work_done_cb: Arc<Mutex<dyn FnMut(C2DecodeJob<V>) + Send + 'static>>,
    framepool_hint_cb: Arc<
        Mutex<
            dyn FnMut(
                    StreamInfo,
                ) -> (
                    /*client_linear_modifier: */ bool,
                    /*needs_bit_depth_subsampling: */ bool,
                ) + Send
                + 'static,
        >,
    >,
    alloc_cb: Arc<Mutex<dyn FnMut() -> Option<V> + Send + 'static>>,
    work_queue: Arc<Mutex<VecDeque<C2DecodeJob<V>>>>,
    state: Arc<(Mutex<C2State>, Condvar)>,
    drain_status: Option<(u64, DrainMode)>,
    // Keep track of what DRM modifier the decoder expects. At least in VA-API, the driver will
    // import a DMA buffer of any modifier type and simply ignore the given modifier entirely.
    decoder_modifier: u64,
    // Keep track of whether the client expects linear buffers. This can sometimes change during
    // detached surface mode, so we use the framepool_hint_cb to determine this. Note that we only
    // distinguish between linear and non-linear client modifiers so we can be forward compatible
    // with future driver versions that may support other types of tiling modifiers.
    needs_linearization: bool,
    output_fourcc: Fourcc,
    // This will be set to true if the output FourCC is set to an 8-bit pixel format but the
    // bitstream is 10-bit. In this circumstance, we need to allocate 10-bit frames from the pool
    // for use as reference frames, but we need to subsample to 8-bit frames before output.
    needs_bit_depth_subsampling: bool,
    _phantom: PhantomData<B>,
}

fn external_timestamp(internal_timestamp: u64) -> u64 {
    #[cfg(feature = "vaapi")]
    {
        internal_timestamp
    }
    #[cfg(feature = "v4l2")]
    {
        // We have a hack on V4L2 for VP9 and AV1 where we use the LSB to deduplicate the hidden frame
        // of a superframe.
        internal_timestamp >> 1
    }
}

impl<V, B> C2DecoderWorker<V, B>
where
    V: VideoFrame,
    B: C2DecoderBackend,
{
    // Helper function for correctly populating the |drain| field of the C2DecodeJob objects we
    // return to the HAL.
    fn get_drain_status(&mut self, timestamp: u64) -> DrainMode {
        if let Some((drain_timestamp, drain_mode)) = self.drain_status.take() {
            if drain_timestamp == timestamp {
                drain_mode
            } else {
                self.drain_status = Some((drain_timestamp, drain_mode));
                DrainMode::NoDrain
            }
        } else {
            DrainMode::NoDrain
        }
    }

    fn has_scratch(&self) -> bool {
        match &self.decoder {
            C2Decoder::ImportingDecoder(_, scratch_frame) => !scratch_frame.is_empty(),
            C2Decoder::ConvertingDecoder(_, scratch_frame) => !scratch_frame.is_empty(),
        }
    }

    #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
    fn subsample_or_linearize_opt<V2: VideoFrame>(
        &self,
        frame: &impl VideoFrame,
        mut scratch_frame: V2,
    ) -> Result<V2, String> {
        if self.needs_bit_depth_subsampling
            && self.decoder_modifier == DrmModifier::I915_y_tiled.into()
        {
            {
                let src_plane_sizes = frame.get_plane_size();
                let src_plane_pitches = frame.get_plane_pitch();
                let hor_subsample = frame.get_horizontal_subsampling();
                let vert_subsample = frame.get_vertical_subsampling();
                let bpp = frame.get_bytes_per_element();
                let dst_plane_pitches = scratch_frame.get_plane_pitch();
                let src_mapping = frame.map().expect("Unable to map detile-subsample src");
                let src_planes = src_mapping.get();
                let dst_mapping =
                    scratch_frame.map_mut().expect("Unable to map detile-subsample dst");
                let dst_planes = dst_mapping.get();
                let extent_width = frame.visible_rect().extent_width();
                let extent_height = frame.visible_rect().extent_height();
                for i in 0..src_plane_sizes.len() {
                    // Note there is no `TryFrom` for float -> int conversions, so we need to use
                    // `as` here. Fortunately because we know the pixel format ahead of time, we
                    // know this value will only ever be 1.0 or 2.0.
                    let aligned_width = align_up(
                        align_up(extent_width.try_into().unwrap(), hor_subsample[i])
                            / hor_subsample[i]
                            * (bpp[i] as usize),
                        Y_TILE_WIDTH,
                    );
                    let aligned_height = align_up(
                        align_up(extent_height.try_into().unwrap(), vert_subsample[i])
                            / vert_subsample[i],
                        Y_TILE_HEIGHT,
                    );
                    y_detile_p010_to_nv12(
                        *dst_planes[i].borrow_mut(),
                        src_planes[i],
                        aligned_width,
                        aligned_height,
                        src_plane_pitches[i],
                        dst_plane_pitches[i],
                    );
                }
            }
            scratch_frame.downcast().expect("Error downcasting frame!");
            Ok(scratch_frame)
        } else {
            self.subsample_or_linearize(frame, scratch_frame)
        }
    }

    fn subsample_or_linearize<V2: VideoFrame>(
        &self,
        frame: &impl VideoFrame,
        mut scratch_frame: V2,
    ) -> Result<V2, String> {
        if let Err(msg) = modifier_conversion(
            &*frame,
            self.decoder_modifier,
            &mut scratch_frame,
            DrmModifier::Linear.into(),
        ) {
            log::error!("Error converting modifiers: {}", msg);
            *self.state.0.lock().unwrap() = C2State::C2Error;
            (*self.error_cb.lock().unwrap())(C2Status::C2BadValue);
            return Err("Error converting modifiers".to_string());
        }

        // Subsampling can actually be done in place, but only once we have
        // already detiled the frame. This way we know that the frame will be
        // linear and that it will not be used as a reference frame.
        if self.needs_bit_depth_subsampling {
            {
                let plane_pitches = scratch_frame.get_plane_pitch();
                let mapping = scratch_frame.map_mut().expect("Unable to map scratch frame!");
                let planes = mapping.get();
                let extent_width = frame.visible_rect().extent_width();
                let extent_height = frame.visible_rect().extent_height();
                p010_to_nv12(
                    None,
                    None,
                    *planes[Y_PLANE].borrow_mut(),
                    plane_pitches[Y_PLANE],
                    None,
                    None,
                    *planes[UV_PLANE].borrow_mut(),
                    plane_pitches[UV_PLANE],
                    extent_width as usize,
                    extent_height as usize,
                );
            }
            scratch_frame.downcast().expect("Error downcasting frame!");
        }

        Ok(scratch_frame)
    }

    // Processes events from the decoder. Primarily these are frame decoded events and DRCs.
    fn check_events(&mut self) {
        loop {
            if (self.needs_bit_depth_subsampling || self.needs_linearization) && !self.has_scratch()
            {
                // Prevents a spin-lock with the allocator. If we're out of scratch frames, we
                // won't be able to dequeue from the `ready_queue`, which means the decoder's
                // poll_fd event will be constantly firing, which keeps the main thread awake and
                // constantly polling for frames to use as scratch. Until we correctly plumb the
                // allocator fence to cros-codecs, this slows down the poll to a more reasonable
                // rate. Note that this won't slow down the decode pipeline, because the decode
                // pipeline fills up the scratch queue before decoding more frames anyway.
                // TODO: Remove this once we correctly plumb the allocator fence.
                thread::sleep(Duration::from_millis(10));
                return;
            }

            let stream_info = match &self.decoder {
                C2Decoder::ImportingDecoder(decoder, _) => decoder.stream_info().map(|x| x.clone()),
                C2Decoder::ConvertingDecoder(decoder, _) => {
                    decoder.stream_info().map(|x| x.clone())
                }
            };
            match &mut self.decoder {
                C2Decoder::ImportingDecoder(decoder, scratch_queue) => match decoder.next_event() {
                    Some(DecoderEvent::FrameReady(ReadyFrame::CSD(timestamp))) => {
                        let drain = self.get_drain_status(timestamp);
                        (*self.work_done_cb.lock().unwrap())(C2DecodeJob {
                            // CSD timestamps are already external.
                            timestamp: timestamp,
                            drain: drain,
                            ..Default::default()
                        });
                    }
                    Some(DecoderEvent::FrameReady(ReadyFrame::Frame(frame))) => {
                        frame.sync().unwrap();
                        let timestamp = external_timestamp(frame.timestamp());
                        let scratch_frame = scratch_queue.pop_back();
                        let drain = self.get_drain_status(timestamp);
                        let mut frame = frame.video_frame();
                        if self.needs_bit_depth_subsampling || self.needs_linearization {
                            #[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
                            let processed_frame =
                                self.subsample_or_linearize(&*frame, scratch_frame.unwrap());

                            #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
                            let processed_frame =
                                self.subsample_or_linearize_opt(&*frame, scratch_frame.unwrap());

                            frame = match processed_frame {
                                Ok(frame) => Arc::new(frame),
                                Err(_) => return,
                            };
                        }

                        (*self.work_done_cb.lock().unwrap())(C2DecodeJob {
                            output: Some(frame),
                            timestamp: timestamp,
                            drain: drain,
                            ..Default::default()
                        });
                    }
                    Some(DecoderEvent::FormatChanged) => match stream_info {
                        Some(mut stream_info) => {
                            if self.decoder_modifier == DrmModifier::I915_y_tiled.into()
                                || self.decoder_modifier == DRM_MODIFIER_4_TILE
                            {
                                // Sometimes gralloc will give us linear buffers with incorrect
                                // alignment, so we leverage coded_size to make sure the alignment
                                // is appropriate for the decoder's tiling scheme. Note that
                                // because the chroma plane is subsampled, we double the alignment
                                // requirement.
                                // TODO: We may have to change this to support other tiling schemes.
                                stream_info.coded_resolution = Resolution {
                                    width: align_up(
                                        stream_info.coded_resolution.width,
                                        2 * Y_TILE_WIDTH as u32,
                                    ),
                                    height: align_up(
                                        stream_info.coded_resolution.height,
                                        2 * Y_TILE_HEIGHT as u32,
                                    ),
                                };
                                if !self.needs_bit_depth_subsampling && self.needs_linearization {
                                    stream_info.linear = true;
                                    stream_info.min_num_frames += 1;
                                }
                            }

                            let (needs_linearization, needs_bit_depth_subsampling) =
                                (*self.framepool_hint_cb.lock().unwrap())(stream_info.clone());

                            if !(self.needs_bit_depth_subsampling | self.needs_linearization)
                                && (needs_linearization | needs_bit_depth_subsampling)
                            {
                                // We only want this logic to trigger once so that we don't end up
                                // with an endless chain of alloc_cb proxies.
                                let alloc_cb_clone = self.alloc_cb.clone();
                                let decoder_modifier = self.decoder_modifier;
                                self.alloc_cb = Arc::new(Mutex::new(move || -> Option<V> {
                                    (*alloc_cb_clone.lock().unwrap())().map(|mut x| -> V {
                                        if needs_bit_depth_subsampling {
                                            x.upcast().expect("Error upcasting frame!");
                                        }
                                        x.set_modifier(decoder_modifier);
                                        x
                                    })
                                }));
                            }

                            // Detached surface mode will sometimes erroneously set these values
                            // to false, so we use bitwise OR to make their status "sticky" for the
                            // lifetime of the decoder.
                            self.needs_linearization |= needs_linearization;
                            self.needs_bit_depth_subsampling |= needs_bit_depth_subsampling;

                            scratch_queue.clear();

                            // Retry the frame that caused the format change.
                            self.awaiting_job_event.write(1).unwrap();

                            return;
                        }
                        None => {
                            log::error!("Could not get stream info after format change!");
                            *self.state.0.lock().unwrap() = C2State::C2Error;
                            (*self.error_cb.lock().unwrap())(C2Status::C2BadValue);
                        }
                    },
                    _ => break,
                },
                C2Decoder::ConvertingDecoder(decoder, scratch_queue) => {
                    match decoder.next_event() {
                        Some(DecoderEvent::FrameReady(ReadyFrame::CSD(timestamp))) => {
                            let drain = self.get_drain_status(timestamp);
                            (*self.work_done_cb.lock().unwrap())(C2DecodeJob {
                                // CSD timestamps are already external.
                                timestamp: timestamp,
                                drain: drain,
                                ..Default::default()
                            });
                        }
                        Some(DecoderEvent::FrameReady(ReadyFrame::Frame(frame))) => {
                            frame.sync().unwrap();
                            let aux_frame = &*frame.video_frame();
                            let mut dst_frame = (*aux_frame.external.lock().unwrap())
                                .take()
                                .expect("Received the same auxiliary frame twice!");
                            let src_frame = &aux_frame.internal;

                            if self.needs_linearization {
                                let scratch_frame = scratch_queue.pop_back().unwrap();
                                let processed_frame =
                                    self.subsample_or_linearize(src_frame, scratch_frame);
                                let src_frame = match processed_frame {
                                    Ok(frame) => frame,
                                    Err(_) => return,
                                };

                                if let Err(err) = convert_video_frame(&src_frame, &mut dst_frame) {
                                    log::error!("Error converting VideoFrame! {err}");
                                    *self.state.0.lock().unwrap() = C2State::C2Error;
                                    (*self.error_cb.lock().unwrap())(C2Status::C2BadValue);
                                }
                            } else {
                                if let Err(err) = convert_video_frame(&*src_frame, &mut dst_frame) {
                                    log::error!("Error converting VideoFrame! {err}");
                                    *self.state.0.lock().unwrap() = C2State::C2Error;
                                    (*self.error_cb.lock().unwrap())(C2Status::C2BadValue);
                                }
                            }

                            let timestamp = external_timestamp(frame.timestamp());
                            let drain = self.get_drain_status(timestamp);
                            (*self.work_done_cb.lock().unwrap())(C2DecodeJob {
                                output: Some(Arc::new(dst_frame)),
                                timestamp: timestamp,
                                drain: drain,
                                ..Default::default()
                            });
                        }
                        Some(DecoderEvent::FormatChanged) => match stream_info {
                            Some(mut stream_info) => {
                                // Converting decoders always need linear buffers since the conversion
                                // is performed by the CPU.
                                stream_info.linear = true;

                                let _ =
                                    (*self.framepool_hint_cb.lock().unwrap())(stream_info.clone());

                                // We handle subsampling logic directly in `convert_video_frame()`
                                // since we need to do a pixel format conversion anyway. Linearization,
                                // however, we may need to perform depending on the video decoder.
                                self.needs_bit_depth_subsampling = false;
                                self.needs_linearization |=
                                    self.decoder_modifier != DrmModifier::Linear.into();
                                if self.needs_linearization {
                                    stream_info.min_num_frames += 1;
                                }

                                stream_info.min_num_frames += (SCRATCH_QUEUE_SIZE - 1);
                                self.auxiliary_frame_pool.as_mut().unwrap().resize(&stream_info);
                                scratch_queue.clear();
                                // Retry the frame that caused the format change.
                                self.awaiting_job_event.write(1).unwrap();
                            }
                            None => {
                                log::error!("Could not get stream info after format change!");
                                *self.state.0.lock().unwrap() = C2State::C2Error;
                                (*self.error_cb.lock().unwrap())(C2Status::C2BadValue);
                            }
                        },
                        _ => break,
                    }
                }
            }

            if self.needs_bit_depth_subsampling || self.needs_linearization {
                match &mut self.decoder {
                    C2Decoder::ImportingDecoder(_, scratch_queue) => {
                        if scratch_queue.is_empty() {
                            if let Some(frame) = (*self.alloc_cb.lock().unwrap())() {
                                scratch_queue.push_front(frame);
                            }
                        }
                    }
                    C2Decoder::ConvertingDecoder(_, scratch_queue) => {
                        if scratch_queue.is_empty() {
                            if let Some(frame) = self.auxiliary_frame_pool.as_mut().unwrap().alloc()
                            {
                                scratch_queue.push_front(frame);
                            }
                        }
                    }
                }
            }
        }
    }
}

impl<V, B> C2Worker<C2DecodeJob<V>> for C2DecoderWorker<V, B>
where
    V: VideoFrame,
    B: C2DecoderBackend,
{
    type Options = <B as C2DecoderBackend>::DecoderOptions;

    fn new(
        input_fourcc: Fourcc,
        output_fourcc: Fourcc,
        awaiting_job_event: Arc<EventFd>,
        error_cb: Arc<Mutex<dyn FnMut(C2Status) + Send + 'static>>,
        work_done_cb: Arc<Mutex<dyn FnMut(C2DecodeJob<V>) + Send + 'static>>,
        work_queue: Arc<Mutex<VecDeque<C2DecodeJob<V>>>>,
        state: Arc<(Mutex<C2State>, Condvar)>,
        framepool_hint_cb: Arc<
            Mutex<
                dyn FnMut(
                        StreamInfo,
                    ) -> (
                        /*needs_linearization: */ bool,
                        /*needs_bit_depth_subsampling: */ bool,
                    ) + Send
                    + 'static,
            >,
        >,
        alloc_cb: Arc<Mutex<dyn FnMut() -> Option<V> + Send + 'static>>,
        options: Self::Options,
    ) -> Result<Self, String> {
        let mut backend = B::new(options)?;
        let backend_fourccs = backend.supported_output_formats(input_fourcc)?;
        let decoder_modifier = backend.modifier();
        let needs_linearization = false;

        let (auxiliary_frame_pool, decoder) = if backend_fourccs.contains(&output_fourcc) {
            (
                None,
                C2Decoder::ImportingDecoder(
                    backend.get_decoder(EncodedFormat::from(input_fourcc))?,
                    VecDeque::new(),
                ),
            )
        } else {
            #[cfg(feature = "vaapi")]
            {
                let gbm_device = Arc::new(
                    GbmDevice::open(PathBuf::from("/dev/dri/renderD128"))
                        .expect("Could not open GBM device!"),
                );
                let framepool = FramePool::new(move |stream_info: &StreamInfo| {
                    let mut ret = <Arc<GbmDevice> as Clone>::clone(&gbm_device)
                        .new_frame(
                            Fourcc::from(stream_info.format),
                            stream_info.display_rect.clone(),
                            stream_info.coded_resolution.clone(),
                            GbmUsage::Decode,
                        )
                        .expect("Could not allocate frame for auxiliary frame pool!")
                        .to_generic_dma_video_frame()
                        .expect("Could not export GBM frame to DMA frame!");
                    ret.set_modifier(decoder_modifier);
                    ret
                });
                (
                    Some(framepool),
                    C2Decoder::ConvertingDecoder(
                        backend.get_decoder(EncodedFormat::from(input_fourcc))?,
                        VecDeque::new(),
                    ),
                )
            }
            #[cfg(feature = "v4l2")]
            {
                let framepool = FramePool::new(move |stream_info: &StreamInfo| {
                    V4l2MmapVideoFrame::new(
                        Fourcc::from(stream_info.format),
                        stream_info.display_rect.clone(),
                    )
                });
                (
                    Some(framepool),
                    C2Decoder::ConvertingDecoder(
                        backend.get_decoder(EncodedFormat::from(input_fourcc))?,
                        VecDeque::new(),
                    ),
                )
            }
        };
        Ok(Self {
            decoder: decoder,
            auxiliary_frame_pool: auxiliary_frame_pool,
            epoll_fd: Epoll::new(EpollCreateFlags::empty())
                .map_err(C2DecoderPollErrorWrapper::Epoll)
                .unwrap(),
            awaiting_job_event: awaiting_job_event,
            error_cb: error_cb,
            work_done_cb: work_done_cb,
            framepool_hint_cb: framepool_hint_cb,
            alloc_cb: alloc_cb,
            work_queue: work_queue,
            state: state,
            drain_status: None,
            decoder_modifier: decoder_modifier,
            needs_linearization: needs_linearization,
            output_fourcc: output_fourcc,
            needs_bit_depth_subsampling: false,
            _phantom: Default::default(),
        })
    }

    fn process_loop(&mut self) {
        self.epoll_fd = Epoll::new(EpollCreateFlags::empty())
            .map_err(C2DecoderPollErrorWrapper::Epoll)
            .unwrap();
        let _ = self
            .epoll_fd
            .add(
                match &self.decoder {
                    C2Decoder::ImportingDecoder(decoder, _) => decoder.poll_fd(),
                    C2Decoder::ConvertingDecoder(decoder, _) => decoder.poll_fd(),
                },
                EpollEvent::new(EpollFlags::EPOLLIN, 1),
            )
            .map_err(C2DecoderPollErrorWrapper::EpollAdd);
        self.epoll_fd
            .add(self.awaiting_job_event.as_fd(), EpollEvent::new(EpollFlags::EPOLLIN, 2))
            .map_err(C2DecoderPollErrorWrapper::EpollAdd)
            .unwrap();

        while *self.state.0.lock().unwrap() == C2State::C2Running {
            // Poll for decoder events or pending job events.
            let mut events = [EpollEvent::empty()];
            // TODO: Plumb the `fetchGraphicBlock()` fence into this EpollFD instead of just using
            // a timeout.
            loop {
                match self
                    .epoll_fd
                    .wait(&mut events, EpollTimeout::try_from(Duration::from_millis(10)).unwrap())
                {
                    Ok(_) => break,
                    Err(EINTR) => continue,
                    Err(e) => panic!("{}", e),
                }
            }

            if events == [EpollEvent::new(EpollFlags::EPOLLIN, 2)] {
                self.awaiting_job_event.read().unwrap();
            }

            if self.needs_bit_depth_subsampling || self.needs_linearization {
                let has_scratch = match &mut self.decoder {
                    C2Decoder::ImportingDecoder(_, scratch_queue) => {
                        if scratch_queue.len() < SCRATCH_QUEUE_SIZE {
                            if let Some(frame) = (*self.alloc_cb.lock().unwrap())() {
                                scratch_queue.push_front(frame);
                                scratch_queue.len() == SCRATCH_QUEUE_SIZE
                            } else {
                                false
                            }
                        } else {
                            true
                        }
                    }
                    C2Decoder::ConvertingDecoder(_, scratch_queue) => {
                        if scratch_queue.len() < SCRATCH_QUEUE_SIZE {
                            if let Some(frame) = self.auxiliary_frame_pool.as_mut().unwrap().alloc()
                            {
                                scratch_queue.push_front(frame);
                                scratch_queue.len() == SCRATCH_QUEUE_SIZE
                            } else {
                                false
                            }
                        } else {
                            true
                        }
                    }
                };
                if !has_scratch {
                    self.check_events();
                    continue;
                }
            }

            // We want to try sending compressed buffers to the decoder regardless of what event
            // woke us up, because we either have new work, or we might more output buffers
            // available.
            let mut possible_job = (*self.work_queue.lock().unwrap()).pop_front();
            while let Some(mut job) = possible_job {
                let bitstream = job.input.as_slice();
                let decode_result = if !job.input.is_empty() {
                    match &mut self.decoder {
                        C2Decoder::ImportingDecoder(decoder, _) => decoder.decode(
                            job.timestamp,
                            bitstream,
                            job.input_offset,
                            job.codec_specific_data,
                            &job.crypto_info,
                            &job.key_handle,
                            &mut *self.alloc_cb.lock().unwrap(),
                        ),
                        C2Decoder::ConvertingDecoder(decoder, _) => decoder.decode(
                            job.timestamp,
                            bitstream,
                            job.input_offset,
                            job.codec_specific_data,
                            &job.crypto_info,
                            &job.key_handle,
                            &mut || {
                                let external = (*self.alloc_cb.lock().unwrap())()?;
                                let internal =
                                    self.auxiliary_frame_pool.as_mut().unwrap().alloc()?;
                                Some(AuxiliaryVideoFrame {
                                    internal: internal,
                                    external: Mutex::new(Some(external)),
                                })
                            },
                        ),
                    }
                } else {
                    // The drain signals are artificial jobs constructed by the C2Wrapper itself,
                    // so we don't want to return C2Work objects for them.
                    Ok((0, job.get_drain() == DrainMode::SyntheticDrain))
                };
                match decode_result {
                    Ok((num_bytes, processed_visible_frame)) => {
                        job.contains_visible_frame |= processed_visible_frame;
                        job.input_offset += num_bytes;
                        if job.input_offset != job.input.len() {
                            (*self.work_queue.lock().unwrap()).push_front(job);
                        } else {
                            if job.get_drain() != DrainMode::NoDrain {
                                let flush_result = match &mut self.decoder {
                                    C2Decoder::ImportingDecoder(decoder, _) => decoder.flush(),
                                    C2Decoder::ConvertingDecoder(decoder, _) => decoder.flush(),
                                };
                                self.drain_status = Some((job.timestamp, job.get_drain()));
                                if let Err(_) = flush_result {
                                    log::error!("Error handling drain request!");
                                    *self.state.0.lock().unwrap() = C2State::C2Error;
                                    (*self.error_cb.lock().unwrap())(C2Status::C2BadValue);
                                } else {
                                    self.check_events();
                                }
                            }

                            if !job.contains_visible_frame {
                                match &mut self.decoder {
                                    C2Decoder::ImportingDecoder(decoder, _) => {
                                        decoder.queue_empty_frame(job.timestamp)
                                    }
                                    C2Decoder::ConvertingDecoder(decoder, _) => {
                                        decoder.queue_empty_frame(job.timestamp)
                                    }
                                };
                            }
                        }
                    }
                    Err(DecodeError::NotEnoughOutputBuffers(_) | DecodeError::CheckEvents) => {
                        (*self.work_queue.lock().unwrap()).push_front(job);
                        break;
                    }
                    Err(e) => {
                        log::error!("Unhandled error message from decoder {e:?}");
                        *self.state.0.lock().unwrap() = C2State::C2Error;
                        (*self.error_cb.lock().unwrap())(C2Status::C2BadValue);
                        break;
                    }
                }
                possible_job = (*self.work_queue.lock().unwrap()).pop_front();
            }
            self.check_events();
        }

        match &mut self.decoder {
            C2Decoder::ImportingDecoder(_, scratch_queue) => scratch_queue.clear(),
            C2Decoder::ConvertingDecoder(_, scratch_queue) => scratch_queue.clear(),
        }
    }
}
