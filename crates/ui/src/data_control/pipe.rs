//! A selection's bytes through a pipe, never waited on: read as they come,
//! up to a limit, and written as the other end takes them.

use std::{
    io::{ErrorKind, Read, Write},
    rc::Rc,
};

/// How reading a selection ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// All of it came.
    Whole,
    /// It is longer than the limit: only that much of it was read.
    Cut,
    /// Its owner did not send all of it in time: what came until then.
    Late,
    /// The pipe broke.
    Broken,
}

/// The most one turn of the loop moves through a pipe: a large selection
/// coming fast leaves everything else its turns.
const TURN: usize = 1 << 20;

/// As much as a pipe holds at once.
const CHUNK: usize = 1 << 16;

/// What has come through a pipe so far, and where it must stop.
#[derive(Debug)]
pub struct Reading {
    data: Vec<u8>,
    limit: usize,
}

impl Reading {
    /// Reads at most `limit` bytes.
    pub fn new(limit: usize) -> Self {
        Self {
            data: Vec::new(),
            limit,
        }
    }

    /// Takes what `pipe` holds now, without waiting for more. None while
    /// more may come; else how it ended.
    pub fn pump(&mut self, mut pipe: impl Read) -> Option<End> {
        let mut taken = 0;
        while taken < TURN {
            // One byte past the limit tells what is cut from what just fits.
            let room = self.limit.saturating_add(1).saturating_sub(self.data.len());
            let at = self.data.len();
            self.data.resize(at + room.min(CHUNK), 0);
            let read = pipe.read(&mut self.data[at..]);
            self.data.truncate(at + *read.as_ref().unwrap_or(&0));
            match read {
                Ok(0) => return Some(End::Whole),
                Ok(n) => taken += n,
                Err(error) if error.kind() == ErrorKind::WouldBlock => return None,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Some(End::Broken),
            }
            if self.data.len() > self.limit {
                self.data.truncate(self.limit);
                return Some(End::Cut);
            }
        }
        None
    }

    /// What came.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn into_data(self) -> Vec<u8> {
        self.data
    }
}

/// Bytes on their way out through a pipe, and how far they have got.
#[derive(Debug)]
pub struct Writing {
    data: Rc<[u8]>,
    at: usize,
}

impl Writing {
    pub fn new(data: Rc<[u8]>) -> Self {
        Self { data, at: 0 }
    }

    /// Gives `pipe` what it takes now, without waiting for room. True once
    /// there is nothing more to give: all of it went, or the reader is gone.
    pub fn pump(&mut self, mut pipe: impl Write) -> bool {
        let mut given = 0;
        while self.at < self.data.len() && given < TURN {
            match pipe.write(&self.data[self.at..]) {
                Ok(0) => return true,
                Ok(n) => {
                    self.at += n;
                    given += n;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => return false,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return true,
            }
        }
        self.at >= self.data.len()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read, Write};

    use super::{End, Reading, TURN, Writing};

    /// A pipe as the loop has it: what is in it now, then nothing yet, or
    /// its end.
    struct Coming {
        now: Vec<u8>,
        ended: bool,
    }

    impl Read for Coming {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            if self.now.is_empty() && !self.ended {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let n = self.now.len().min(into.len());
            into[..n].copy_from_slice(&self.now[..n]);
            self.now.drain(..n);
            Ok(n)
        }
    }

    fn all_at_once(bytes: &[u8], limit: usize) -> (Vec<u8>, Option<End>) {
        let mut reading = Reading::new(limit);
        let end = reading.pump(bytes);
        (reading.into_data(), end)
    }

    #[test]
    fn what_fits_is_read_whole() {
        assert_eq!(all_at_once(b"hello", 100), (b"hello".to_vec(), Some(End::Whole)));
        assert_eq!(all_at_once(b"", 100), (Vec::new(), Some(End::Whole)));
        // Just as long as the limit is still all of it.
        assert_eq!(all_at_once(b"hello", 5), (b"hello".to_vec(), Some(End::Whole)));
    }

    #[test]
    fn what_is_longer_is_cut_at_the_limit() {
        assert_eq!(all_at_once(b"hello!", 5), (b"hello".to_vec(), Some(End::Cut)));
        assert_eq!(all_at_once(b"hello", 0), (Vec::new(), Some(End::Cut)));
        let long = vec![b'a'; 5_000_000];
        let (data, end) = all_at_once(&long, 300_000);
        assert_eq!((data.len(), end), (300_000, Some(End::Cut)));
    }

    #[test]
    fn a_limit_as_large_as_can_be_is_no_limit() {
        assert_eq!(all_at_once(b"hello", usize::MAX), (b"hello".to_vec(), Some(End::Whole)));
    }

    #[test]
    fn nothing_yet_is_not_the_end() {
        let mut pipe = Coming {
            now: b"hel".to_vec(),
            ended: false,
        };
        let mut reading = Reading::new(100);
        assert_eq!(reading.pump(&mut pipe), None);
        assert_eq!(reading.data(), b"hel");
        // Asked again with nothing new: still waiting, nothing lost.
        assert_eq!(reading.pump(&mut pipe), None);
        pipe.now = b"lo".to_vec();
        pipe.ended = true;
        assert_eq!(reading.pump(&mut pipe), Some(End::Whole));
        assert_eq!(reading.data(), b"hello");
    }

    #[test]
    fn a_broken_pipe_keeps_what_came() {
        struct Breaks(bool);
        impl Read for Breaks {
            fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
                if std::mem::replace(&mut self.0, true) {
                    return Err(io::ErrorKind::ConnectionReset.into());
                }
                into[..2].copy_from_slice(b"ab");
                Ok(2)
            }
        }
        let mut reading = Reading::new(100);
        assert_eq!(reading.pump(&mut Breaks(false)), Some(End::Broken));
        assert_eq!(reading.data(), b"ab");
    }

    #[test]
    fn one_turn_takes_only_so_much() {
        // An owner that never stops sending: the loop gets its turn back.
        let mut reading = Reading::new(usize::MAX);
        assert_eq!(reading.pump(io::repeat(b'a')), None);
        assert!(reading.data().len() >= TURN && reading.data().len() < 2 * TURN);
    }

    #[test]
    fn a_real_pipe_with_nothing_in_it_is_not_waited_on() {
        let (reader, mut writer) = io::pipe().expect("a pipe");
        rustix::io::ioctl_fionbio(&reader, true).expect("no waiting");
        let mut reading = Reading::new(100);
        assert_eq!(reading.pump(&reader), None);
        writer.write_all(b"late").expect("written");
        assert_eq!(reading.pump(&reader), None);
        drop(writer);
        assert_eq!(reading.pump(&reader), Some(End::Whole));
        assert_eq!(reading.data(), b"late");
    }

    /// Takes so many bytes, then no more for now.
    struct Takes {
        got: Vec<u8>,
        room: usize,
    }

    impl Write for Takes {
        fn write(&mut self, from: &[u8]) -> io::Result<usize> {
            if self.room == 0 {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let n = self.room.min(from.len());
            self.got.extend_from_slice(&from[..n]);
            self.room -= n;
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn writing_goes_on_where_it_stopped() {
        let mut pipe = Takes {
            got: Vec::new(),
            room: 3,
        };
        let mut writing = Writing::new(b"hello".as_slice().into());
        assert!(!writing.pump(&mut pipe));
        assert_eq!(pipe.got, b"hel");
        // No room: nothing given, nothing lost.
        assert!(!writing.pump(&mut pipe));
        pipe.room = 100;
        assert!(writing.pump(&mut pipe));
        assert_eq!(pipe.got, b"hello");
    }

    #[test]
    fn nothing_to_write_is_done_at_once() {
        let mut pipe = Takes {
            got: Vec::new(),
            room: 0,
        };
        assert!(Writing::new(Vec::new().into()).pump(&mut pipe));
    }

    #[test]
    fn a_reader_gone_ends_the_writing() {
        let (reader, writer) = io::pipe().expect("a pipe");
        rustix::io::ioctl_fionbio(&writer, true).expect("no waiting");
        let mut writing = Writing::new(vec![b'a'; 1 << 20].into());
        // The pipe fills, and is not waited on.
        assert!(!writing.pump(&writer));
        drop(reader);
        assert!(writing.pump(&writer));
    }

    #[test]
    fn more_than_a_pipe_holds_goes_through_in_turns() {
        let (reader, writer) = io::pipe().expect("a pipe");
        rustix::io::ioctl_fionbio(&reader, true).expect("no waiting");
        rustix::io::ioctl_fionbio(&writer, true).expect("no waiting");
        let sent: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
        let mut writing = Writing::new(sent.clone().into());
        let mut reading = Reading::new(usize::MAX);
        let mut writer = Some(writer);
        let end = loop {
            if writer.as_ref().is_some_and(|writer| writing.pump(writer)) {
                writer = None;
            }
            if let Some(end) = reading.pump(&reader) {
                break end;
            }
        };
        assert_eq!(end, End::Whole);
        assert!(reading.into_data() == sent);
    }
}
