//! Small strict JSON reader (depth limited).
#[derive(Debug, Clone, PartialEq)]
pub enum Value { Null, Bool(bool), Num(f64), Str(String), Arr(Vec<Value>), Obj(Vec<(String, Value)>) }

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self { Value::Obj(o) => o.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v), _ => None }
    }
    pub fn num(&self) -> Option<f64> { match self { Value::Num(n) if n.is_finite() => Some(*n), _ => None } }
    pub fn str(&self) -> Option<&str> { match self { Value::Str(s) => Some(s), _ => None } }
    pub fn arr(&self) -> Option<&[Value]> { match self { Value::Arr(a) => Some(a), _ => None } }
    pub fn nums<const N: usize>(&self) -> Option<[f64; N]> {
        let a = self.arr()?;
        if a.len() != N { return None; }
        let mut out = [0.0; N];
        for (o, v) in out.iter_mut().zip(a) { *o = v.num()?; }
        Some(out)
    }
}

pub fn parse(bytes: &[u8]) -> Option<Value> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut p = Parser { s: text.as_bytes(), i: 0 };
    let v = p.value(0)?;
    p.space();
    (p.i == p.s.len()).then_some(v)
}

struct Parser<'a> { s: &'a [u8], i: usize }
impl Parser<'_> {
    fn space(&mut self) { while matches!(self.s.get(self.i), Some(b' ' | b'\n' | b'\r' | b'\t')) { self.i += 1; } }
    fn eat(&mut self, c: u8) -> bool { self.space(); if self.s.get(self.i) == Some(&c) { self.i += 1; true } else { false } }
    fn value(&mut self, depth: u32) -> Option<Value> {
        if depth > 64 { return None; }
        self.space();
        match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut o = Vec::new();
                if self.eat(b'}') { return Some(Value::Obj(o)); }
                loop {
                    self.space();
                    let k = self.string()?;
                    if !self.eat(b':') { return None; }
                    o.push((k, self.value(depth + 1)?));
                    if self.eat(b'}') { return Some(Value::Obj(o)); }
                    if !self.eat(b',') { return None; }
                }
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                if self.eat(b']') { return Some(Value::Arr(a)); }
                loop {
                    a.push(self.value(depth + 1)?);
                    if self.eat(b']') { return Some(Value::Arr(a)); }
                    if !self.eat(b',') { return None; }
                }
            }
            b'"' => self.string().map(Value::Str),
            b't' => self.word("true", Value::Bool(true)),
            b'f' => self.word("false", Value::Bool(false)),
            b'n' => self.word("null", Value::Null),
            _ => {
                let start = self.i;
                while matches!(self.s.get(self.i), Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')) { self.i += 1; }
                std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok().map(Value::Num)
            }
        }
    }
    fn word(&mut self, w: &str, v: Value) -> Option<Value> {
        if self.s[self.i..].starts_with(w.as_bytes()) { self.i += w.len(); Some(v) } else { None }
    }
    fn hex(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        if self.s.get(self.i) != Some(&b'"') { return None; }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"', b'\\' => '\\', b'/' => '/', b'b' => '\u{8}', b'f' => '\u{c}',
                        b'n' => '\n', b'r' => '\r', b't' => '\t',
                        b'u' => {
                            let mut u = self.hex()?;
                            if (0xD800..0xDC00).contains(&u) {
                                if self.s.get(self.i..self.i + 2) != Some(b"\\u") { return None; }
                                self.i += 2;
                                let low = self.hex()?;
                                if !(0xDC00..0xE000).contains(&low) { return None; }
                                u = 0x10000 + ((u - 0xD800) << 10) + (low - 0xDC00);
                            }
                            char::from_u32(u)?
                        }
                        _ => return None,
                    };
                    out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                }
                0..=0x1F => return None,
                c => out.push(c),
            }
        }
    }
}
