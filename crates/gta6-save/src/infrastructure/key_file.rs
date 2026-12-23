//! Leitura textual do arquivo `gta6_save_tool.py` para extrair `INNER_STATE` e `OUTER_STATE`.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::domain::{SaveError, SealKeys};

/// Tamanho máximo aceito (1 MiB) para rejeitar arquivos arbitrários grandes.
pub const MAX_KEY_FILE_BYTES: u64 = 1024 * 1024;

/// Lê o arquivo de chaves em disco apenas como texto UTF-8, sem jamais executá-lo.
pub fn read_key_file(path: &Path) -> Result<SealKeys, SaveError> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_KEY_FILE_BYTES {
        return Err(SaveError::BadKeyFile);
    }

    let mut bytes = Vec::new();
    file.take(MAX_KEY_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if (bytes.len() as u64) > MAX_KEY_FILE_BYTES {
        return Err(SaveError::BadKeyFile);
    }

    let text = std::str::from_utf8(&bytes).map_err(|_| SaveError::BadKeyFile)?;
    parse_key_file(text).ok_or(SaveError::BadKeyFile)
}

/// Extrai `INNER_STATE` e `OUTER_STATE` atribuídos na coluna 0 do script Python.
pub fn parse_key_file(text: &str) -> Option<SealKeys> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut scanner = Scanner {
        bytes: text.as_bytes(),
        pos: 0,
    };

    let mut inner: Option<[u32; 8]> = None;
    let mut outer: Option<[u32; 8]> = None;

    while !scanner.is_eof() {
        if let Some(kind) = scanner.try_match_state_lhs() {
            let values = scanner.parse_state_rhs()?;
            match kind {
                StateKind::Inner => {
                    if inner.is_some_and(|prev| prev != values) {
                        return None;
                    }
                    inner = Some(values);
                }
                StateKind::Outer => {
                    if outer.is_some_and(|prev| prev != values) {
                        return None;
                    }
                    outer = Some(values);
                }
            }
        } else {
            scanner.skip_non_matching_line();
        }
    }

    Some(SealKeys {
        inner: inner?,
        outer: outer?,
    })
}

#[derive(Clone, Copy)]
enum StateKind {
    Inner,
    Outer,
}

struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Scanner<'a> {
    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn advance_while(&mut self, pred: impl Fn(u8) -> bool) {
        while self.peek().is_some_and(&pred) {
            self.pos += 1;
        }
    }

    fn try_match_state_lhs(&mut self) -> Option<StateKind> {
        let rest = self.bytes.get(self.pos..)?;
        let (kind, name_len) = if rest.starts_with(b"INNER_STATE") {
            (StateKind::Inner, b"INNER_STATE".len())
        } else if rest.starts_with(b"OUTER_STATE") {
            (StateKind::Outer, b"OUTER_STATE".len())
        } else {
            return None;
        };

        // Garante nome exato na coluna 0 (rejeita sufixos como `INNER_STATE_2`).
        if rest.get(name_len).is_some_and(|&b| is_ident_byte(b)) {
            return None;
        }

        let mut idx = name_len;
        while rest.get(idx).is_some_and(|&b| b == b' ' || b == b'\t') {
            idx += 1;
        }

        // Exige atribuição simples `=`, ignorando comparações `==`.
        if rest.get(idx) != Some(&b'=') || rest.get(idx + 1) == Some(&b'=') {
            return None;
        }

        self.pos += idx + 1;
        Some(kind)
    }

    fn parse_state_rhs(&mut self) -> Option<[u32; 8]> {
        self.advance_while(|b| b == b' ' || b == b'\t');
        let close = match self.peek()? {
            b'(' => b')',
            b'[' => b']',
            _ => return None,
        };
        self.pos += 1;

        let mut values = [0u32; 8];
        let mut count = 0usize;

        loop {
            self.skip_ws_and_comments();
            if self.peek() == Some(close) {
                self.pos += 1;
                break;
            }

            let val = self.parse_u32()?;
            let slot = values.get_mut(count)?;
            *slot = val;
            count += 1;

            self.skip_ws_and_comments();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b) if b == close => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }

        if count != 8 || !self.consume_line_tail() {
            return None;
        }
        Some(values)
    }

    fn consume_line_tail(&mut self) -> bool {
        while let Some(b) = self.peek() {
            match b {
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'#' => {
                    self.skip_to_newline();
                    break;
                }
                b'\n' => {
                    self.pos += 1;
                    break;
                }
                _ => return false,
            }
        }
        true
    }

    fn skip_ws_and_comments(&mut self) {
        while let Some(b) = self.peek() {
            match b {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                b'#' => self.skip_to_newline(),
                _ => break,
            }
        }
    }

    fn skip_to_newline(&mut self) {
        while let Some(b) = self.peek() {
            self.pos += 1;
            if b == b'\n' {
                break;
            }
        }
    }

    // Ignora linhas comuns do script, incluindo comentários e docstrings multilinhas.
    fn skip_non_matching_line(&mut self) {
        while let Some(b) = self.peek() {
            match b {
                b'\n' => {
                    self.pos += 1;
                    break;
                }
                b'#' => {
                    self.skip_to_newline();
                    break;
                }
                b'"' | b'\'' => {
                    let triple = [b, b, b];
                    if self
                        .bytes
                        .get(self.pos..)
                        .is_some_and(|s| s.starts_with(&triple))
                    {
                        self.pos += 3;
                        self.skip_triple_quoted(b);
                    } else {
                        self.pos += 1;
                        self.skip_single_quoted(b);
                    }
                }
                _ => self.pos += 1,
            }
        }
    }

    fn skip_triple_quoted(&mut self, quote: u8) {
        let delim = [quote, quote, quote];
        while let Some(rest) = self.bytes.get(self.pos..) {
            if rest.is_empty() {
                break;
            }
            if rest.starts_with(&delim) {
                self.pos += 3;
                return;
            }
            if rest.starts_with(b"\\") {
                self.pos = (self.pos + 2).min(self.bytes.len());
            } else {
                self.pos += 1;
            }
        }
    }

    fn skip_single_quoted(&mut self, quote: u8) {
        while let Some(b) = self.peek() {
            if b == quote {
                self.pos += 1;
                return;
            }
            if b == b'\n' {
                return;
            }
            if b == b'\\' {
                self.pos += 1;
                if self.peek().is_some_and(|escaped| escaped != b'\n') {
                    self.pos += 1;
                }
            } else {
                self.pos += 1;
            }
        }
    }

    fn parse_u32(&mut self) -> Option<u32> {
        let start = self.pos;
        self.advance_while(|b| b.is_ascii_alphanumeric() || b == b'_');
        let token = self.bytes.get(start..self.pos)?;
        parse_u32_token(token)
    }
}

const fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || !b.is_ascii()
}

fn parse_u32_token(token: &[u8]) -> Option<u32> {
    if token.is_empty()
        || token.starts_with(b"_")
        || token.ends_with(b"_")
        || token.windows(2).any(|w| w == b"__")
    {
        return None;
    }

    if let Some(rest) = token
        .strip_prefix(b"0x")
        .or_else(|| token.strip_prefix(b"0X"))
    {
        let rest = rest.strip_prefix(b"_").unwrap_or(rest);
        let mut value: u32 = 0;
        let mut has_digit = false;
        for &b in rest {
            if b == b'_' {
                continue;
            }
            let digit = (b as char).to_digit(16)?;
            value = value.checked_mul(16)?.checked_add(digit)?;
            has_digit = true;
        }
        return has_digit.then_some(value);
    }

    let mut value: u32 = 0;
    let mut has_digit = false;
    for &b in token {
        if b == b'_' {
            continue;
        }
        if !b.is_ascii_digit() {
            return None;
        }
        let digit = u32::from(b - b'0');
        value = value.checked_mul(10)?.checked_add(digit)?;
        has_digit = true;
    }
    has_digit.then_some(value)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn parses_tuples_with_bom_crlf_comments_trailing_comma_and_underscores() {
        let script = concat!(
            "\u{FEFF}#!/usr/bin/env python3\r\n",
            "# Script inventado para teste\r\n",
            "INNER_STATE = (\r\n",
            "    0x0102_0304, 0X0506_0708, # par inicial\r\n",
            "    0x_0000_0003, 4, 5, 6,\r\n",
            "    0xDEAD_BEEF, 4_294_967_295, # u32::MAX com vírgula final\r\n",
            ") # fim do inner\r\n",
            "OUTER_STATE = (10, 20, 30, 40, 50, 60, 70, 80)\r\n",
        );

        let keys = parse_key_file(script).unwrap();
        assert_eq!(
            keys.inner,
            [0x0102_0304, 0x0506_0708, 3, 4, 5, 6, 0xDEAD_BEEF, u32::MAX]
        );
        assert_eq!(keys.outer, [10, 20, 30, 40, 50, 60, 70, 80]);
    }

    #[test]
    fn parses_lists_and_reversed_order_without_trailing_newline() {
        let script = concat!(
            "OUTER_STATE=[100, 200, 300, 400, 500, 600, 700, 800,]\n",
            "INNER_STATE = [1, 2, 3, 4, 5, 6, 7, 8]",
        );

        let keys = parse_key_file(script).unwrap();
        assert_eq!(keys.inner, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(keys.outer, [100, 200, 300, 400, 500, 600, 700, 800]);
    }

    #[test]
    fn accepts_only_exact_names_at_column_zero() {
        let fake_only = concat!(
            "MY_INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE_2 = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "    INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "\tOUTER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "# INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "OUTER_STATE = (9, 9, 9, 9, 9, 9, 9, 9)\n",
        );
        assert!(parse_key_file(fake_only).is_none());

        let with_real_inner =
            format!("{fake_only}INNER_STATE = (11, 22, 33, 44, 55, 66, 77, 88)\n");
        let keys = parse_key_file(&with_real_inner).unwrap();
        assert_eq!(keys.inner, [11, 22, 33, 44, 55, 66, 77, 88]);
        assert_eq!(keys.outer, [9; 8]);
    }

    #[test]
    fn ignores_examples_inside_python_docstrings() {
        let script = concat!(
            "\"\"\"\n",
            "Exemplo no cabeçalho:\n",
            "INNER_STATE = (0, 0, 0, 0, 0, 0, 0, 0)\n",
            "\"\"\"\n",
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "OUTER_STATE = (8, 7, 6, 5, 4, 3, 2, 1)\n",
        );

        let keys = parse_key_file(script).unwrap();
        assert_eq!(keys.inner, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(keys.outer, [8, 7, 6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn rejects_wrong_arity_overflow_and_malformed_syntax() {
        let outer = "OUTER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n";
        let bad_inners = [
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7)\n",
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8, 9)\n",
            "INNER_STATE = (0x1_0000_0000, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = (4294967296, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = (-1, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8]\n",
            "INNER_STATE = (0x11__22, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = (123_, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = (_123, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = (0x, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8) + (9,)\n",
        ];

        for bad in bad_inners {
            let text = format!("{bad}{outer}");
            assert!(parse_key_file(&text).is_none(), "deveria rejeitar: {bad}");
        }
    }

    #[test]
    fn accepts_identical_duplicate_and_rejects_conflicting_duplicate() {
        let same_dup = concat!(
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = [0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8]\n",
            "OUTER_STATE = (8, 7, 6, 5, 4, 3, 2, 1)\n",
        );
        assert!(parse_key_file(same_dup).is_some());

        let conflicting_inner = concat!(
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 9)\n",
            "OUTER_STATE = (8, 7, 6, 5, 4, 3, 2, 1)\n",
        );
        assert!(parse_key_file(conflicting_inner).is_none());

        let conflicting_outer = concat!(
            "INNER_STATE = (1, 2, 3, 4, 5, 6, 7, 8)\n",
            "OUTER_STATE = (8, 7, 6, 5, 4, 3, 2, 1)\n",
            "OUTER_STATE = (0, 7, 6, 5, 4, 3, 2, 1)\n",
        );
        assert!(parse_key_file(conflicting_outer).is_none());
    }

    #[test]
    fn read_key_file_validates_size_utf8_and_content() {
        let dir = tempdir().unwrap();

        let ok_path = dir.path().join("gta6_save_tool.py");
        fs::write(
            &ok_path,
            concat!(
                "INNER_STATE = (10, 20, 30, 40, 50, 60, 70, 80)\n",
                "OUTER_STATE = (80, 70, 60, 50, 40, 30, 20, 10)\n",
            ),
        )
        .unwrap();
        let keys = read_key_file(&ok_path).unwrap();
        assert_eq!(keys.inner, [10, 20, 30, 40, 50, 60, 70, 80]);

        let huge_path = dir.path().join("huge.py");
        let mut huge = vec![b'#'; (MAX_KEY_FILE_BYTES as usize) + 1];
        huge[0] = b'#';
        fs::write(&huge_path, huge).unwrap();
        assert!(matches!(
            read_key_file(&huge_path),
            Err(SaveError::BadKeyFile)
        ));

        let bad_utf8_path = dir.path().join("binary.py");
        fs::write(&bad_utf8_path, [0xFF, 0xFE, 0x00, 0x80]).unwrap();
        assert!(matches!(
            read_key_file(&bad_utf8_path),
            Err(SaveError::BadKeyFile)
        ));

        let empty_path = dir.path().join("unrelated.py");
        fs::write(&empty_path, "print('ola')\n").unwrap();
        assert!(matches!(
            read_key_file(&empty_path),
            Err(SaveError::BadKeyFile)
        ));

        let missing_path = dir.path().join("missing.py");
        assert!(matches!(
            read_key_file(&missing_path),
            Err(SaveError::Io(_))
        ));
    }

    #[test]
    fn never_leaks_key_values_in_debug_or_errors() {
        let dir = tempdir().unwrap();
        let bad_path = dir.path().join("broken_tool.py");
        fs::write(&bad_path, "INNER_STATE = (777888999, 1, 2)\n").unwrap();

        let err = read_key_file(&bad_path).unwrap_err();
        assert!(!format!("{err}").contains("777888999"));
        assert!(!format!("{err:?}").contains("777888999"));

        let keys = SealKeys {
            inner: [777_888_999; 8],
            outer: [111_222_333; 8],
        };
        assert!(!format!("{keys:?}").contains("777888999"));
        assert!(!format!("{keys:?}").contains("111222333"));
    }
}
