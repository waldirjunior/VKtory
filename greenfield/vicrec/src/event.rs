//! `events.bin`: the magic `VICREC02`, then events: kind (u8), sequence
//! (u64, one order over all threads), payload length (u32), payload.
//! Little-endian. Kinds and entry numbers come from the shared wire module.

use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

#[path = "wire.rs"]
mod wire;
pub use wire::*;

impl Entry {
    pub fn is_dispatch(self) -> bool {
        matches!(self, Entry::Dispatch | Entry::DispatchX | Entry::DispatchMesh | Entry::DispatchMeshX)
    }
}

/// One raw event, borrowed from the reader's buffer.
#[derive(Clone, Copy, Debug)]
pub struct Event<'a> {
    pub kind: u8,
    pub seq: u64,
    pub payload: &'a [u8],
}

/// An event decoded one level: header fields split from the arguments.
#[derive(Clone, Copy, Debug)]
pub enum Parsed<'a> {
    Call { entry: u16, this: u64, args: &'a [u8] },
    Create { entry: u16, this: u64, made: u64, addresses: &'a [u8], args: &'a [u8] },
    Frame(u64),
    Start { frame: u64, newer: bool },
    End(u64),
    Gone(u64),
    Memory { addr: u64, data: &'a [u8] },
    Same { addr: u64, len: u32, hash: &'a [u8], offset: u64 },
    Unknown(u8),
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |s| u64::from_le_bytes(s.try_into().unwrap()))
}

impl<'a> Event<'a> {
    pub fn parse(&self) -> Parsed<'a> {
        let p = self.payload;
        match self.kind {
            CALL if p.len() >= 10 => Parsed::Call {
                entry: u16::from_le_bytes([p[0], p[1]]),
                this: u64_at(p, 2),
                args: &p[10..],
            },
            CREATE if p.len() >= 22 => {
                let n = u32::from_le_bytes(p[18..22].try_into().unwrap()) as usize;
                let end = (22 + 8 * n).min(p.len());
                Parsed::Create {
                    entry: u16::from_le_bytes([p[0], p[1]]),
                    this: u64_at(p, 2),
                    made: u64_at(p, 10),
                    addresses: &p[22..end],
                    args: &p[end..],
                }
            }
            FRAME => Parsed::Frame(u64_at(p, 0)),
            START => Parsed::Start { frame: u64_at(p, 0), newer: p.get(8).is_some_and(|&b| b != 0) },
            END => Parsed::End(u64_at(p, 0)),
            GONE => Parsed::Gone(u64_at(p, 0)),
            MEMORY if p.len() >= 8 => Parsed::Memory { addr: u64_at(p, 0), data: &p[8..] },
            SAME if p.len() >= 36 => Parsed::Same {
                addr: u64_at(p, 0),
                len: u32::from_le_bytes(p[8..12].try_into().unwrap()),
                hash: &p[12..28],
                offset: u64_at(p, 28),
            },
            k => Parsed::Unknown(k),
        }
    }
}

/// Streams the events of `events.bin` with one reused payload buffer
/// (resident memory: the largest payload, a few MB).
pub struct Reader {
    file: BufReader<File>,
    buf: Vec<u8>,
    /// Bytes consumed so far (file offset of the next event).
    pub offset: u64,
}

impl Reader {
    pub fn open(path: &Path) -> io::Result<Reader> {
        let mut file = BufReader::with_capacity(8 << 20, File::open(path)?);
        let mut magic = [0u8; 8];
        file.read_exact(&mut magic).map_err(|_| io::Error::other("not a VIctory recording"))?;
        if &magic == b"VICREC01" {
            return Err(io::Error::other("recording format 01 is not supported (slot reads interleaved)"));
        }
        if &magic != MAGIC {
            return Err(io::Error::other("not a VIctory recording (bad magic)"));
        }
        Ok(Reader { file, buf: Vec::new(), offset: 8 })
    }

    /// The next event; `None` at the end of the file (also when cut off).
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> io::Result<Option<Event<'_>>> {
        let mut head = [0u8; 13];
        let mut got = 0;
        while got < 13 {
            match self.file.read(&mut head[got..])? {
                0 => return Ok(None),
                n => got += n,
            }
        }
        let seq = u64::from_le_bytes(head[1..9].try_into().unwrap());
        let len = u32::from_le_bytes(head[9..13].try_into().unwrap()) as usize;
        self.buf.resize(len, 0);
        if self.file.read_exact(&mut self.buf).is_err() {
            return Ok(None);
        }
        self.offset += 13 + len as u64;
        Ok(Some(Event { kind: head[0], seq, payload: &self.buf }))
    }

    /// Calls `f` for every event until it returns false or the file ends.
    pub fn for_each(&mut self, mut f: impl FnMut(Event<'_>) -> bool) -> io::Result<()> {
        while let Some(e) = self.next()? {
            if !f(e) {
                break;
            }
        }
        Ok(())
    }
}
