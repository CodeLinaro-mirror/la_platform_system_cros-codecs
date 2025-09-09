// Copyright 2022 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Utility functions used by several parts of this crate.
//!
//! This module is for anything that doesn't fit into the other top-level modules. Try not to add
//! new code here unless it really doesn't belong anywhere else.

use std::marker::Copy;
use std::ops::Add;
use std::ops::Div;
use std::ops::Mul;
use std::ops::Sub;
use std::os::fd::OwnedFd;

use crate::EncryptionSubsample;
use crate::Fourcc;
use crate::FrameLayout;
use crate::PlaneLayout;
use crate::Resolution;

pub fn align_up<T>(x: T, alignment: T) -> T
where
    T: Add<Output = T> + Sub<Output = T> + Div<Output = T> + Mul<Output = T> + From<u8> + Copy,
{
    ((x + alignment - T::from(1)) / alignment) * alignment
}

pub fn align_down<T>(x: T, alignment: T) -> T
where
    T: Div<Output = T> + Mul<Output = T> + From<u8> + Copy,
{
    (x / alignment) * alignment
}

// This is the formula we use to approximate the maximum compressed buffer size for a video frame.
pub fn buffer_size_for_area(width: u32, height: u32) -> u32 {
    let area = width * height;
    let mut buffer_size: u32 = 1024 * 1024;

    if area > 720 * 480 {
        buffer_size *= 2;
    }
    if area > 1920 * 1080 {
        buffer_size *= 2;
    }
    buffer_size
}

/// Finds the intersection of `range` with all ranges in `ranges`.
/// `ranges` must be sorted. Each range represents [begin, end).
pub fn find_intersections(range: (usize, usize), ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    for r in ranges {
        let max_start = std::cmp::max(r.0, range.0);
        let min_end = std::cmp::min(r.1, range.1);
        if max_start < min_end {
            result.push((max_start, min_end));
        }

        if r.1 >= range.1 {
            break;
        }
    }

    result
}

/// Returns true if `range` overlaps with any of the ranges in `ranges`.
/// Each range represents [begin, end).
pub fn range_overlaps_any(range: (usize, usize), ranges: &[(usize, usize)]) -> bool {
    !find_intersections(range, ranges).is_empty()
}

/// Converts a list of subsamples into a list of encrypted ranges, capping the maximum end.
/// The encrypted range that starts over max end is dropped.
pub fn encrypted_ranges_from(
    subsamples: &[EncryptionSubsample],
    max_end: usize,
) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut enc_start = 0;
    for subsample in subsamples {
        enc_start += subsample.clear_bytes;
        if enc_start >= max_end {
            break;
        }
        let enc_end = std::cmp::min(enc_start + subsample.encrypted_bytes, max_end);
        if subsample.encrypted_bytes > 0 {
            ranges.push((enc_start, enc_end));
        }
        enc_start = enc_end;
    }
    ranges
}

/// Converts a list of subsamples which is for the entire `bitstream[0..max_end]`
/// to encrypted ranges defined for the `bitstream[offset..]`.
pub fn relative_encrypted_ranges(
    subsamples: &[EncryptionSubsample],
    offset: usize,
    max_end: usize,
) -> Vec<(usize, usize)> {
    // First create non relative encrypted ranges.
    encrypted_ranges_from(subsamples, max_end)
        .into_iter()
        .filter_map(|(start, end)| {
            // Filter out encrypted range before `offset` or make the range values relative.
            if end <= offset {
                None
            } else {
                Some((start.saturating_sub(offset), end - offset))
            }
        })
        .collect()
}

/// Returns a list of subsamples for the given `range`.
/// The subsamples are for the entire bitstream.
/// The returned subsamples are for the range, that is, bitstream[range.0..range.1].
/// Returns an `Err` if an encrypted range within the `subsamples` list extends beyond the
/// `max_end` of the specified `range`. This indicates an inconsistency in the input data.
pub fn subsamples_for_range(
    range: (usize, usize),
    subsamples: &[EncryptionSubsample],
) -> Result<Vec<EncryptionSubsample>, String> {
    // Get the encrypted range for `bitstream[0..range.1]`.
    let encrypted_ranges = encrypted_ranges_from(subsamples, range.1);
    // Get the encrypted ranges in the range.
    let current_encrypted_ranges = find_intersections(range, &encrypted_ranges);
    let mut start = range.0;

    let mut current_subsamples = Vec::new();
    for e_range in current_encrypted_ranges {
        let (encrypted_start, encrypted_end) = e_range;
        current_subsamples.push(EncryptionSubsample {
            clear_bytes: encrypted_start - start,
            encrypted_bytes: encrypted_end - encrypted_start,
        });
        start = encrypted_end;
        if encrypted_end > range.1 {
            return Err("encrypted range exceeds the buffer range".into());
        }
    }
    Ok(current_subsamples)
}

/// Increments the counter in IV by inc for CTR cipher mode.
pub fn increment_iv(mut iv: [u8; 16], inc: u64) -> [u8; 16] {
    // IV must be a big endian (network order).
    // The last 64 bits is the block counter.
    // "IV" = 0xFFFFFFFFFFFFFFFF0000000000000000
    //                          └─block counter┘
    let mut counter = u64::from_be_bytes(iv[8..16].try_into().unwrap());
    counter = counter.wrapping_add(inc);
    iv[8..].copy_from_slice(&counter.to_be_bytes());
    iv
}

/// A structure that holds user-allocated memory for a frame as well as its layout.
#[derive(Debug)]
pub struct UserPtrFrame {
    pub buffers: Vec<*mut u8>,
    pub mem_layout: std::alloc::Layout,
    pub layout: FrameLayout,
}

impl UserPtrFrame {
    /// Allocate enough memory to back a NV12 frame of `size` dimension.
    pub fn new_nv12(size: Resolution) -> Self {
        /// Add what is needed to a value in order to make it a multiple of some alignment.
        macro_rules! align {
            ($n:expr, $r:expr) => {
                ($n + ($r - 1)) & !($r - 1)
            };
        }

        // Align according to VAAPI constraints.
        let width = align!(size.width, 16) as usize;
        let height = align!(size.height, 4) as usize;
        let stride = align!(width, 64);
        let uv_start = height * stride;
        let uv_size = (height / 2) * stride;

        Self::alloc(
            FrameLayout {
                format: (Fourcc::from(b"NV12"), 0),
                size: Resolution::from((width as u32, height as u32)),
                planes: vec![
                    PlaneLayout { buffer_index: 0, offset: 0, stride },
                    PlaneLayout { buffer_index: 0, offset: uv_start, stride },
                ],
            },
            uv_start.max(uv_size),
        )
    }

    pub fn alloc(layout: FrameLayout, buffer_size: usize) -> Self {
        let buffer_count = layout
            .planes
            .iter()
            .map(|plane| plane.buffer_index)
            .collect::<std::collections::HashSet<usize>>()
            .len();

        // SAFETY: the invariants of `Layout` are respected.
        let mem_layout =
            unsafe { std::alloc::Layout::from_size_align_unchecked(buffer_size, 4096) };

        let buffers = (0..buffer_count)
            .map(|_| {
                // SAFETY: the invariants of `Layout` are respected.
                unsafe { std::alloc::alloc(mem_layout) }
            })
            .collect();

        Self { buffers, mem_layout, layout }
    }
}

#[derive(Debug)]
pub struct DmabufFrame {
    pub fds: Vec<OwnedFd>,
    pub layout: FrameLayout,
}

impl Drop for UserPtrFrame {
    fn drop(&mut self) {
        for buffer in std::mem::take(&mut self.buffers).into_iter() {
            // Safe because we allocated the memory using `std::alloc::alloc`.
            unsafe { std::alloc::dealloc(buffer, self.mem_layout) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_intersections() {
        // Test case 1: No intersection
        let range1 = (10, 20);
        let ranges1 = vec![(30, 40), (50, 60)];
        assert_eq!(find_intersections(range1, &ranges1), vec![]);

        // Test case 2: Partial intersection
        let range2 = (10, 35);
        let ranges2 = vec![(20, 40), (50, 60)];
        assert_eq!(find_intersections(range2, &ranges2), vec![(20, 35)]);

        // Test case 3: Complete overlap
        let range3 = (20, 30);
        let ranges3 = vec![(10, 40), (50, 60)];
        assert_eq!(find_intersections(range3, &ranges3), vec![(20, 30)]);

        // Test case 4: Range contained within another range
        let range4 = (20, 30);
        let ranges4 = vec![(10, 40), (50, 60)];
        assert_eq!(find_intersections(range4, &ranges4), vec![(20, 30)]);

        // Test case 5: Multiple intersections
        let range5 = (10, 60);
        let ranges5 = vec![(20, 30), (40, 50)];
        assert_eq!(find_intersections(range5, &ranges5), vec![(20, 30), (40, 50)]);

        // Test case 6: Empty ranges vector
        let range6 = (10, 20);
        let ranges6 = &[];
        assert_eq!(find_intersections(range6, ranges6), vec![]);

        // Test case 7: Range with same start and end
        let range7 = (10, 10);
        let ranges7 = vec![(5, 15)];
        assert_eq!(find_intersections(range7, &ranges7), vec![]);

        // Test case 8: Range overlaps more the one ranges
        // Test case 8.1.
        let range8 = (30, 55);
        let ranges8 = vec![(10, 40), (50, 60)];
        assert_eq!(find_intersections(range8, &ranges8), vec![(30, 40), (50, 55)]);
        // Test case 8.2.
        let range8 = (30, 60);
        let ranges8 = vec![(10, 40), (50, 60)];
        assert_eq!(find_intersections(range8, &ranges8), vec![(30, 40), (50, 60)]);
        // Test case 8.3.
        let range8 = (30, 65);
        let ranges8 = vec![(10, 40), (50, 60), (60, 70)];
        assert_eq!(find_intersections(range8, &ranges8), vec![(30, 40), (50, 60), (60, 65)]);
        // Test case 8.4.
        let range8 = (30, 80);
        let ranges8 = vec![(10, 40), (50, 60), (60, 70)];
        assert_eq!(find_intersections(range8, &ranges8), vec![(30, 40), (50, 60), (60, 70)]);

        // Test case 9: Matches begin and end.
        let range9 = (40, 60);
        let ranges9 = vec![(10, 40), (50, 60)];
        assert_eq!(find_intersections(range9, &ranges9), vec![(50, 60)]);
    }

    #[test]
    fn test_range_overlaps_any() {
        // Test case 1: No overlap
        let range1 = (10, 20);
        let ranges1 = vec![(30, 40), (50, 60)];
        assert_eq!(range_overlaps_any(range1, &ranges1), false);

        // Test case 2: Overlap
        let range2 = (10, 35);
        let ranges2 = vec![(20, 40), (50, 60)];
        assert_eq!(range_overlaps_any(range2, &ranges2), true);

        // Test case 3: Empty ranges vector
        let range3 = (10, 20);
        let ranges3 = &[];
        assert_eq!(range_overlaps_any(range3, ranges3), false);

        // Test case 3: Matches begin and end.
        let range4 = (40, 45);
        let ranges4 = vec![(20, 40), (50, 60)];
        assert_eq!(range_overlaps_any(range4, &ranges4), false);

        let range4 = (40, 50);
        let ranges4 = vec![(20, 40), (50, 60)];
        assert_eq!(range_overlaps_any(range4, &ranges4), false);

        // Test case 4: Match begins
        let range5 = (50, 51);
        let ranges5 = vec![(20, 40), (50, 60)];
        assert_eq!(range_overlaps_any(range5, &ranges5), true);
    }

    #[test]
    fn test_encrypted_ranges_from() {
        let subsamples = vec![
            EncryptionSubsample { clear_bytes: 10, encrypted_bytes: 20 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 15 },
        ];

        // Test case 1: max_end is greater than the total size of subsamples
        let ranges1 = encrypted_ranges_from(&subsamples, 50);
        assert_eq!(ranges1, vec![(10, 30), (35, 50)]);

        // Test case 2: max_end is smaller than the total size of subsamples
        // This should not happen in product.
        let ranges2 = encrypted_ranges_from(&subsamples, 40);
        assert_eq!(ranges2, vec![(10, 30), (35, 40)]);

        // Test case 3: encrypted_bytes is zero
        let subsamples3 = vec![
            EncryptionSubsample { clear_bytes: 10, encrypted_bytes: 0 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 15 },
        ];
        let ranges3 = encrypted_ranges_from(&subsamples3, 50);
        assert_eq!(ranges3, vec![(15, 30)]);

        // Test case 4: max end is less than the second subsample start.
        let subsamples4 = subsamples;
        let ranges4 = encrypted_ranges_from(&subsamples4, 20);
        assert_eq!(ranges4, vec![(10, 20)]);

        // Test case 5: empty subsamples
        let subsamples5: &[EncryptionSubsample] = &[];
        let ranges5 = encrypted_ranges_from(subsamples5, 50);
        assert_eq!(ranges5, vec![]);
    }

    #[test]
    fn test_relative_encrypted_ranges() {
        // Test case 1: Standard subsamples.
        let subsamples1 = vec![
            EncryptionSubsample { clear_bytes: 10, encrypted_bytes: 20 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 15 },
        ];
        // Encrypted range is [(10, 30), (35, 50)].

        // Case 1.1: offset is smaller than the first encrypted range
        let ranges1 = relative_encrypted_ranges(&subsamples1, 5, 50);
        assert_eq!(ranges1, vec![(5, 25), (30, 45)]);

        // Case 1.2: offset is within the first encrypted range
        let ranges1 = relative_encrypted_ranges(&subsamples1, 15, 50);
        assert_eq!(ranges1, vec![(0, 15), (20, 35)]);

        // Case 1.3: offset is greater than the first encrypted range,
        // but smaller than the second
        let ranges1 = relative_encrypted_ranges(&subsamples1, 32, 50);
        assert_eq!(ranges1, vec![(3, 18)]);

        // Case 1.4: offset is greater than max_end.
        // This shouldn't happen in product.
        let ranges1 = relative_encrypted_ranges(&subsamples1, 60, 50);
        assert_eq!(ranges1, vec![]);

        // Case 1.5: offset is grater than the last encrypted range.
        let ranges1 = relative_encrypted_ranges(&subsamples1, 50, 60);
        assert_eq!(ranges1, vec![]);

        // Test case 2: Non encrypted range in the first subsample.
        let subsamples2 = vec![
            EncryptionSubsample { clear_bytes: 10, encrypted_bytes: 0 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 15 },
        ];
        // Encrypted range is (15, 30).

        // Case 2.1: offset is the middle of the first subsample.
        let ranges1 = relative_encrypted_ranges(&subsamples2, 5, 30);
        assert_eq!(ranges1, vec![(10, 25)]);

        // Case 2.3: offset is greater than the first subsample,
        // but smaller than the second
        let ranges1 = relative_encrypted_ranges(&subsamples2, 20, 30);
        assert_eq!(ranges1, vec![(0, 10)]);

        // Case 2.4: offset is grater than the last encrypted range.
        let ranges1 = relative_encrypted_ranges(&subsamples2, 30, 40);
        assert_eq!(ranges1, vec![]);

        // Test case 3: empty subsamples
        let subsamples3: &[EncryptionSubsample] = &[];
        let ranges3 = relative_encrypted_ranges(subsamples3, 5, 50);
        assert_eq!(ranges3, vec![]);
    }

    #[test]
    fn test_subsamples_for_range() {
        let subsamples1 = vec![
            EncryptionSubsample { clear_bytes: 10, encrypted_bytes: 20 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 15 },
        ];
        // Subsample layout:
        // |clear|encrypted|clear|encrypted|
        // 0     10        30    35        50

        // Teca case 1: The range intersects two subsamples.
        // Case 1.1: The range starts with the beginning of the first encrypted range.
        let range1 = (0, 40);
        let expected1 = vec![
            EncryptionSubsample { clear_bytes: 10, encrypted_bytes: 20 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 5 },
        ];
        assert_eq!(subsamples_for_range(range1, &subsamples1).unwrap(), expected1);

        // Case 1.2: The range starts with the middle of the first encrypted range.
        let range1 = (5, 40);
        let expected1 = vec![
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 20 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 5 },
        ];
        assert_eq!(subsamples_for_range(range1, &subsamples1).unwrap(), expected1);

        // Case 1.3: The range starts with the first encrypted range.
        let range1 = (15, 40);
        let expected1 = vec![
            EncryptionSubsample { clear_bytes: 0, encrypted_bytes: 15 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 5 },
        ];
        assert_eq!(subsamples_for_range(range1, &subsamples1).unwrap(), expected1);

        // Case 1.4: The range ends before the first encrypted range.
        let range1 = (0, 5);
        let expected1 = vec![];
        assert_eq!(subsamples_for_range(range1, &subsamples1).unwrap(), expected1);

        // case 1.5: The range covers the last subsample.
        let range1 = (15, 50);
        let expected1 = vec![
            EncryptionSubsample { clear_bytes: 0, encrypted_bytes: 15 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 15 },
        ];
        assert_eq!(subsamples_for_range(range1, &subsamples1).unwrap(), expected1);

        // Case 1.6: The range beyonds the last encrypted range.
        // This should not happen in product.
        let range1 = (50, 60);
        let expected1 = vec![];
        assert_eq!(subsamples_for_range(range1, &subsamples1).unwrap(), expected1);

        // Test case 2: The first subsample doesn't have encrypted range.
        let subsamples2 = vec![
            EncryptionSubsample { clear_bytes: 10, encrypted_bytes: 0 },
            EncryptionSubsample { clear_bytes: 5, encrypted_bytes: 15 },
        ];
        // Subsample layout:
        // |clear|clear|encrypted|
        // 0     10    15        30

        // Test case 2.1: No encrypted range.
        let range2 = (0, 15);
        let expected2 = vec![];
        assert_eq!(subsamples_for_range(range2, &subsamples2).unwrap(), expected2);
        // Test case 2.2: Combines the clear range.
        let range2 = (5, 20);
        let expected2 = vec![EncryptionSubsample { clear_bytes: 10, encrypted_bytes: 5 }];
        assert_eq!(subsamples_for_range(range2, &subsamples2).unwrap(), expected2);
    }

    #[test]
    fn test_increment_iv() {
        // Test case 1: Increment by 1
        let mut iv1: [u8; 16] = [0; 16];
        let result = increment_iv(iv1, 1);
        assert_eq!(
            result,
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            "Test Case 1 Failed: Increment by 1"
        );

        // Test case 2: Increment by a larger number
        let mut iv2: [u8; 16] = [0; 16];
        let result = increment_iv(iv2, 255);
        assert_eq!(
            result,
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255],
            "Test Case 2 Failed: Increment by 255"
        );

        // Test case 3: Increment that causes a rollover within the last byte
        let mut iv3: [u8; 16] = [0; 16];
        iv3[15] = 1;
        let result = increment_iv(iv3, 255);
        assert_eq!(
            result,
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0],
            "Test Case 3 Failed: Rollover within last byte"
        );

        // Test case 4: Increment with carry
        let mut iv4: [u8; 16] = [0; 16];
        iv4[15] = 0xff;
        let result = increment_iv(iv4, 1);
        assert_eq!(
            result,
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0],
            "Test Case 4 Failed: Increment with carry"
        );

        // Test case 5: Increment with two carries.
        let mut iv5: [u8; 16] = [0; 16];
        iv5[8] = 0x01;
        iv5[15] = 0x01;
        let result = increment_iv(iv5, 0xffff);
        assert_eq!(
            result,
            [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0],
            "Test Case 5 Failed: Increment with two carries"
        );

        // Test case 6: Overflow 8 bytes.
        let mut iv6_1: [u8; 16] = [0; 16];
        iv6_1[7] = 0x01;
        iv6_1[8..16].copy_from_slice(&u64::MAX.to_be_bytes());
        let result = increment_iv(iv6_1, 1);
        assert_eq!(
            result,
            [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            "Test Case 6.1 Failed: Overflow 8 bytes"
        );
        let mut iv6_2: [u8; 16] = [0; 16];
        iv6_2[7] = 0x01;
        iv6_2[8..16].copy_from_slice(&u64::MAX.to_be_bytes());
        let result = increment_iv(iv6_2, 2);
        assert_eq!(
            result,
            [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1],
            "Test Case 6.2 Failed: Overflow 8 bytes"
        );
    }
}
