// Copyright 2025 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#[cfg(test)]
#[allow(dead_code)]
mod tests {
    use cros_codecs_test_common::ccdec::execution_utils::run_ccdec_test_by_codec_group;
    use cros_codecs_test_common::ccdec::verification_test_vectors::H265_FILENAMES;

    #[test]
    fn main_part_1_1() {
        let filenames = H265_FILENAMES
            .get("main_part_1_1")
            .expect("No test vectors found for main_part_1_1 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_1_1",
        );
    }

    #[test]
    fn main_part_1_2() {
        let filenames = H265_FILENAMES
            .get("main_part_1_2")
            .expect("No test vectors found for main_part_1_2 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_1_2",
        );
    }

    #[test]
    fn main_part_1_3() {
        let filenames = H265_FILENAMES
            .get("main_part_1_3")
            .expect("No test vectors found for main_part_1_3 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_1_3",
        );
    }

    #[test]
    fn main_part_1_4() {
        let filenames = H265_FILENAMES
            .get("main_part_1_4")
            .expect("No test vectors found for main_part_1_4 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_1_4",
        );
    }

    #[test]
    fn main_part_2_1() {
        let filenames = H265_FILENAMES
            .get("main_part_2_1")
            .expect("No test vectors found for main_part_2_1 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_2_1",
        );
    }

    #[test]
    fn main_part_2_2() {
        let filenames = H265_FILENAMES
            .get("main_part_2_2")
            .expect("No test vectors found for main_part_2_2 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_2_2",
        );
    }

    #[test]
    fn main_part_2_3() {
        let filenames = H265_FILENAMES
            .get("main_part_2_3")
            .expect("No test vectors found for main_part_2_3 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_2_3",
        );
    }

    #[test]
    fn main_part_2_4() {
        let filenames = H265_FILENAMES
            .get("main_part_2_4")
            .expect("No test vectors found for main_part_2_4 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_2_4",
        );
    }

    #[test]
    fn main_part_3_1() {
        let filenames = H265_FILENAMES
            .get("main_part_3_1")
            .expect("No test vectors found for main_part_3_1 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_3_1",
        );
    }

    #[test]
    fn main_part_3_2() {
        let filenames = H265_FILENAMES
            .get("main_part_3_2")
            .expect("No test vectors found for main_part_3_2 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_3_2",
        );
    }

    #[test]
    fn main_part_3_3() {
        let filenames = H265_FILENAMES
            .get("main_part_3_3")
            .expect("No test vectors found for main_part_3_3 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_3_3",
        );
    }

    #[test]
    fn main_part_3_4() {
        let filenames = H265_FILENAMES
            .get("main_part_3_4")
            .expect("No test vectors found for main_part_3_4 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_3_4",
        );
    }

    #[test]
    fn main_part_4_1() {
        let filenames = H265_FILENAMES
            .get("main_part_4_1")
            .expect("No test vectors found for main_part_4_1 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_4_1",
        );
    }

    #[test]
    fn main_part_4_2() {
        let filenames = H265_FILENAMES
            .get("main_part_4_2")
            .expect("No test vectors found for main_part_4_2 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_4_2",
        );
    }

    #[test]
    fn main_part_4_3() {
        let filenames = H265_FILENAMES
            .get("main_part_4_3")
            .expect("No test vectors found for main_part_4_3 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::main_part_4_3",
        );
    }
}
