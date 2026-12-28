//! Exact bounded PCM request. No file names, URLs or credentials.
use crate::registry::SinkPin;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Read};
use zeroize::Zeroizing;
const MAX_HEADER: usize = 4096;
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub target: SinkPin,
    pub rate: u32,
    pub channels: u16,
    pub frames: usize,
    pub pcm_sha256: String,
}
pub struct Request {
    pub header: Header,
    pub pcm: Zeroizing<Vec<u8>>,
}
fn invalid() -> io::Error {
    io::Error::other("Invalid reviewed PCM request")
}
pub fn decode(mut input: impl BufRead) -> io::Result<Request> {
    let mut header = Vec::new();
    (&mut input)
        .take((MAX_HEADER + 1) as u64)
        .read_until(b'\n', &mut header)?;
    if header.len() > MAX_HEADER || header.last() != Some(&b'\n') {
        return Err(invalid());
    }
    let header: Header = serde_json::from_slice(&header).map_err(|_| invalid())?;
    if !matches!(header.channels, 1 | 2)
        || !(8000..=48000).contains(&header.rate)
        || !(1..=header.rate as usize * 60).contains(&header.frames)
        || header.pcm_sha256.len() != 64
        || !header
            .pcm_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || header.target.name.len() > 256
        || header.target.label.len() > 256
        || header.target.name.chars().any(char::is_control)
        || header.target.label.chars().any(char::is_control)
        || header.target.serial == 0
        || header.target.node == u32::MAX
    {
        return Err(invalid());
    }
    let bytes = header.frames * header.channels as usize * 2;
    let mut pcm = Zeroizing::new(vec![0; bytes]);
    input.read_exact(&mut pcm)?;
    if input.read(&mut [0])? != 0 {
        return Err(invalid());
    }
    let actual = digest(&SHA256, &pcm)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if actual != header.pcm_sha256 {
        return Err(invalid());
    }
    Ok(Request { header, pcm })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_socket::PeerPin;
    fn packet() -> Vec<u8> {
        let header = Header {
            target: SinkPin {
                peer: PeerPin {
                    uid: 1,
                    pid: 2,
                    socket_dev: 3,
                    socket_ino: 4,
                },
                cookie: 5,
                node: 6,
                serial: 7,
                name: "alsa_output.fixture".into(),
                label: "fixture".into(),
                device: Some(8),
                device_serial: Some(9),
            },
            rate: 8000,
            channels: 1,
            frames: 1,
            pcm_sha256: "96a296d224f285c67bee93c30f8a309157f0daa35dc5b87e410b78630a09cfc7".into(),
        };
        let mut packet = serde_json::to_vec(&header).unwrap();
        packet.extend_from_slice(&[b'\n', 0, 0]);
        packet
    }
    #[test]
    fn exact_silence_only() {
        assert_eq!(&*decode(&packet()[..]).unwrap().pcm, &[0, 0]);
        let mut p = packet();
        p.push(0);
        assert!(decode(&p[..]).is_err());
        let mut p = packet();
        p.pop();
        assert!(decode(&p[..]).is_err());
        let mut p = packet();
        *p.last_mut().unwrap() = 1;
        assert!(decode(&p[..]).is_err());
        assert!(decode(&vec![b'x'; 4097][..]).is_err());
    }
}
