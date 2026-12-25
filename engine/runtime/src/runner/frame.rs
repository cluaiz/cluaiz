//! One message on the pipe between the server and a model process: 4 bytes of magic, the length of its
//! JSON, the length of the data after it (pictures and sound), the JSON, the data. A reader that sees a
//! wrong magic, a length over its limit or an end inside a frame reports an error; the pipe is then given
//! up, never searched for a next good frame.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

const MAGIC: [u8; 4] = *b"CzR\x01";
const HEADER: usize = 12;

/// Most bytes a reader takes for one frame
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub text: u32,
    pub data: u32,
}

/// What the server takes from a model process: text and reports only
pub(crate) const FROM_RUNNER: Limits = Limits { text: 16 << 20, data: 0 };
/// What a model process takes from the server: prompts and decoded media
pub(crate) const TO_RUNNER: Limits = Limits { text: 256 << 20, data: u32::MAX };

/// The 12 bytes before a frame's content; an error when it would be over the reader's limits
fn header(text: usize, data: usize, limits: Limits) -> io::Result<[u8; HEADER]> {
    let within = |n: usize, most: u32| u32::try_from(n).ok().filter(|&n| n <= most);
    let (Some(text), Some(data)) = (within(text, limits.text), within(data, limits.data)) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("a message of {text} + {data} bytes is too large for a model process")));
    };
    let mut header = [0; HEADER];
    header[..4].copy_from_slice(&MAGIC);
    header[4..8].copy_from_slice(&text.to_le_bytes());
    header[8..].copy_from_slice(&data.to_le_bytes());
    Ok(header)
}

/// A frame up to its `data` bytes, which the caller writes after it
pub(crate) fn encode(message: &impl serde::Serialize, data: usize, limits: Limits) -> io::Result<Vec<u8>> {
    let mut frame = vec![0; HEADER];
    serde_json::to_writer(&mut frame, message)?;
    let header = header(frame.len() - HEADER, data, limits)?;
    frame[..HEADER].copy_from_slice(&header);
    Ok(frame)
}

/// The next frame's JSON and data; `None` when the pipe ended between two frames. `progress` counts up when
/// a frame begins and again when it is complete, so an odd value is a frame being read.
pub(crate) fn read(input: &mut impl Read, limits: Limits, progress: &AtomicU64) -> io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    let mut header = [0; HEADER];
    loop {
        match input.read(&mut header[..1]) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    progress.fetch_add(1, Ordering::AcqRel);
    input.read_exact(&mut header[1..])?;
    if header[..4] != MAGIC {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a damaged message (wrong start)"));
    }
    let length = |at: usize| u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
    let (text, data) = (length(4), length(8));
    if text > limits.text || data > limits.data {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("a damaged message ({text} + {data} bytes)")));
    }
    let frame = (part(input, text)?, part(input, data)?);
    progress.fetch_add(1, Ordering::AcqRel);
    Ok(Some(frame))
}

/// Exactly `length` bytes. Memory grows with what arrives, not with what the header promises.
fn part(input: &mut impl Read, length: u32) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(length.min(64 * 1024) as usize);
    input.by_ref().take(u64::from(length)).read_to_end(&mut bytes)?;
    if bytes.len() < length as usize {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "a message was cut off"));
    }
    Ok(bytes)
}

/// Writes PCM samples as little-endian bytes in small pieces
pub(crate) fn write_samples(output: &mut impl Write, samples: &[f32]) -> io::Result<()> {
    let mut piece = Vec::with_capacity(4096 * 4);
    for samples in samples.chunks(4096) {
        piece.clear();
        samples.iter().for_each(|sample| piece.extend_from_slice(&sample.to_le_bytes()));
        output.write_all(&piece)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(bytes: &[u8], limits: Limits) -> io::Result<Option<(Vec<u8>, Vec<u8>)>> {
        read(&mut &bytes[..], limits, &AtomicU64::new(0))
    }

    #[test]
    fn frames_come_back_one_after_the_other_and_a_clean_end_is_no_error() {
        let mut pipe = encode(&"one", 0, FROM_RUNNER).unwrap();
        pipe.extend(encode(&"two", 0, FROM_RUNNER).unwrap());
        let (mut input, progress) = (&pipe[..], AtomicU64::new(0));
        assert_eq!(read(&mut input, FROM_RUNNER, &progress).unwrap().unwrap().0, b"\"one\"");
        assert_eq!(read(&mut input, FROM_RUNNER, &progress).unwrap().unwrap().0, b"\"two\"");
        assert!(read(&mut input, FROM_RUNNER, &progress).unwrap().is_none());
        assert_eq!(progress.load(Ordering::Acquire), 4);
    }

    #[test]
    fn a_frame_cut_at_any_byte_is_an_error() {
        let frame = encode(&"text", 0, FROM_RUNNER).unwrap();
        for cut in 1..frame.len() {
            assert!(read_all(&frame[..cut], FROM_RUNNER).is_err(), "cut after {cut} bytes");
        }
    }

    #[test]
    fn a_stray_print_and_a_length_over_the_limit_are_errors() {
        let mut printed = b"ggml: hello\n".to_vec();
        printed.extend(encode(&"text", 0, FROM_RUNNER).unwrap());
        assert!(read_all(&printed, FROM_RUNNER).is_err());
        let huge = [&MAGIC[..], &u32::MAX.to_le_bytes(), &0u32.to_le_bytes()].concat();
        assert!(read_all(&huge, FROM_RUNNER).is_err());
        // Within the limit but never sent: an error at the end of the pipe, and no memory for it before
        let promised = [&MAGIC[..], &FROM_RUNNER.text.to_le_bytes(), &0u32.to_le_bytes(), b"abc"].concat();
        assert_eq!(read_all(&promised, FROM_RUNNER).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert!(header(FROM_RUNNER.text as usize + 1, 0, FROM_RUNNER).is_err());
    }
}
