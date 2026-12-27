//! Incremental bounded SSE frame parsing, ported from BotArk sseParser.ts (MIT).
use crate::{Error, Result};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub event: String,
    pub data: String,
}
#[derive(Default)]
pub struct Parser {
    line: Vec<u8>,
    event: String,
    data: Vec<String>,
    size: usize,
}
impl Parser {
    const CAP: usize = 16 * 1024 * 1024;
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<Frame>> {
        let mut out = Vec::new();
        for &b in chunk {
            if self.line.len().saturating_add(self.size) >= Self::CAP {
                return Err(Error::Limit);
            }
            if b != b'\n' {
                self.line.push(b);
                continue;
            }
            let line = std::mem::take(&mut self.line);
            let line = line.strip_suffix(b"\r").unwrap_or(&line);
            let l = std::str::from_utf8(line).map_err(|_| Error::Protocol)?;
            if l.is_empty() {
                if let Some(frame) = self.take() {
                    out.push(frame);
                }
            } else if let Some(e) = l.strip_prefix("event:") {
                self.event = e.trim_start().into();
                self.size += line.len() + 1;
            } else if let Some(d) = l.strip_prefix("data:") {
                self.data.push(d.strip_prefix(' ').unwrap_or(d).into());
                self.size += line.len() + 1;
            }
        }
        Ok(out)
    }
    pub fn flush(&mut self) -> Result<Vec<Frame>> {
        let mut r = if self.line.is_empty() {
            vec![]
        } else {
            self.feed(b"\n")?
        };
        if let Some(f) = self.take() {
            r.push(f);
        }
        Ok(r)
    }
    fn take(&mut self) -> Option<Frame> {
        let event = std::mem::take(&mut self.event);
        let data = std::mem::take(&mut self.data);
        self.size = 0;
        if event.is_empty() && data.is_empty() {
            None
        } else {
            Some(Frame {
                event: if event.is_empty() {
                    "message".into()
                } else {
                    event
                },
                data: data.join("\n"),
            })
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbitrary_chunks_utf8_and_crlf() {
        let raw = ": hi\r\nevent: delta\r\ndata: Привет\r\ndata: x\r\n\r\n".as_bytes();
        let mut p = Parser::default();
        let frames: Vec<_> = raw.chunks(1).flat_map(|c| p.feed(c).unwrap()).collect();
        assert_eq!(
            frames,
            vec![Frame {
                event: "delta".into(),
                data: "Привет\nx".into()
            }]
        );
    }
}
