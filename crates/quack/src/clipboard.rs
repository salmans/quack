//! The owner's clipboard. The terminal is asked to set it with OSC 52, which works over ssh and
//! in most terminals; on macOS `pbcopy` sets it as well, for a terminal that ignores the request.

use std::io::{self, Write};

/// Puts the text on the owner's clipboard.
pub(crate) fn copy(text: &str) -> io::Result<()> {
    let mut out = io::stdout();
    write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()))?;
    out.flush()?;
    native(text)
}

#[cfg(target_os = "macos")]
fn native(text: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};

    let mut pbcopy = Command::new("pbcopy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = pbcopy.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    pbcopy.wait()?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn native(_: &str) -> io::Result<()> {
    Ok(())
}

/// The text on the owner's clipboard, read with the first of the system's own tools that answers.
pub(crate) fn paste() -> io::Result<String> {
    use std::process::{Command, Stdio};

    const TOOLS: [(&str, &[&str]); 3] = [
        ("pbpaste", &[]),
        ("wl-paste", &["--no-newline"]),
        ("xclip", &["-selection", "clipboard", "-out"]),
    ];
    let read = |(tool, args): &(&str, &[&str])| {
        let output = Command::new(tool)
            .args(*args)
            .stderr(Stdio::null())
            .output();
        let output = output.ok().filter(|output| output.status.success())?;
        String::from_utf8(output.stdout).ok()
    };
    TOOLS.iter().find_map(read).ok_or_else(|| {
        io::Error::other("none of pbpaste, wl-paste and xclip gave the clipboard's text")
    })
}

/// Standard base64 with padding, as OSC 52 takes it.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            match i <= chunk.len() {
                true => out.push(char::from(ALPHABET[(n >> shift & 63) as usize])),
                false => out.push('='),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_pads_to_whole_quads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64("héllo\n".as_bytes()), "aMOpbGxvCg==");
    }
}
