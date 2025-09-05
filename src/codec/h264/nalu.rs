// Copyright 2023 The ChromiumOS Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::borrow::Cow;
use std::fmt::Debug;
use std::io::Cursor;
use std::io::Seek;
use std::io::SeekFrom;

#[allow(clippy::len_without_is_empty)]
pub trait Header: Sized {
    /// Parse the NALU header, returning it.
    fn parse<T: AsRef<[u8]>>(cursor: &mut Cursor<T>) -> Result<Self, String>;
    /// Whether this header type indicates EOS.
    fn is_end(&self) -> bool;
    /// The length of the header.
    fn len(&self) -> usize;
}

#[derive(Debug)]
pub struct Nalu<'a, U> {
    pub header: U,
    /// The mapping that backs this NALU. Possibly shared with the other NALUs
    /// in the Access Unit.
    pub data: Cow<'a, [u8]>,

    pub size: usize,
    pub offset: usize,
}

impl<'a, U> Nalu<'a, U>
where
    U: Debug + Header,
{
    /// Finds the next Annex B encoded NAL unit.
    pub fn next(cursor: &mut Cursor<&'a [u8]>) -> Result<Nalu<'a, U>, String> {
        // ASCII illustration to explain the following variables.
        // |...|...|0x(00)000001|.... NALU ...|0x(00)000001|....|
        //     ^   ^            ^             ^
        //     |   |            |             |
        //     pos |            nalu_offset   |
        //         start_code_offset          next_start_code_offset

        let bitstream = cursor.clone().into_inner();
        let pos = usize::try_from(cursor.position()).map_err(|err| err.to_string())?;

        // Find the start code for this NALU
        let start_code = match Nalu::<'a, U>::find_start_code(cursor, pos) {
            Some(sc) => sc,
            None => return Err("No NAL found".into()),
        };

        let start_code_offset = start_code.0;
        let start_code_size = start_code.1;

        let nalu_offset = start_code_offset + start_code_size;

        // Set the bitstream position to the start of the current NALU for parsing.
        cursor.set_position(u64::try_from(nalu_offset).map_err(|err| err.to_string())?);

        let hdr = U::parse(cursor)?;

        // Find the start of the subsequent NALU.
        let next_start_code_offset = match Nalu::<'a, U>::find_start_code(cursor, nalu_offset) {
            Some(sc) => sc.0,
            None => {
                let cur_pos = cursor.position();
                let end_pos = cursor.seek(SeekFrom::End(0)).map_err(|err| err.to_string())?;
                let _ = cursor.seek(SeekFrom::Start(cur_pos)).map_err(|err| err.to_string())?;
                end_pos as usize
            } // Whatever data is left must be part of the current NALU
        };

        // B.1.1 Byte stream NAL unit syntax
        // Reduce the NALU size by trailing zero byte in NALU.
        let mut trailing_zero_byte = 0;
        while next_start_code_offset - trailing_zero_byte - 1 > nalu_offset
            && cursor.get_ref()[next_start_code_offset - trailing_zero_byte - 1] == 00
        {
            trailing_zero_byte += 1;
        }

        let nal_size = if hdr.is_end() {
            // the NALU is comprised of only the header
            hdr.len()
        } else {
            next_start_code_offset - trailing_zero_byte - nalu_offset
        };

        // Set the bitstream position to the next start offset for the caller to know the number of read byts.
        cursor.set_position(u64::try_from(next_start_code_offset).map_err(|err| err.to_string())?);

        Ok(Nalu {
            header: hdr,
            data: Cow::from(&bitstream[start_code_offset..nalu_offset + nal_size]),
            size: nal_size,
            offset: start_code_size,
        })
    }
}

impl<'a, U> Nalu<'a, U>
where
    U: Debug,
{
    /// Finds the start code from `offset` and returns the offset of the start code with the bytes
    /// of the start code (3 or 4). None is returned when no start code is found.
    fn find_start_code(data: &mut Cursor<&'a [u8]>, offset: usize) -> Option<(usize, usize)> {
        // discard all zeroes until the start code pattern is found
        let pos =
            data.get_ref()[offset..].windows(3).position(|window| window == [0x00, 0x00, 0x01]);
        if pos.is_none() {
            return None;
        }

        let pos = pos.unwrap();
        if pos > 0 && data.get_ref()[offset + pos - 1] == 0x00 {
            // Four byte start code.
            return Some((offset + pos - 1, 4));
        }

        Some((pos + offset, 3))
    }

    pub fn into_owned(self) -> Nalu<'static, U> {
        Nalu {
            header: self.header,
            size: self.size,
            offset: self.offset,
            data: Cow::Owned(self.data.into_owned()),
        }
    }
}

impl<'a, U> AsRef<[u8]> for Nalu<'a, U> {
    fn as_ref(&self) -> &[u8] {
        &self.data[self.offset..self.offset + self.size]
    }
}

#[cfg(test)]
mod tests {
    use crate::codec::h264::parser::Nalu as H264Nalu;
    use crate::codec::h264::parser::NaluHeader as H264NaluHeader;
    use std::io::Cursor;

    fn create_clear_bitstream(four_byte_start_code: bool) -> (Vec<u8>, Vec<usize>, Vec<usize>) {
        const IDR_SIZE: u8 = 20;
        const SEI_SIZE: u8 = 10;
        let mut bitstream = Vec::new();
        let mut start_code_offsets = Vec::new();
        let mut nalu_sizes = Vec::new();
        let start_code: &[u8] =
            if four_byte_start_code { &[0x00, 0x00, 0x00, 0x01] } else { &[0x00, 0x00, 0x01] };
        // First NALU
        start_code_offsets.push(0);
        bitstream.extend_from_slice(start_code); // start code
        let nalu_begin = bitstream.len();
        bitstream.extend_from_slice(&[0x05]); // NALU type = 5, IDR slice.
        bitstream.extend_from_slice(&(0..IDR_SIZE).collect::<Vec<_>>().as_slice()); // IDR data
        nalu_sizes.push(bitstream.len() - nalu_begin);
        if four_byte_start_code {
            bitstream.extend_from_slice(&[0x0, 0x0, 0x0]); // trailing bits 000.
        }
        start_code_offsets.push(bitstream.len());
        bitstream.extend_from_slice(start_code); // start code
        let nalu_begin = bitstream.len();
        bitstream.extend_from_slice(&[0x06]); // NALU type = 6, SEI
        bitstream.extend_from_slice(&(0..SEI_SIZE).collect::<Vec<_>>().as_slice()); // SEI data
        nalu_sizes.push(bitstream.len() - nalu_begin);

        (bitstream, start_code_offsets, nalu_sizes)
    }

    fn find_start_code(four_byte_start_code: bool) {
        let (bitstream, start_code_offsets, _) = create_clear_bitstream(four_byte_start_code);
        let bitstream = bitstream.as_slice();
        let start_code_size = if four_byte_start_code { 4 } else { 3 };

        let mut cursor = Cursor::new(bitstream);
        let sc = H264Nalu::find_start_code(&mut cursor, 0);
        assert!(sc.is_some());
        let (sc_offset, sc_size) = sc.unwrap();
        assert_eq!(sc_offset, start_code_offsets[0]);
        assert_eq!(sc_size, start_code_size);
        let sc2 = H264Nalu::find_start_code(&mut cursor, 0);
        assert_eq!(sc, sc2);

        const K_OFFSET: usize = 8;
        let sc = H264Nalu::find_start_code(&mut cursor, K_OFFSET);
        assert!(sc.is_some());
        let (sc_offset, sc_size) = sc.unwrap();
        assert_eq!(sc_offset, start_code_offsets[1]);
        assert_eq!(sc_size, start_code_size);

        cursor = Cursor::new(&bitstream[K_OFFSET..]);
        let sc = H264Nalu::find_start_code(&mut cursor, 0);
        assert!(sc.is_some());
        let (sc_offset, sc_size) = sc.unwrap();
        assert_eq!(sc_offset, start_code_offsets[1] - K_OFFSET);
        assert_eq!(sc_size, start_code_size);

        let sc = H264Nalu::find_start_code(&mut cursor, sc_offset + sc_size);
        assert!(sc.is_none());
    }

    #[test]
    fn find_start_code_3byte_start_code_stream() {
        find_start_code(false);
    }
    #[test]
    fn find_start_code_4byte_start_code_stream() {
        find_start_code(true);
    }

    fn nalu_next(four_byte_start_code: bool) {
        let (bitstream, _, nalu_sizes) = create_clear_bitstream(four_byte_start_code);
        let bitstream = bitstream.as_slice();
        let bitstream_len = bitstream.len();
        let mut cursor = Cursor::new(bitstream);
        let nalu = H264Nalu::next(&mut cursor);
        assert!(nalu.is_ok());
        let nalu = nalu.unwrap();
        assert_eq!(nalu.header.type_ as u8, 5); // IDR slice
        assert_eq!(nalu.size, nalu_sizes[0]);

        let nalu = H264Nalu::next(&mut cursor);
        assert!(nalu.is_ok());
        let nalu = nalu.unwrap();
        assert_eq!(nalu.header.type_ as u8, 6); // SEI
        assert_eq!(nalu.size, nalu_sizes[1]);

        let nalu = H264Nalu::next(&mut cursor);
        assert!(nalu.is_err());
    }

    #[test]
    fn nalu_next_3byte_start_code_stream() {
        nalu_next(false)
    }

    #[test]
    fn nalu_next_4byte_start_code_stream() {
        nalu_next(true)
    }
}
