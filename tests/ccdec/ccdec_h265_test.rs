// Copyright 2025 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#[cfg(test)]
#[allow(dead_code)]
mod tests {
    use cros_codecs_test_common::ccdec::execution_utils::run_ccdec_test_by_codec_group;
    use cros_codecs_test_common::ccdec::verification_test_vectors::H265_FILENAMES;
    use cros_codecs_test_common::ccdec::verification_test_vectors::H265_FILES_FROM_BUGS;
    use cros_codecs_test_common::ccdec::verification_test_vectors::H265_FILES_KNOWN_FAILURES;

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

    #[test]
    fn bugs_239819547() {
        let filenames = H265_FILES_FROM_BUGS
            .get("239819547")
            .expect("No test vectors found for 239819547 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_239819547",
        );
    }

    #[test]
    fn bugs_239927523() {
        let filenames = H265_FILES_FROM_BUGS
            .get("239927523")
            .expect("No test vectors found for 239927523 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_239927523",
        );
    }

    #[test]
    fn bugs_239936640() {
        let filenames = H265_FILES_FROM_BUGS
            .get("239936640")
            .expect("No test vectors found for 239936640 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_239936640",
        );
    }

    #[test]
    fn bugs_241775056() {
        let filenames = H265_FILES_FROM_BUGS
            .get("241775056")
            .expect("No test vectors found for 241775056 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_241775056",
        );
    }

    #[test]
    fn bugs_241731431() {
        let filenames = H265_FILES_FROM_BUGS
            .get("241731431")
            .expect("No test vectors found for 241731431 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_241731431",
        );
    }

    #[test]
    fn bugs_241733687() {
        let filenames = H265_FILES_FROM_BUGS
            .get("241733687")
            .expect("No test vectors found for 241733687 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_241733687",
        );
    }

    #[test]
    fn bugs_241727534() {
        let filenames = H265_FILES_FROM_BUGS
            .get("241727534")
            .expect("No test vectors found for 241727534 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_241727534",
        );
    }

    #[test]
    fn bugs_241731425() {
        let filenames = H265_FILES_FROM_BUGS
            .get("241731425")
            .expect("No test vectors found for 241731425 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_241731425",
        );
    }

    #[test]
    fn bugs_241772308() {
        let filenames = H265_FILES_FROM_BUGS
            .get("241772308")
            .expect("No test vectors found for 241772308 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_241772308",
        );
    }

    #[test]
    fn bugs_242708185() {
        let filenames = H265_FILES_FROM_BUGS
            .get("242708185")
            .expect("No test vectors found for 242708185 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_242708185",
        );
    }

    #[test]
    fn bugs_251179086() {
        let filenames = H265_FILES_FROM_BUGS
            .get("251179086")
            .expect("No test vectors found for 251179086 group");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::bugs_251179086",
        );
    }

    #[test]
    fn confwin_a_sony_1() {
        let filenames = H265_FILES_KNOWN_FAILURES
            .get("CONFWIN_A_Sony_1")
            .expect("No test vectors found for CONFWIN_A_Sony_1");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::confwin_a_sony_1",
        );
    }

    #[test]
    fn rap_b_bossen_2() {
        let filenames = H265_FILES_KNOWN_FAILURES
            .get("RAP_B_Bossen_2")
            .expect("No test vectors found for RAP_B_Bossen_2");
        run_ccdec_test_by_codec_group(
            filenames,
            "h265",
            "ccdec_h265_test:ccdec_h265_test#tests::rap_b_bossen_2",
        );
    }
}
