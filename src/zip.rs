//! Minimal zip reader (stored and deflate), every offset checked.
use std::collections::HashMap;

pub const MAX_TOTAL: usize = 1 << 29;
type R<T> = Result<T, &'static str>;
const BAD: &str = "محتوى الملف تالف";

fn u16_at(b: &[u8], p: usize) -> R<usize> { b.get(p..p + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize).ok_or(BAD) }
fn u32_at(b: &[u8], p: usize) -> R<usize> { b.get(p..p + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize).ok_or(BAD) }

pub fn crc32(b: &[u8]) -> u32 {
    let mut t = [0u32; 256];
    for (n, e) in t.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 { c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }; }
        *e = c;
    }
    !b.iter().fold(!0u32, |c, &x| t[((c ^ x as u32) & 255) as usize] ^ (c >> 8))
}

pub fn read(buf: &[u8]) -> R<HashMap<String, Vec<u8>>> {
    const NOT: &str = "هذا ليس ملف مشهد";
    if buf.len() < 22 { return Err(NOT); }
    let low = buf.len().saturating_sub(22 + 65535);
    let end = (low..=buf.len() - 22).rev().find(|&e| buf[e..e + 4] == *b"PK\x05\x06").ok_or(NOT)?;
    let count = u16_at(buf, end + 10)?;
    let mut p = u32_at(buf, end + 16)?;
    let mut files = HashMap::new();
    let mut total = 0usize;
    for _ in 0..count {
        if buf.get(p..p + 4) != Some(b"PK\x01\x02") { return Err("فهرس الملف تالف"); }
        let (method, crc) = (u16_at(buf, p + 10)?, u32_at(buf, p + 16)? as u32);
        let (csize, size) = (u32_at(buf, p + 20)?, u32_at(buf, p + 24)?);
        let (nl, xl, cl) = (u16_at(buf, p + 28)?, u16_at(buf, p + 30)?, u16_at(buf, p + 32)?);
        let at = u32_at(buf, p + 42)?;
        let name = std::str::from_utf8(buf.get(p + 46..p + 46 + nl).ok_or(BAD)?).map_err(|_| BAD)?.to_string();
        total = total.saturating_add(size);
        if total > MAX_TOTAL { return Err("الملف أكبر من المعقول"); }
        if buf.get(at..at + 4) != Some(b"PK\x03\x04") { return Err(BAD); }
        let start = at + 30 + u16_at(buf, at + 26)? + u16_at(buf, at + 28)?;
        let raw = buf.get(start..start.saturating_add(csize)).ok_or(BAD)?;
        let data = match method { 0 => raw.to_vec(), 8 => inflate(raw, size)?, _ => return Err(BAD) };
        if data.len() != size || crc32(&data) != crc { return Err(BAD); }
        if files.insert(name, data).is_some() { return Err("عنصر مكرر داخل الملف"); }
        p += 46 + nl + xl + cl;
    }
    Ok(files)
}

struct Bits<'a> { data: &'a [u8], pos: usize, buf: u32, n: u32 }
impl Bits<'_> {
    fn get(&mut self, need: u32) -> R<u32> {
        while self.n < need {
            let b = *self.data.get(self.pos).ok_or(BAD)?;
            self.pos += 1;
            self.buf |= (b as u32) << self.n;
            self.n += 8;
        }
        let v = self.buf & ((1u32 << need) - 1);
        self.buf >>= need;
        self.n -= need;
        Ok(v)
    }
}

/// Canonical Huffman table: number of codes per length and symbols in code order.
struct Huff { count: [u16; 16], symbol: Vec<u16> }
impl Huff {
    fn new(lengths: &[u8]) -> R<Huff> {
        let mut count = [0u16; 16];
        for &l in lengths { count[l as usize] += 1; }
        count[0] = 0;
        let mut left = 1i32;
        for l in 1..16 { left = (left << 1) - count[l] as i32; if left < 0 { return Err(BAD); } }
        let mut off = [0u16; 16];
        for l in 1..15 { off[l + 1] = off[l] + count[l]; }
        let mut symbol = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l > 0 { symbol[off[l as usize] as usize] = s as u16; off[l as usize] += 1; }
        }
        Ok(Huff { count, symbol })
    }
    fn decode(&self, bits: &mut Bits) -> R<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for l in 1..16 {
            code |= bits.get(1)? as i32;
            let c = self.count[l] as i32;
            if code - first < c { return Ok(self.symbol[(index + code - first) as usize]); }
            index += c;
            first = (first + c) << 1;
            code <<= 1;
        }
        Err(BAD)
    }
}

pub fn inflate(data: &[u8], limit: usize) -> R<Vec<u8>> {
    const LBASE: [u16; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
    const LEXT: [u8; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
    const DBASE: [u16; 30] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
    const DEXT: [u8; 30] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];
    let mut bits = Bits { data, pos: 0, buf: 0, n: 0 };
    let mut out = Vec::new();
    loop {
        let last = bits.get(1)?;
        match bits.get(2)? {
            0 => {
                bits.buf = 0;
                bits.n = 0;
                let p = bits.pos;
                let n = u16_at(data, p)?;
                if n ^ 0xFFFF != u16_at(data, p + 2)? || out.len() + n > limit { return Err(BAD); }
                out.extend_from_slice(data.get(p + 4..p + 4 + n).ok_or(BAD)?);
                bits.pos = p + 4 + n;
            }
            kind @ (1 | 2) => {
                let (lit, dist) = if kind == 1 {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    (Huff::new(&l)?, Huff::new(&[5u8; 30])?)
                } else {
                    let nlit = bits.get(5)? as usize + 257;
                    let ndist = bits.get(5)? as usize + 1;
                    let ncode = bits.get(4)? as usize + 4;
                    if nlit > 286 || ndist > 30 { return Err(BAD); }
                    let mut cl = [0u8; 19];
                    for &i in [16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15].iter().take(ncode) { cl[i] = bits.get(3)? as u8; }
                    let cl = Huff::new(&cl)?;
                    let mut len = Vec::new();
                    while len.len() < nlit + ndist {
                        let s = cl.decode(&mut bits)?;
                        let (v, n) = match s {
                            0..=15 => (s as u8, 1),
                            16 => (*len.last().ok_or(BAD)?, 3 + bits.get(2)?),
                            17 => (0, 3 + bits.get(3)?),
                            _ => (0, 11 + bits.get(7)?),
                        };
                        for _ in 0..n { len.push(v); }
                    }
                    if len.len() != nlit + ndist { return Err(BAD); }
                    (Huff::new(&len[..nlit])?, Huff::new(&len[nlit..])?)
                };
                loop {
                    let s = lit.decode(&mut bits)? as usize;
                    if s == 256 { break; }
                    if s < 256 {
                        if out.len() >= limit { return Err(BAD); }
                        out.push(s as u8);
                        continue;
                    }
                    let i = s - 257;
                    if i >= 29 { return Err(BAD); }
                    let n = LBASE[i] as usize + bits.get(LEXT[i] as u32)? as usize;
                    let d = dist.decode(&mut bits)? as usize;
                    if d >= 30 { return Err(BAD); }
                    let d = DBASE[d] as usize + bits.get(DEXT[d] as u32)? as usize;
                    if d > out.len() || out.len() + n > limit { return Err(BAD); }
                    for _ in 0..n { out.push(out[out.len() - d]); }
                }
            }
            _ => return Err(BAD),
        }
        if last == 1 { return Ok(out); }
    }
}
