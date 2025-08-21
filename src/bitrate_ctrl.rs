// Copyright 2025 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::str::FromStr;

use crate::bitrate_ctrl::key_frame_model::KeyFrameModel;
use crate::bitrate_ctrl::leaky_bucket::LeakyBucket;
use crate::bitrate_ctrl::neural_network::NeuralNetwork;
use crate::Resolution;

pub mod key_frame_model;
pub mod leaky_bucket;
pub mod neural_network;

#[derive(Debug)]
struct BitrateControlHistory {
    qp_model_output: f64,
    target_size: f64,
    actual_size: f64,
    keyframe: bool,
}

pub struct BitrateController {
    qp_model: NeuralNetwork,
    key_frame_model: KeyFrameModel,
    leaky_bucket: LeakyBucket,
    resolution: Resolution,
    history: VecDeque<BitrateControlHistory>,
    in_flight: VecDeque<(BitrateControlHistory, Vec<f64>)>,
    sent_keyframe: bool,
    original_target_size: f64,
}

// TODO: Tweak these numbers
const HISTORY_SIZE: usize = 5;
const HIDDEN_LAYER_SIZE: usize = 5;
const LEARNING_RATE: f64 = 0.05; // TODO: Consider implementing a learning rate scheduler
const FRAME_CAPACITY: u64 = 60;
const MIN_FRAME_BITS_PER_PIXEL: f64 = 0.01;
const KEYFRAME_FACTOR: f64 = 10.0;

impl BitrateController {
    pub fn new(
        resolution: Resolution,
        target_bitrate: u64,
        target_framerate: u32,
    ) -> BitrateController {
        let original_target_size = (target_bitrate as f64) / (resolution.get_area() as f64);
        let mut initial_history: VecDeque<BitrateControlHistory> = VecDeque::new();
        for _i in 0..HISTORY_SIZE {
            initial_history.push_back(BitrateControlHistory {
                qp_model_output: 0.0,
                target_size: original_target_size,
                actual_size: original_target_size,
                keyframe: false,
            });
        }

        // Parameters pretrained using the ccenc_test 180P test video concatenated end to end
        // several times and then encoded with VP9.
        let mut qp_model = NeuralNetwork::new(
            vec![(2 * HISTORY_SIZE + 1), HIDDEN_LAYER_SIZE, 1],
            Some(VecDeque::from([
                0.43721861398754236,
                -0.328533535109449,
                0.5171478106056387,
                0.23742736600151487,
                -0.04077333359978892,
                0.5879069085968677,
                0.8574262756534894,
                -0.8384507494531102,
                -0.41617610165819346,
                0.38940864159029326,
                -0.14993481288341073,
                -0.3281601664945352,
                -0.4536217751374509,
                -0.07472681106695693,
                0.6269702774092932,
                -0.9378316160406734,
                -0.4148710496474039,
                0.6140042815993195,
                0.27575455957774053,
                0.6461650102879901,
                -0.9746677131830159,
                -0.812345445412753,
                -0.747196116061365,
                0.8449103317239841,
                -0.038290742014027275,
                0.5722943671810756,
                0.8755631941793987,
                0.22120398907317887,
                -0.8568474650513391,
                -0.39811613166494686,
                -0.4734393735876373,
                -0.9898170141883057,
                0.6046719901858898,
                0.3086425770956753,
                0.4538827954639447,
                -0.6383480234651204,
                0.32669839728281547,
                -0.9435355379590177,
                -0.5630784838521311,
                0.88764786760025,
                0.41579828807099445,
                -0.38682438879512704,
                -0.45099339812472883,
                0.09378124681282993,
                0.12477789964578317,
                0.728357739446064,
                0.26247895697024476,
                0.56380860018157,
                -0.9921297580723946,
                -0.37145475924794014,
                0.1310083074271367,
                0.47275948834540665,
                -0.5539133612042844,
                -0.2844559418231556,
                -0.10530694122536516,
                1.0561168642985939,
                0.7155895238942326,
                -0.2670187339355731,
                -0.05086502622457245,
                -0.7938420312866155,
                -0.1973422867992039,
                0.08906443440963295,
                0.047770564631335624,
                -0.14008806569362367,
                0.2233081623859701,
                0.3961632100041819,
            ])),
        );

        let leaky_bucket = LeakyBucket::new(
            FRAME_CAPACITY,
            target_bitrate,
            target_framerate,
            (MIN_FRAME_BITS_PER_PIXEL * (resolution.get_area() as f64)) as u64,
        );

        BitrateController {
            qp_model: qp_model,
            key_frame_model: KeyFrameModel::new(),
            leaky_bucket: leaky_bucket,
            resolution: resolution,
            history: initial_history,
            in_flight: VecDeque::new(),
            sent_keyframe: false,
            original_target_size,
        }
    }

    pub fn tune(&mut self, target_bitrate: u64, target_framerate: u32) {
        self.leaky_bucket = LeakyBucket::new(
            FRAME_CAPACITY,
            target_bitrate,
            target_framerate,
            (MIN_FRAME_BITS_PER_PIXEL * (self.resolution.get_area() as f64)) as u64,
        );
    }

    pub fn get_qp(&mut self, min_qp: u32, max_qp: u32, mut force_keyframe: bool) -> u32 {
        if !self.sent_keyframe {
            force_keyframe = true;
            self.sent_keyframe = true;
        }

        // TODO: Should we adjust the budget size for key frames?
        let mut target_size = self.leaky_bucket.get_frame_budget() as f64;

        // The idea here is that having historical QP values and the actual frame sizes they
        // correspond to will give us a sense of the entropy of the scene.
        let mut input_vec: Vec<f64> = vec![];
        for history_entry in self.history.iter() {
            if history_entry.keyframe {
                input_vec.push(0.0);
                input_vec.push(history_entry.target_size);
            } else {
                input_vec.push(history_entry.qp_model_output);
                input_vec.push(history_entry.actual_size);
            }
        }

        target_size /= self.resolution.get_area() as f64;
        if force_keyframe {
            target_size *= KEYFRAME_FACTOR;
        }
        input_vec.push(target_size);

        let qp = if force_keyframe {
            let mut initial_history: VecDeque<BitrateControlHistory> = VecDeque::new();
            for _i in 0..HISTORY_SIZE {
                initial_history.push_back(BitrateControlHistory {
                    qp_model_output: 0.0,
                    target_size: self.original_target_size,
                    actual_size: self.original_target_size,
                    keyframe: false,
                });
            }
            self.history = initial_history;
            self.in_flight.clear();
            self.key_frame_model.forward(input_vec.clone())
        } else {
            self.qp_model.forward(input_vec.clone())[0]
        };

        self.in_flight.push_back((
            BitrateControlHistory {
                qp_model_output: qp,
                target_size: target_size,
                actual_size: 0.0,
                keyframe: force_keyframe,
            },
            input_vec,
        ));

        // QP output from model is -1.0 to 1.0, so interpolate to the correct QP range
        (((qp + 1.0) / 2.0) * ((max_qp - min_qp) as f64)) as u32 + min_qp
    }

    pub fn process_frame(&mut self, frame_len: u64) {
        // Update leaky bucket
        self.leaky_bucket.process_frame(frame_len);

        let (mut history_entry, input_vec) = self.in_flight.pop_front().unwrap();
        let actual_size = (frame_len as f64) * 8.0 / (self.resolution.get_area() as f64);
        history_entry.actual_size = actual_size;

        // Learn QP model.
        let grad_loss = ((actual_size / history_entry.target_size) - 1.0).clamp(-1.0, 1.0);
        if history_entry.keyframe {
            self.key_frame_model.forward(input_vec);
            self.key_frame_model.backward(vec![grad_loss], LEARNING_RATE);
        } else {
            self.qp_model.forward(input_vec);
            self.qp_model.backward(vec![grad_loss], LEARNING_RATE);
        }

        // Manage history
        let _ = self.history.pop_front();
        self.history.push_back(history_entry);
    }
}
