//! Messages of the Debug Adapter Protocol: a header with the length, then JSON.

use std::io::{self, BufRead, Read, Write};

use serde::Deserialize;
use serde_json::Value;

/// Longest message that is accepted
const LONGEST: usize = 16 << 20;

/// A request of the editor.
#[derive(Debug, Deserialize)]
pub(crate) struct Request {
    pub seq: i64,
    pub command: String,
    #[serde(default)]
    pub arguments: Value,
}

/// Reads one message. Nothing means that the editor closed the connection.
pub(crate) fn read(input: &mut impl BufRead) -> io::Result<Option<Request>> {
    let wrong = |text: &str| io::Error::new(io::ErrorKind::InvalidData, text.to_owned());
    let mut length = None;
    let mut started = false;
    loop {
        let mut line = String::new();
        if Read::take(&mut *input, 1024).read_line(&mut line)? == 0 {
            return if started { Err(wrong("the message has no body")) } else { Ok(None) };
        }
        started = true;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok().filter(|length| *length <= LONGEST);
        }
    }
    let mut body = vec![0; length.ok_or_else(|| wrong("the message has no usable length"))?];
    input.read_exact(&mut body)?;
    Ok(Some(serde_json::from_slice(&body)?))
}

/// Writes messages with increasing numbers.
pub(crate) struct Output<W> {
    out: W,
    seq: i64,
}

impl<W: Write> Output<W> {
    pub(crate) fn new(out: W) -> Self {
        Self { out, seq: 0 }
    }

    fn write(&mut self, mut message: Value) -> io::Result<()> {
        self.seq += 1;
        message["seq"] = self.seq.into();
        let text = message.to_string();
        write!(self.out, "Content-Length: {}\r\n\r\n{text}", text.len())?;
        self.out.flush()
    }

    pub(crate) fn event(&mut self, name: &str, body: Value) -> io::Result<()> {
        self.write(serde_json::json!({ "type": "event", "event": name, "body": body }))
    }

    /// Answers a request. The editor shows an error in a window, but not one of
    /// a value: it asks for those by itself and has a place for the error.
    pub(crate) fn respond(&mut self, request: &Request, result: Result<Value, String>) -> io::Result<()> {
        let mut message = serde_json::json!({
            "type": "response",
            "request_seq": request.seq,
            "command": request.command,
            "success": result.is_ok(),
        });
        let show = !matches!(request.command.as_str(), "evaluate" | "variables");
        match result {
            Ok(body) => message["body"] = body,
            Err(text) => {
                // Braces mark placeholders in this format.
                message["body"] = serde_json::json!({
                    "error": { "id": 1, "format": "{text}", "variables": { "text": text }, "showUser": show }
                });
                message["message"] = text.into();
            }
        }
        self.write(message)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]
mod tests {
    use super::*;

    #[test]
    fn messages_with_any_header() {
        let text = "content-length: 31\r\nOther: x\r\n\r\n{\"seq\":3,\"command\":\"threads\"}  rest";
        let mut input = text.as_bytes();
        let request = read(&mut input).unwrap().unwrap();
        assert_eq!((request.seq, request.command.as_str()), (3, "threads"));
        assert_eq!(input, b"rest");
    }

    #[test]
    fn damaged_messages_are_errors() {
        assert!(read(&mut &b""[..]).unwrap().is_none());
        for text in [
            "\r\n",
            "Content-Length: 5\r\n",
            "Content-Length: 5\r\n\r\n{}",
            "Content-Length: 2\r\n\r\n{}",
            "Content-Length: -1\r\n\r\n",
            "Content-Length: 99999999999\r\n\r\n",
        ] {
            assert!(read(&mut text.as_bytes()).is_err(), "{text:?}");
        }
        let long = vec![b'a'; 5000];
        assert!(read(&mut &long[..]).is_err());
    }
}
