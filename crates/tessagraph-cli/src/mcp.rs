//! MCP entry point over stdio (bounded JSON-RPC skeleton).
//! Rule 18 (AGENTS.md): refuses to start without --automation-read-root
//! and --automation-write-root; this skeleton touches NO files —
//! the server tools will follow behind the same contract.
use std::io::{BufRead, Write};

use craft_jsonrpc::{error_response, parse_error_response, read_line, skip_line, LineError, RpcError};
use serde_json::Value;

/// Size guard: a JSON-RPC line larger than 1 MiB is rejected.
pub const MAX_LINE: usize = 1_048_576;

/// Rule 18: refuses to start without both automation roots.
pub fn refuse_without_roots(
    read_root: Option<&str>,
    write_root: Option<&str>,
) -> Result<(String, String), String> {
    match (read_root, write_root) {
        (Some(r), Some(w)) if !r.is_empty() && !w.is_empty() => Ok((r.into(), w.into())),
        _ => Err("mcp requires --automation-read-root and --automation-write-root".into()),
    }
}

/// One line -> one response (None: nothing to write, notification or noise).
pub fn handle_line(line: &[u8]) -> Option<Value> {
    let value: Value = match serde_json::from_slice(line) {
        Ok(v) => v,
        Err(_) => return Some(parse_error_response()),
    };
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    if value.get("method").is_some() && !id.is_null() {
        // Skeleton: no tools exposed yet — normal error, not a panic.
        Some(error_response(
            id,
            RpcError::new(-32601, "no tools in mcp skeleton yet"),
        ))
    } else {
        None
    }
}

pub fn run(mut input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    loop {
        match read_line(&mut input, MAX_LINE) {
            Ok(None) => return Ok(()),
            Ok(Some(line)) => {
                if let Some(resp) = handle_line(&line) {
                    writeln!(output, "{resp}")?;
                }
            }
            Err(LineError::TooLong) => {
                writeln!(output, "{}", parse_error_response())?;
                // The rest of the refused line is not another message.
                skip_line(&mut input)?;
            }
            Err(LineError::Io(error)) => return Err(error),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod mcp_skeleton_tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn request_without_tools_gets_32601() {
        let resp = handle_line(br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).unwrap();
        assert_eq!(resp["error"]["code"], -32601);
        assert_eq!(resp["id"], 1);
    }

    #[test]
    fn invalid_json_gets_32700() {
        let resp = handle_line(b"{nope").unwrap();
        assert_eq!(resp["error"]["code"], -32700);
    }

    #[test]
    fn notification_is_silent() {
        assert!(handle_line(br#"{"jsonrpc":"2.0","method":"notify/quit"}"#).is_none());
    }

    #[test]
    fn startup_refused_without_roots() {
        assert!(refuse_without_roots(None, None).is_err());
        assert!(refuse_without_roots(Some("/r"), None).is_err());
        assert!(refuse_without_roots(Some("/r"), Some("/w")).is_ok());
    }

    #[test]
    fn oversized_line_gets_parse_error() {
        let mut input = vec![b'a'; MAX_LINE.saturating_add(1)];
        input.extend_from_slice(b"{\"id\":7,\"method\":\"x\"}\n{\"id\":8,\"method\":\"x\"}\n");
        let mut out: Vec<u8> = Vec::new();
        run(BufReader::new(&input[..]), &mut out).unwrap();
        let answers: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(answers.len(), 2, "one refusal, one answer: {answers:?}");
        assert_eq!(answers[0]["error"]["code"], -32700);
        assert_eq!(answers[1]["id"], 8);
    }

    #[test]
    fn a_failing_input_ends_the_session() {
        struct Broken;
        impl std::io::Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("unplugged"))
            }
        }
        assert!(run(BufReader::new(Broken), Vec::new()).is_err());
    }
}
