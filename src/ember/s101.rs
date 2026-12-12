//! S101 framing as used by Ember+ over TCP.
//!
//! Frame layout (before escaping):
//! `BOF | slot | msgType(0x0E) | command | version | [flags | dtd | appBytesLen | appBytes..] | payload | CRC16 | EOF`

pub const BOF: u8 = 0xFE;
pub const EOF: u8 = 0xFF;
pub const CE: u8 = 0xFD;
pub const INV: u8 = 0xF8;
pub const XOR: u8 = 0x20;

pub const SLOT: u8 = 0x00;
pub const MSG_EMBER: u8 = 0x0E;
pub const CMD_EMBER: u8 = 0x00;
pub const CMD_KEEPALIVE_REQ: u8 = 0x01;
pub const CMD_KEEPALIVE_RESP: u8 = 0x02;
pub const VERSION: u8 = 0x01;
pub const DTD_GLOW: u8 = 0x01;

pub const FLAG_FIRST: u8 = 0x80;
pub const FLAG_LAST: u8 = 0x40;
pub const FLAG_EMPTY: u8 = 0x20;

/// Glow DTD version 2.31 (minor, major)
const APP_BYTES: [u8; 2] = [0x1F, 0x02];
/// Max payload bytes per S101 packet when sending.
const MAX_PAYLOAD: usize = 1024;

static CRC_TABLE: [u16; 256] = {
    let mut table = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u16;
        let mut j = 0;
        while j < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0x8408
            } else {
                crc >> 1
            };
            j += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc = (crc >> 8) ^ CRC_TABLE[((crc ^ b as u16) & 0xff) as usize];
    }
    crc
}

fn push_escaped(out: &mut Vec<u8>, b: u8) {
    if b >= INV {
        out.push(CE);
        out.push(b ^ XOR);
    } else {
        out.push(b);
    }
}

fn frame(unescaped: &[u8]) -> Vec<u8> {
    let crc = !crc16(unescaped);
    let mut out = Vec::with_capacity(unescaped.len() + 8);
    out.push(BOF);
    for &b in unescaped {
        push_escaped(&mut out, b);
    }
    push_escaped(&mut out, (crc & 0xff) as u8);
    push_escaped(&mut out, (crc >> 8) as u8);
    out.push(EOF);
    out
}

pub fn keepalive_request() -> Vec<u8> {
    frame(&[SLOT, MSG_EMBER, CMD_KEEPALIVE_REQ, VERSION])
}

pub fn keepalive_response() -> Vec<u8> {
    frame(&[SLOT, MSG_EMBER, CMD_KEEPALIVE_RESP, VERSION])
}

/// Encode an EmBER payload into one or more S101 frames (concatenated).
pub fn encode_ember(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let chunks: Vec<&[u8]> = if payload.is_empty() {
        vec![&[][..]]
    } else {
        payload.chunks(MAX_PAYLOAD).collect()
    };
    let n = chunks.len();
    for (i, chunk) in chunks.into_iter().enumerate() {
        let mut flags = 0;
        if i == 0 {
            flags |= FLAG_FIRST;
        }
        if i == n - 1 {
            flags |= FLAG_LAST;
        }
        if chunk.is_empty() {
            flags |= FLAG_EMPTY;
        }
        let mut msg = vec![
            SLOT,
            MSG_EMBER,
            CMD_EMBER,
            VERSION,
            flags,
            DTD_GLOW,
            APP_BYTES.len() as u8,
        ];
        msg.extend_from_slice(&APP_BYTES);
        msg.extend_from_slice(chunk);
        out.extend_from_slice(&frame(&msg));
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum S101Event {
    /// A complete (possibly reassembled) EmBER payload.
    Ember(Vec<u8>),
    KeepAliveRequest,
    KeepAliveResponse,
    /// A frame failed validation; contains a description.
    Error(String),
}

/// Streaming S101 decoder.
#[derive(Default)]
pub struct S101Decoder {
    in_frame: bool,
    escape: bool,
    buf: Vec<u8>,
    assembly: Vec<u8>,
    assembling: bool,
}

impl S101Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, data: &[u8], events: &mut Vec<S101Event>) {
        for &b in data {
            match b {
                BOF => {
                    self.in_frame = true;
                    self.escape = false;
                    self.buf.clear();
                }
                EOF if self.in_frame => {
                    self.in_frame = false;
                    let frame = std::mem::take(&mut self.buf);
                    if let Some(ev) = self.handle_frame(&frame) {
                        events.push(ev);
                    }
                }
                CE if self.in_frame => self.escape = true,
                _ if self.in_frame => {
                    let v = if self.escape { b ^ XOR } else { b };
                    self.escape = false;
                    self.buf.push(v);
                    if self.buf.len() > 16 * 1024 * 1024 {
                        self.in_frame = false;
                        self.buf.clear();
                        events.push(S101Event::Error("frame too large".into()));
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_frame(&mut self, frame: &[u8]) -> Option<S101Event> {
        if frame.len() < 6 {
            return Some(S101Event::Error(format!(
                "short frame ({} bytes)",
                frame.len()
            )));
        }
        if crc16(frame) != 0xF0B8 {
            return Some(S101Event::Error("CRC mismatch".into()));
        }
        let data = &frame[..frame.len() - 2];
        if data[1] != MSG_EMBER {
            return Some(S101Event::Error(format!(
                "unknown message type 0x{:02x}",
                data[1]
            )));
        }
        match data[2] {
            CMD_KEEPALIVE_REQ => Some(S101Event::KeepAliveRequest),
            CMD_KEEPALIVE_RESP => Some(S101Event::KeepAliveResponse),
            CMD_EMBER => {
                if data.len() < 7 {
                    return Some(S101Event::Error("short EmBER frame".into()));
                }
                let flags = data[4];
                let app_len = data[6] as usize;
                let start = 7 + app_len;
                if data.len() < start {
                    return Some(S101Event::Error("short EmBER header".into()));
                }
                let payload = &data[start..];
                if flags & FLAG_FIRST != 0 {
                    self.assembly.clear();
                    self.assembling = true;
                }
                if !self.assembling {
                    return Some(S101Event::Error(
                        "continuation packet without first packet".into(),
                    ));
                }
                if flags & FLAG_EMPTY == 0 {
                    self.assembly.extend_from_slice(payload);
                }
                if flags & FLAG_LAST != 0 {
                    self.assembling = false;
                    let msg = std::mem::take(&mut self.assembly);
                    if msg.is_empty() {
                        return None;
                    }
                    return Some(S101Event::Ember(msg));
                }
                None
            }
            c => Some(S101Event::Error(format!("unknown command 0x{c:02x}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keepalive() {
        let mut d = S101Decoder::new();
        let mut ev = vec![];
        d.feed(&keepalive_request(), &mut ev);
        d.feed(&keepalive_response(), &mut ev);
        assert_eq!(
            ev,
            vec![S101Event::KeepAliveRequest, S101Event::KeepAliveResponse]
        );
    }

    #[test]
    fn ember_roundtrip_multi_packet_with_escapes() {
        let payload: Vec<u8> = (0..5000u32).map(|i| (i % 256) as u8).collect();
        let enc = encode_ember(&payload);
        let mut d = S101Decoder::new();
        let mut ev = vec![];
        // feed byte-by-byte to exercise streaming
        for b in enc.chunks(7) {
            d.feed(b, &mut ev);
        }
        assert_eq!(ev, vec![S101Event::Ember(payload)]);
    }
}
