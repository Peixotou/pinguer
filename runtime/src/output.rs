//! Buffered standard output (STANDARD_LIBRARY.md §2).

use std::io::{self, Write};

/// Bytes waiting to be written to standard output, at most
/// [`Buffer::CAPACITY`]. The buffer is written out when the next bytes do
/// not fit and when it is flushed; bytes that would fill a whole buffer are
/// written directly after it, so the order of the output is kept.
pub struct Buffer {
    bytes: [u8; Buffer::CAPACITY],
    len: usize,
}

impl Buffer {
    /// The size of the buffer, 8 KiB.
    pub const CAPACITY: usize = 8 * 1024;

    /// An empty buffer.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [0; Self::CAPACITY],
            len: 0,
        }
    }

    /// The bytes not yet written out.
    #[must_use]
    pub fn pending(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or_default()
    }

    /// Adds `bytes` to the output, writing to `sink` what no longer fits.
    ///
    /// # Errors
    ///
    /// Returns the error of a write to `sink`.
    pub fn write(&mut self, bytes: &[u8], sink: &mut impl Write) -> io::Result<()> {
        if bytes.len() > Self::CAPACITY - self.len {
            self.write_out(sink)?;
        }
        if bytes.len() >= Self::CAPACITY {
            return sink.write_all(bytes);
        }
        let end = self.len + bytes.len();
        if let Some(room) = self.bytes.get_mut(self.len..end) {
            room.copy_from_slice(bytes);
            self.len = end;
        }
        Ok(())
    }

    /// Writes the pending bytes to `sink` and flushes it.
    ///
    /// # Errors
    ///
    /// Returns the error of the write or of the flush.
    pub fn flush(&mut self, sink: &mut impl Write) -> io::Result<()> {
        self.write_out(sink)?;
        sink.flush()
    }

    /// Writes the pending bytes to `sink`. They are no longer pending even
    /// if the write fails: the program then ends.
    fn write_out(&mut self, sink: &mut impl Write) -> io::Result<()> {
        let len = std::mem::take(&mut self.len);
        sink.write_all(self.bytes.get(..len).unwrap_or_default())
    }
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sink that records each write and flush.
    #[derive(Default)]
    struct Recorder {
        writes: Vec<Vec<u8>>,
        flushes: usize,
    }

    impl Write for Recorder {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.writes.push(bytes.to_vec());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    impl Recorder {
        fn output(&self) -> Vec<u8> {
            self.writes.concat()
        }
    }

    /// A sink whose writes or flushes fail.
    struct Failing {
        on_flush: bool,
    }

    impl Write for Failing {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.on_flush {
                Ok(bytes.len())
            } else {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::StorageFull.into())
        }
    }

    #[test]
    fn small_writes_wait_for_the_flush() {
        let mut buffer = Buffer::new();
        let mut sink = Recorder::default();
        for bytes in [&b"one"[..], b" ", b"two\n", b""] {
            assert!(buffer.write(bytes, &mut sink).is_ok());
        }
        assert!(sink.writes.is_empty());
        assert_eq!(buffer.pending(), b"one two\n");
        assert!(buffer.flush(&mut sink).is_ok());
        assert_eq!(sink.output(), b"one two\n");
        assert_eq!(sink.flushes, 1);
        assert!(buffer.pending().is_empty());
    }

    #[test]
    fn a_full_buffer_is_written_out_before_what_does_not_fit() {
        let mut buffer = Buffer::new();
        let mut sink = Recorder::default();
        let chunk = [b'a'; 1000];
        for _ in 0..8 {
            assert!(buffer.write(&chunk, &mut sink).is_ok());
        }
        assert!(sink.writes.is_empty());
        // 8,000 bytes are pending; 200 more do not fit.
        assert!(buffer.write(&[b'b'; 200], &mut sink).is_ok());
        assert_eq!(sink.writes.len(), 1);
        assert_eq!(sink.writes[0].len(), 8000);
        assert_eq!(buffer.pending(), [b'b'; 200]);
    }

    #[test]
    fn large_writes_go_directly_after_the_pending_bytes() {
        let mut buffer = Buffer::new();
        let mut sink = Recorder::default();
        assert!(buffer.write(b"head", &mut sink).is_ok());
        let large = vec![b'x'; Buffer::CAPACITY * 3 + 1];
        assert!(buffer.write(&large, &mut sink).is_ok());
        assert!(buffer.write(b"tail", &mut sink).is_ok());
        assert!(buffer.flush(&mut sink).is_ok());
        let mut expected = b"head".to_vec();
        expected.extend_from_slice(&large);
        expected.extend_from_slice(b"tail");
        assert_eq!(sink.output(), expected);
    }

    #[test]
    fn the_order_of_the_output_is_kept() {
        let mut buffer = Buffer::new();
        let mut sink = Recorder::default();
        let mut expected = Vec::new();
        for i in 0..20_000u32 {
            let line = format!("{i}\n").repeat((i % 7) as usize);
            expected.extend_from_slice(line.as_bytes());
            assert!(buffer.write(line.as_bytes(), &mut sink).is_ok());
        }
        assert!(buffer.flush(&mut sink).is_ok());
        assert_eq!(sink.output(), expected);
    }

    #[test]
    fn write_and_flush_errors_are_returned() {
        let mut buffer = Buffer::new();
        let mut failing = Failing { on_flush: false };
        assert!(buffer.write(b"x", &mut failing).is_ok());
        let error = buffer.flush(&mut failing).map_err(|error| error.kind());
        assert_eq!(error, Err(io::ErrorKind::BrokenPipe));
        let error = buffer.write(&[0; Buffer::CAPACITY], &mut failing);
        assert_eq!(
            error.map_err(|error| error.kind()),
            Err(io::ErrorKind::BrokenPipe)
        );
        let mut failing = Failing { on_flush: true };
        let error = buffer.flush(&mut failing).map_err(|error| error.kind());
        assert_eq!(error, Err(io::ErrorKind::StorageFull));
    }

    #[test]
    fn interrupted_and_partial_writes_preserve_every_byte() {
        struct Partial {
            bytes: Vec<u8>,
            calls: usize,
        }

        impl Write for Partial {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.calls += 1;
                if self.calls % 5 == 1 {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let count = bytes.len().min(17);
                self.bytes.extend_from_slice(&bytes[..count]);
                Ok(count)
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let mut sink = Partial {
            bytes: Vec::new(),
            calls: 0,
        };
        let mut buffer = Buffer::new();
        let large = vec![b'x'; Buffer::CAPACITY + 1];
        assert!(buffer.write(b"head", &mut sink).is_ok());
        assert!(buffer.write(&large, &mut sink).is_ok());
        assert!(buffer.write(b"tail", &mut sink).is_ok());
        assert!(buffer.flush(&mut sink).is_ok());
        assert_eq!(sink.bytes, [b"head".as_slice(), &large, b"tail"].concat());
        assert!(buffer.pending().is_empty());
    }
}
