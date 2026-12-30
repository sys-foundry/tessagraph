//! MCP entry point over stdio (bounded JSON-RPC skeleton).
//! Rule 18 (AGENTS.md): refuses to start without --automation-read-root
//! and --automation-write-root; this skeleton touches NO files —
//! the server tools will follow behind the same contract.
use std::io::{BufRead, Write};

use craft_jsonrpc::{error_response, parse_error_response, read_line, RpcError};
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

/// Extracts --flag value / --flag=value from the argument list.
pub fn flag(args: &[String], name: &str) -> Option<String> {
    for (i, a) in args.iter().enumerate() {
        if a == name {
            return args.get(i + 1).cloned();
        }
        if let Some(v) = a.strip_prefix(&format!("{name}=")) {
            return Some(v.to_string());
        }
    }
    None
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
            Err(_) => writeln!(output, "{}", parse_error_response())?,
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
    fn flags_read_in_both_syntaxes() {
        let args: Vec<String> = ["--automation-read-root", "/r", "--automation-write-root=/w"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(flag(&args, "--automation-read-root").as_deref(), Some("/r"));
        assert_eq!(flag(&args, "--automation-write-root").as_deref(), Some("/w"));
        assert_eq!(flag(&args, "--absent"), None);
    }

    #[test]
    fn oversized_line_gets_parse_error() {
        let big = vec![b'a'; MAX_LINE.saturating_add(1)];
        let mut out: Vec<u8> = Vec::new();
        run(BufReader::new(&big[..]), &mut out).unwrap();
        let s = String::from_utf8_lossy(&out);
        assert!(s.contains("-32700"), "expected -32700, got: {s}");
    }
}
