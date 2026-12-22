//! Minimal zero-dependency RFC 8259 JSON writer for outgoing FFI responses.

use std::fmt::Write;

pub struct JsonWriter {
    buf: String,
    need_comma: Vec<bool>,
}

impl JsonWriter {
    pub fn new() -> Self {
        Self {
            buf: String::with_capacity(256),
            need_comma: Vec::new(),
        }
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: String::with_capacity(cap),
            need_comma: Vec::new(),
        }
    }

    fn sep(&mut self) {
        if let Some(last) = self.need_comma.last_mut() {
            if *last {
                self.buf.push(',');
            }
            *last = true;
        }
    }

    pub fn begin_object(&mut self) -> &mut Self {
        self.sep();
        self.buf.push('{');
        self.need_comma.push(false);
        self
    }

    pub fn end_object(&mut self) -> &mut Self {
        self.buf.push('}');
        self.need_comma.pop();
        self
    }

    pub fn begin_array(&mut self) -> &mut Self {
        self.sep();
        self.buf.push('[');
        self.need_comma.push(false);
        self
    }

    pub fn end_array(&mut self) -> &mut Self {
        self.buf.push(']');
        self.need_comma.pop();
        self
    }

    pub fn key(&mut self, k: &str) -> &mut Self {
        self.sep();
        self.write_escaped(k);
        self.buf.push(':');
        // Value immediately follows key, so suppress comma before it.
        if let Some(last) = self.need_comma.last_mut() {
            *last = false;
        }
        self
    }

    pub fn str(&mut self, s: &str) -> &mut Self {
        self.sep();
        self.write_escaped(s);
        self
    }

    pub fn opt_str(&mut self, s: Option<&str>) -> &mut Self {
        match s {
            Some(v) => self.str(v),
            None => self.null(),
        }
    }

    pub fn u64(&mut self, n: u64) -> &mut Self {
        self.sep();
        let _ = write!(self.buf, "{n}");
        self
    }

    pub fn opt_u64(&mut self, n: Option<u64>) -> &mut Self {
        match n {
            Some(v) => self.u64(v),
            None => self.null(),
        }
    }

    pub fn i64(&mut self, n: i64) -> &mut Self {
        self.sep();
        let _ = write!(self.buf, "{n}");
        self
    }

    pub fn bool(&mut self, v: bool) -> &mut Self {
        self.sep();
        self.buf.push_str(if v { "true" } else { "false" });
        self
    }

    pub fn opt_bool(&mut self, v: Option<bool>) -> &mut Self {
        match v {
            Some(b) => self.bool(b),
            None => self.null(),
        }
    }

    pub fn null(&mut self) -> &mut Self {
        self.sep();
        self.buf.push_str("null");
        self
    }

    pub fn kv_str(&mut self, k: &str, v: &str) -> &mut Self {
        self.key(k).str(v)
    }

    pub fn kv_opt_str(&mut self, k: &str, v: Option<&str>) -> &mut Self {
        self.key(k).opt_str(v)
    }

    pub fn kv_u64(&mut self, k: &str, v: u64) -> &mut Self {
        self.key(k).u64(v)
    }

    pub fn kv_opt_u64(&mut self, k: &str, v: Option<u64>) -> &mut Self {
        self.key(k).opt_u64(v)
    }

    pub fn kv_bool(&mut self, k: &str, v: bool) -> &mut Self {
        self.key(k).bool(v)
    }

    pub fn kv_opt_bool(&mut self, k: &str, v: Option<bool>) -> &mut Self {
        self.key(k).opt_bool(v)
    }

    pub fn finish(self) -> String {
        self.buf
    }

    fn write_escaped(&mut self, s: &str) {
        self.buf.push('"');
        for ch in s.chars() {
            match ch {
                '"' => self.buf.push_str("\\\""),
                '\\' => self.buf.push_str("\\\\"),
                '\x08' => self.buf.push_str("\\b"),
                '\x0c' => self.buf.push_str("\\f"),
                '\n' => self.buf.push_str("\\n"),
                '\r' => self.buf.push_str("\\r"),
                '\t' => self.buf.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    let _ = write!(self.buf, "\\u{:04x}", c as u32);
                }
                c => self.buf.push(c),
            }
        }
        self.buf.push('"');
    }
}

impl Default for JsonWriter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_strings_and_nests_correctly() {
        let mut j = JsonWriter::new();
        j.begin_object()
            .kv_str("msg", "hello \"world\"\nline2\t\\end\x07")
            .kv_u64("size", 42)
            .kv_opt_str("none", None)
            .key("items")
            .begin_array()
            .str("café")
            .bool(true)
            .end_array()
            .end_object();
        let out = j.finish();
        assert_eq!(
            out,
            r#"{"msg":"hello \"world\"\nline2\t\\end\u0007","size":42,"none":null,"items":["café",true]}"#
        );
    }
}
