//! Receives the output of the other command, and notices when it stops for a while.

use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

const CHUNK_SIZE: usize = 64 * 1024;
/// `vmstat 1` and `docker stats` write their rows together and then wait longer than this.
const PAUSE: Duration = Duration::from_millis(300);
/// A command that never stops, such as `ps` in a loop, is read in parts: without this, nothing would
/// be written and the memory would grow for ever.
const MAX_WAIT: Duration = Duration::from_secs(2);
const MAX_BATCH_SIZE: usize = 8 * 1024 * 1024;

/// Chunks that can be read before the ones before them are used.
const MAX_WAITING_CHUNKS: usize = 64;

type Chunk = io::Result<Vec<u8>>;

pub struct Input {
    chunks: Receiver<Chunk>,
    /// The start of a line that has not ended yet.
    unfinished_line: Vec<u8>,
}

pub struct Batch {
    /// Whole lines, except at the end of the input.
    pub text: String,
    pub is_last: bool,
}

impl Input {
    pub fn read_from(source: impl Read + Send + 'static) -> Input {
        let (sender, chunks) = mpsc::sync_channel(MAX_WAITING_CHUNKS);
        // A read cannot be stopped after some time, so another thread waits for it.
        thread::spawn(move || {
            let mut source = source;
            loop {
                let chunk = read_chunk(&mut source);
                let is_end = !matches!(&chunk, Ok(bytes) if !bytes.is_empty());
                if sender.send(chunk).is_err() || is_end {
                    return;
                }
            }
        });
        Input { chunks, unfinished_line: Vec::new() }
    }

    /// The lines that arrive until the command stops for a while, or ends, or has written for too long.
    pub fn next_batch(&mut self) -> io::Result<Batch> {
        let mut bytes = std::mem::take(&mut self.unfinished_line);
        let mut first_line_time = None;
        loop {
            let lines_end = bytes.iter().rposition(|byte| *byte == b'\n').map(|position| position + 1);
            let received = if lines_end.is_some() {
                let start = *first_line_time.get_or_insert_with(Instant::now);
                if bytes.len() >= MAX_BATCH_SIZE || start.elapsed() >= MAX_WAIT {
                    Err(RecvTimeoutError::Timeout)
                } else {
                    self.chunks.recv_timeout(PAUSE)
                }
            } else {
                self.chunks.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match (received, lines_end) {
                (Ok(chunk), _) => match chunk? {
                    chunk if chunk.is_empty() => return Ok(Batch::new(bytes, true)),
                    chunk => bytes.extend(chunk),
                },
                (Err(RecvTimeoutError::Timeout), Some(end)) => {
                    self.unfinished_line = bytes.split_off(end);
                    return Ok(Batch::new(bytes, false));
                }
                _ => return Ok(Batch::new(bytes, true)),
            }
        }
    }
}

impl Batch {
    fn new(bytes: Vec<u8>, is_last: bool) -> Batch {
        let text =
            String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());
        Batch { text, is_last }
    }
}

/// An empty chunk is the end of the input.
fn read_chunk(source: &mut impl Read) -> Chunk {
    let mut bytes = vec![0; CHUNK_SIZE];
    loop {
        match source.read(&mut bytes) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
            Ok(length) => {
                bytes.truncate(length);
                return Ok(bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &[u8] = b"web  Running  3d\n";

    /// Never waits long enough to seem to have stopped.
    struct Busy {
        lines_in_a_read: usize,
        wait: Duration,
    }

    impl Read for Busy {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            thread::sleep(self.wait);
            let lines = LINE.repeat(self.lines_in_a_read);
            buffer[..lines.len()].copy_from_slice(&lines);
            Ok(lines.len())
        }
    }

    #[test]
    fn a_slow_command_that_never_stops_is_read_in_parts() {
        let mut input = Input::read_from(
            Busy { lines_in_a_read: 1, wait: Duration::from_millis(10) }.take(LINE.len() as u64 * 400),
        );
        let batch = input.next_batch().unwrap();
        assert!(!batch.is_last);
        assert!(batch.text.ends_with('\n'));
    }

    #[test]
    fn a_fast_command_that_never_stops_is_read_in_parts() {
        let mut input =
            Input::read_from(Busy { lines_in_a_read: 1000, wait: Duration::ZERO }.take(MAX_BATCH_SIZE as u64 * 2));
        let batch = input.next_batch().unwrap();
        assert!(!batch.is_last);
        assert!(batch.text.len() < MAX_BATCH_SIZE + CHUNK_SIZE);
    }
}
