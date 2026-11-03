//! The input pipe between the app and a runner: keystrokes and terminal resizes,
//! sent as frames over a named pipe (`input.fifo` in the run's folder). A named
//! pipe rather than a socket because socket paths are limited to 104 bytes and
//! `~/Library/Application Support/DevSpace/runs/<id>/…` can be longer.
//!
//! Frame: kind (1 byte), payload length (u32, big-endian), payload.

use std::ffi::CString;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const KIND_INPUT: u8 = 0;
const KIND_RESIZE: u8 = 1;
const MAX_FRAME: u32 = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    Input(Vec<u8>),
    Resize { cols: u16, rows: u16 },
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        let (kind, payload) = match self {
            Frame::Input(data) => (KIND_INPUT, data.clone()),
            Frame::Resize { cols, rows } => {
                let mut p = cols.to_be_bytes().to_vec();
                p.extend_from_slice(&rows.to_be_bytes());
                (KIND_RESIZE, p)
            }
        };
        let mut out = vec![kind];
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend(payload);
        out
    }

    /// Reads one frame. `Ok(None)` at end of stream.
    pub fn read(reader: &mut impl Read) -> io::Result<Option<Frame>> {
        let mut header = [0u8; 5];
        match reader.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        let len = u32::from_be_bytes([header[1], header[2], header[3], header[4]]);
        if len > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "frame too large",
            ));
        }
        let mut payload = vec![0u8; len as usize];
        reader.read_exact(&mut payload)?;
        match header[0] {
            KIND_INPUT => Ok(Some(Frame::Input(payload))),
            KIND_RESIZE if payload.len() == 4 => Ok(Some(Frame::Resize {
                cols: u16::from_be_bytes([payload[0], payload[1]]),
                rows: u16::from_be_bytes([payload[2], payload[3]]),
            })),
            _ => Err(io::Error::new(io::ErrorKind::InvalidData, "unknown frame")),
        }
    }
}

/// Creates the pipe, readable and writable by the user only.
pub fn create(path: &Path) -> io::Result<()> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    // SAFETY: c_path is a valid NUL-terminated string.
    if unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The runner's end. Opened read-write so it never sees end-of-file when the
/// app closes its end (e.g. when DevSpace quits during a run).
pub fn open_reader(path: &Path) -> io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
}

/// The app's end. Fails at once (instead of blocking) when no runner is reading.
pub fn open_writer(path: &Path) -> io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

pub fn send(writer: &mut impl Write, frame: &Frame) -> io::Result<()> {
    writer.write_all(&frame.encode())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let frames = [
            Frame::Input(b"c\r".to_vec()),
            Frame::Resize {
                cols: 132,
                rows: 40,
            },
            Frame::Input(Vec::new()),
        ];
        let mut bytes = Vec::new();
        for f in &frames {
            bytes.extend(f.encode());
        }
        let mut reader = bytes.as_slice();
        for f in frames {
            assert_eq!(Frame::read(&mut reader).unwrap(), Some(f));
        }
        assert_eq!(Frame::read(&mut reader).unwrap(), None);
    }

    #[test]
    fn rejects_oversized_frames() {
        let mut bytes = vec![KIND_INPUT];
        bytes.extend_from_slice(&(MAX_FRAME + 1).to_be_bytes());
        assert!(Frame::read(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn sends_through_a_named_pipe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.fifo");
        assert!(open_writer(&path).is_err(), "no pipe yet");
        create(&path).unwrap();

        let mut reader = open_reader(&path).unwrap();
        let mut writer = open_writer(&path).unwrap();
        send(&mut writer, &Frame::Input(b"hello".to_vec())).unwrap();
        assert_eq!(
            Frame::read(&mut reader).unwrap(),
            Some(Frame::Input(b"hello".to_vec()))
        );
    }
}
