//! Bound protected stdio frames before allocating/parsing their complete JSON.
use std::io::{self, BufRead, Read};

pub(super) fn line(reader: &mut impl BufRead, limit: Option<usize>) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let count = match limit {
        Some(limit) => reader.take((limit as u64).saturating_add(1)).read_until(b'\n',&mut bytes)?,
        None => reader.read_until(b'\n',&mut bytes)?,
    };
    if count == 0 { return Ok(None); }
    if limit.is_some_and(|limit|count > limit || bytes.last() != Some(&b'\n')) {
        return Err(io::Error::new(io::ErrorKind::InvalidData,"MCP frame exceeds its bound or is incomplete"));
    }
    String::from_utf8(bytes).map(Some).map_err(|_|io::Error::new(io::ErrorKind::InvalidData,"Invalid MCP UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_frames_stop_reading_at_the_bound() {
        let mut source = io::Cursor::new(vec![b'x';10000]);
        assert!(line(&mut source,Some(64)).is_err());
        assert_eq!(source.position(),65);
        assert!(line(&mut io::Cursor::new(b"{}"),Some(64)).is_err());
        assert!(line(&mut io::Cursor::new([0xff,b'\n']),Some(64)).is_err());
    }
    #[test]
    fn frames_preserve_unicode_and_do_not_consume_the_next_message() -> io::Result<()> {
        let mut source = io::Cursor::new("हिंदी\n{}\n".as_bytes());
        assert_eq!(line(&mut source,Some(64))?,Some("हिंदी\n".into()));
        assert_eq!(line(&mut source,Some(3))?,Some("{}\n".into()));
        assert_eq!(line(&mut source,Some(3))?,None);
        assert_eq!(line(&mut io::Cursor::new(b"{}"),None)?,Some("{}".into()));
        Ok(())
    }
}
