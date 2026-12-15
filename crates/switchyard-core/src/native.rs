// SPDX-License-Identifier: GPL-3.0-or-later

//! One native messaging request and response per invocation.

use crate::{Browser, config, visible_browsers};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read, Write};

// The only supported request is a small JSON object naming an action.
const MAX_REQUEST_BYTES: u32 = 64 * 1024;

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    action: String,
}

fn parse_request(body: &[u8]) -> Option<Request> {
    // Serde can also deserialize a struct from a positional array. The
    // extension protocol requires an object with named fields.
    if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return None;
    }
    serde_json::from_slice(body).ok()
}

pub fn run(installed: impl FnOnce() -> Vec<Browser>) {
    let _ = exchange(io::stdin().lock(), io::stdout().lock(), installed);
}

pub(crate) fn exchange(
    mut input: impl Read,
    mut output: impl Write,
    installed: impl FnOnce() -> Vec<Browser>,
) -> io::Result<()> {
    let mut header = [0; 4];
    input.read_exact(&mut header)?;
    let length = u32::from_ne_bytes(header);
    let response = if length > MAX_REQUEST_BYTES {
        json!({"error": "request too large"})
    } else {
        let mut body = vec![0; length as usize];
        input.read_exact(&mut body)?;
        match parse_request(&body) {
            Some(request) if request.action == "listBrowsers" => list_browsers(&installed()),
            Some(request) => json!({"error": format!("unknown action: {}", request.action)}),
            None => json!({"error": "invalid request"}),
        }
    };
    let payload = serde_json::to_vec(&response)?;
    let response_size = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Native response too large"))?;
    output.write_all(&response_size.to_ne_bytes())?;
    output.write_all(&payload)
}

fn list_browsers(installed: &[Browser]) -> Value {
    let config = config::current_or_default();
    let browsers = visible_browsers(installed, &config);
    let summaries: Vec<_> = browsers
        .iter()
        .map(|browser| json!({"id": browser.id, "name": browser.name}))
        .collect();
    json!({"browsers": summaries})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_frame_is_rejected_before_reading_its_body() {
        let mut message = u32::MAX.to_ne_bytes().to_vec();
        message.extend_from_slice(b"unread");
        let mut input = message.as_slice();
        let mut output = Vec::new();
        exchange(&mut input, &mut output, || panic!()).unwrap();
        assert_eq!(input, b"unread");
        let response: Value = serde_json::from_slice(&output[4..]).unwrap();
        assert!(response["error"].is_string());
    }
}
