//! Newline-delimited JSON-RPC over stdio (Cerebro/ApexOS MCP wire format).

use anyhow::Result;
use serde_json::Value;
use tokio::io::{stdin, stdout, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const MAX_FRAME_BYTES: u64 = 16 * 1024 * 1024;

pub enum Frame {
    Value(Value),
    Eof,
    ParseError(String),
    Oversized { bytes: u64, id: Option<Value> },
}

/// Best-effort peek of a top-level JSON-RPC `"id"` field near the start of an oversized frame
/// so the client receives a correlated error response rather than hanging (`MCP-03`).
fn extract_leading_jsonrpc_id(prefix: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(prefix);
    let idx = text.find("\"id\"")?;
    let after_key = text[idx + 4..].trim_start();
    let after_colon = after_key.strip_prefix(':')?.trim_start();
    if after_colon.starts_with('"') {
        let mut de = serde_json::Deserializer::from_str(after_colon).into_iter::<Value>();
        if let Some(Ok(v @ Value::String(_))) = de.next() {
            return Some(v);
        }
    } else if after_colon.starts_with("null") {
        return Some(Value::Null);
    } else {
        let end = after_colon
            .find(|c: char| !(c.is_ascii_digit() || c == '-'))
            .unwrap_or(after_colon.len());
        if end > 0 {
            if let Ok(v) = serde_json::from_str::<Value>(&after_colon[..end]) {
                if v.is_number() {
                    return Some(v);
                }
            }
        }
    }
    None
}

/// Writer half — cloneable so `tools/call` can finish after the read loop
/// has already accepted a ping.
#[derive(Clone)]
pub struct SharedWriter {
    inner: std::sync::Arc<tokio::sync::Mutex<tokio::io::Stdout>>,
}

impl SharedWriter {
    pub fn new(writer: tokio::io::Stdout) -> Self {
        Self {
            inner: std::sync::Arc::new(tokio::sync::Mutex::new(writer)),
        }
    }

    pub async fn write(&self, value: &Value) -> Result<()> {
        let mut buf = serde_json::to_string(value)?;
        buf.push('\n');
        let mut w = self.inner.lock().await;
        w.write_all(buf.as_bytes()).await?;
        w.flush().await?;
        Ok(())
    }
}

pub struct StdioTransport {
    reader: BufReader<tokio::io::Stdin>,
    writer: SharedWriter,
}

impl StdioTransport {
    pub fn new() -> Self {
        Self {
            reader: BufReader::new(stdin()),
            writer: SharedWriter::new(stdout()),
        }
    }

    pub fn writer(&self) -> SharedWriter {
        self.writer.clone()
    }

    pub async fn read(&mut self) -> Result<Frame> {
        read_frame_bounded(&mut self.reader, MAX_FRAME_BYTES).await
    }

    pub async fn write(&mut self, value: &Value) -> Result<()> {
        self.writer.write(value).await
    }
}

async fn read_frame_bounded<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    max_frame_bytes: u64,
) -> Result<Frame> {
    let mut raw = Vec::new();
    // Read raw bytes up to `b'\n'` so stray non-UTF-8 bytes return a clean JSON-RPC
    // parse error on that single frame instead of aborting the MCP session (`MCP-02`).
    let n = {
        let mut limited = (&mut *reader).take(max_frame_bytes);
        limited.read_until(b'\n', &mut raw).await? as u64
    };
    if n == 0 {
        return Ok(Frame::Eof);
    }
    if n >= max_frame_bytes && !raw.ends_with(b"\n") {
        let peek_id = extract_leading_jsonrpc_id(&raw[..raw.len().min(512)]);
        let mut total = n;
        loop {
            let buf = reader.fill_buf().await?;
            if buf.is_empty() {
                break;
            }
            if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                total += (pos + 1) as u64;
                reader.consume(pos + 1);
                break;
            }
            let len = buf.len();
            total += len as u64;
            reader.consume(len);
        }
        return Ok(Frame::Oversized {
            bytes: total,
            id: peek_id,
        });
    }
    let line = String::from_utf8_lossy(&raw);
    match serde_json::from_str(line.trim()) {
        Ok(v) => Ok(Frame::Value(v)),
        Err(e) => Ok(Frame::ParseError(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn non_utf8_frame_yields_parse_error_and_stream_continues() {
        let mut input: Vec<u8> = vec![0xff, 0xfe, b'{', b'b', b'a', b'd', b'\n'];
        input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n");
        let mut reader = BufReader::new(&input[..]);

        let first = read_frame_bounded(&mut reader, MAX_FRAME_BYTES)
            .await
            .unwrap();
        assert!(matches!(first, Frame::ParseError(_)));

        let second = read_frame_bounded(&mut reader, MAX_FRAME_BYTES)
            .await
            .unwrap();
        match second {
            Frame::Value(v) => assert_eq!(v["id"], json!(7)),
            _ => panic!("expected valid JSON-RPC frame after non-UTF-8 line"),
        }
    }

    #[tokio::test]
    async fn oversized_frame_peeks_request_id_and_drains_newline() {
        let mut line = b"{\"jsonrpc\":\"2.0\",\"id\":\"req-42\",\"params\":{\"blob\":\"".to_vec();
        line.extend(std::iter::repeat_n(b'A', 256));
        line.extend_from_slice(b"\"}}\n{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"ping\"}\n");
        let mut reader = BufReader::new(&line[..]);

        let first = read_frame_bounded(&mut reader, 128).await.unwrap();
        match first {
            Frame::Oversized { bytes, id } => {
                assert!(bytes > 128);
                assert_eq!(id, Some(json!("req-42")));
            }
            _ => panic!("expected Frame::Oversized"),
        }

        let second = read_frame_bounded(&mut reader, 128).await.unwrap();
        match second {
            Frame::Value(v) => assert_eq!(v["id"], json!(99)),
            _ => panic!("expected stream recovery after oversized frame"),
        }
    }
}
