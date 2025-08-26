// Copyright 2025 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#[cfg(test)]
mod tests {

    #[cfg(feature = "v4l2")]
    use cros_codecs::image_processing::*;
    #[cfg(feature = "v4l2")]
    use std::ptr;
    #[cfg(feature = "v4l2")]
    use std::time::Instant;

    #[cfg(feature = "v4l2")]
    const K_NUMBER_OF_TEST_CYCLES: u64 = 2000;
    #[cfg(feature = "v4l2")]
    const K_WIDTH: usize = 480;
    #[cfg(feature = "v4l2")]
    const K_HEIGHT: usize = 288;
    #[cfg(feature = "v4l2")]
    const K_ADDR_ALIGN: usize = 16;

    #[test]
    #[cfg(feature = "v4l2")]
    fn test_mm21_to_nv12_correctness() {
        let test_input = include_bytes!("../src/test_data/puppets-480x270_20230825.mm21.yuv");
        let test_expected_output =
            include_bytes!("../src/test_data/puppets-480x270_20230825.nv12.yuv");

        // Byte align test input.
        let mut aligned_input = vec![0u8; test_input.len() + K_ADDR_ALIGN];
        let mut index = K_ADDR_ALIGN - (ptr::addr_of!(aligned_input[0]) as usize % K_ADDR_ALIGN);
        let input_data = aligned_input.get_mut(index..(index + test_input.len())).unwrap();
        input_data.copy_from_slice(test_input);

        // Byte align test output.
        let mut aligned_output = vec![0u8; test_input.len() + K_ADDR_ALIGN];
        index = K_ADDR_ALIGN - (ptr::addr_of!(aligned_output[0]) as usize % K_ADDR_ALIGN);
        let output_data = aligned_output.get_mut(index..(index + test_input.len())).unwrap();
        let (test_y_output, test_uv_output) = output_data.split_at_mut(output_data.len() * 2 / 3);

        let _ = mm21_to_nv12(
            &input_data[..(test_input.len() * 2 / 3)],
            K_WIDTH,
            test_y_output,
            K_WIDTH,
            &input_data[(test_input.len() * 2 / 3)..],
            K_WIDTH,
            test_uv_output,
            K_WIDTH,
            K_WIDTH,
            K_HEIGHT as isize,
        );

        assert_eq!(output_data, *test_expected_output);
    }

    #[test]
    #[cfg(feature = "v4l2")]
    fn test_mm21_to_nv12_perf() {
        let test_input = include_bytes!("../src/test_data/puppets-480x270_20230825.mm21.yuv");
        let test_expected_output =
            include_bytes!("../src/test_data/puppets-480x270_20230825.nv12.yuv");

        // Byte align test input.
        let mut aligned_input = vec![0u8; test_input.len() + K_ADDR_ALIGN];
        let mut index = K_ADDR_ALIGN - (ptr::addr_of!(aligned_input[0]) as usize % K_ADDR_ALIGN);
        let input_data = aligned_input.get_mut(index..(index + test_input.len())).unwrap();
        input_data.copy_from_slice(test_input);

        // Byte align test output.
        let mut aligned_output = vec![0u8; test_input.len() + K_ADDR_ALIGN];
        index = K_ADDR_ALIGN - (ptr::addr_of!(aligned_output[0]) as usize % K_ADDR_ALIGN);
        let output_data = aligned_output.get_mut(index..(index + test_input.len())).unwrap();
        let (test_y_output, test_uv_output) = output_data.split_at_mut(output_data.len() * 2 / 3);

        let start_time = Instant::now();
        for _cycle in 0..K_NUMBER_OF_TEST_CYCLES {
            let _ = mm21_to_nv12(
                &input_data[..(test_input.len() * 2 / 3)],
                K_WIDTH,
                test_y_output,
                K_WIDTH,
                &input_data[(test_input.len() * 2 / 3)..],
                K_WIDTH,
                test_uv_output,
                K_WIDTH,
                K_WIDTH,
                K_HEIGHT as isize,
            );
        }

        let duration_us = ((Instant::now() - start_time).as_micros()) as f64;

        let fps = K_NUMBER_OF_TEST_CYCLES as f64 / (duration_us / 1000000f64);

        println!("MM21 to NV12 Perf Test Results");
        println!("-----------------------------------");
        println!("Frames Decoded: {}", K_NUMBER_OF_TEST_CYCLES);
        println!("TotalDurationMs: {}", duration_us);
        println!("FramesPerSecond: {}\n\n", fps);

        assert_eq!(output_data, *test_expected_output);
    }

    #[test]
    #[cfg(feature = "v4l2")]
    fn test_i420_to_nv12_correctness() {
        let test_input = include_bytes!("../src/test_data/puppets-480x270_20230825.i420.yuv");
        let test_expected_output =
            include_bytes!("../src/test_data/puppets-480x270_20230825.nv12.yuv");

        let mut test_output = vec![0u8; test_input.len()];
        let (test_y_output, test_uv_output) = test_output.split_at_mut(test_input.len() * 2 / 3);

        i420_to_nv12(
            &test_input[..test_input.len() * 2 / 3],
            K_WIDTH,
            test_y_output,
            K_WIDTH,
            &test_input[(test_input.len() * 2 / 3)..(test_input.len() * 5 / 6)],
            K_WIDTH / 2,
            &test_input[(test_input.len() * 5 / 6)..],
            K_WIDTH / 2,
            test_uv_output,
            K_WIDTH,
            K_WIDTH,
            K_HEIGHT,
        );

        assert_eq!(test_output, *test_expected_output);
    }

    #[test]
    #[cfg(feature = "v4l2")]
    fn test_i420_to_nv12_perf() {
        let test_input = include_bytes!("../src/test_data/puppets-480x270_20230825.i420.yuv");
        let test_expected_output =
            include_bytes!("../src/test_data/puppets-480x270_20230825.nv12.yuv");

        let mut test_output = vec![0u8; test_input.len()];
        let (test_y_output, test_uv_output) = test_output.split_at_mut(test_input.len() * 2 / 3);

        let start_time = Instant::now();
        for _cycle in 0..K_NUMBER_OF_TEST_CYCLES {
            i420_to_nv12(
                &test_input[..test_input.len() * 2 / 3],
                K_WIDTH,
                test_y_output,
                K_WIDTH,
                &test_input[(test_input.len() * 2 / 3)..(test_input.len() * 5 / 6)],
                K_WIDTH / 2,
                &test_input[(test_input.len() * 5 / 6)..],
                K_WIDTH / 2,
                test_uv_output,
                K_WIDTH,
                K_WIDTH,
                K_HEIGHT,
            );
        }

        let duration_us = ((Instant::now() - start_time).as_micros()) as f64;

        let fps = K_NUMBER_OF_TEST_CYCLES as f64 / (duration_us / 1000000f64);

        println!("I420 to NV12 Perf Test Results");
        println!("-----------------------------------");
        println!("Frames Decoded: {K_NUMBER_OF_TEST_CYCLES}");
        println!("TotalDurationMs: {duration_us}");
        println!("FramesPerSecond: {fps}\n\n");

        assert_eq!(test_output, *test_expected_output);
    }
}
