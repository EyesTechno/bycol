//! Receives the output of the other command, and notices when it stops for a while.

use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

const CHUNK_SIZE: usize = 64 * 1024;
/// `vmstat 1` and `docker stats` write their rows together and then wait longer than this.
const PAUSE: Duration = Duration::from_millis(300);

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
        let (sender, chunks) = mpsc::channel();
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

    /// The lines that arrive until the command stops for a while, or ends.
    pub fn next_batch(&mut self) -> io::Result<Batch> {
        let mut bytes = std::mem::take(&mut self.unfinished_line);
        loop {
            let lines_end = bytes.iter().rposition(|byte| *byte == b'\n').map(|position| position + 1);
            let received = if lines_end.is_some() {
                self.chunks.recv_timeout(PAUSE)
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
