/// Zero-allocation stack Shannon entropy for ASCII tokens; falls back to a small
/// sorted byte slice only for non-ASCII strings so hot path avoids `HashMap`.
pub fn shannon_entropy_bits(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    if s.is_ascii() {
        let mut counts = [0u16; 128];
        let mut total = 0u32;
        for b in s.bytes() {
            counts[b as usize] += 1;
            total += 1;
        }
        let inv = 1.0 / (total as f64);
        let mut h = 0.0;
        for &c in &counts {
            if c > 0 {
                let p = (c as f64) * inv;
                h -= p * p.log2();
            }
        }
        h
    } else {
        // Rare path: non-ASCII characters (no HashMap needed).
        let mut chars: [char; 64] = ['\0'; 64];
        let mut len = 0usize;
        let mut overflow = Vec::new();
        for c in s.chars() {
            if len < 64 {
                chars[len] = c;
                len += 1;
            } else {
                overflow.push(c);
            }
        }
        if overflow.is_empty() {
            let slice = &mut chars[..len];
            slice.sort_unstable();
            entropy_from_sorted_chars(slice)
        } else {
            let mut all = Vec::with_capacity(len + overflow.len());
            all.extend_from_slice(&chars[..len]);
            all.extend_from_slice(&overflow);
            all.sort_unstable();
            entropy_from_sorted_chars(&all)
        }
    }
}

fn entropy_from_sorted_chars(sorted: &[char]) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let inv = 1.0 / (sorted.len() as f64);
    let mut h = 0.0;
    let mut run = 1u32;
    for i in 1..sorted.len() {
        if sorted[i] == sorted[i - 1] {
            run += 1;
        } else {
            let p = (run as f64) * inv;
            h -= p * p.log2();
            run = 1;
        }
    }
    let p = (run as f64) * inv;
    h -= p * p.log2();
    h
}

#[inline]
pub fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, &ch) in b.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if ch != b'-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[inline]
pub fn is_hex_run(s: &str, min_len: usize) -> bool {
    s.len() >= min_len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[inline]
pub fn is_base32_secret(s: &str) -> bool {
    if s.len() < 16 {
        return false;
    }
    let mut has_digit = false;
    for b in s.bytes() {
        if matches!(b, b'2'..=b'7') {
            has_digit = true;
        } else if !b.is_ascii_uppercase() {
            return false;
        }
    }
    has_digit
}

/// Unconditional secret formats (prefixes, UUID, hex>=16, Base32>=16, token len>24).
#[inline]
pub fn is_hard_secret_format(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if bytes.len() > 24 && (s.is_ascii() || s.chars().count() > 24) {
        return true;
    }
    if bytes.len() >= 3 {
        let matched_prefix = match bytes[0] {
            b's' => s.starts_with("sk-"),
            b'g' => s.starts_with("ghp_") || s.starts_with("github_pat_") || s.starts_with("glpat-"),
            b'x' => s.starts_with("xoxb-") || s.starts_with("xoxp-"),
            b'A' => s.starts_with("AKIA"),
            _ => false,
        };
        if matched_prefix {
            return true;
        }
    }
    if bytes.len() >= 16 {
        return is_uuid(s) || is_hex_run(s, 16) || is_base32_secret(s);
    }
    false
}

/// Statistical secret check assuming `is_hard_secret_format(s)` has already been checked.
/// Skips `shannon_entropy_bits` (`f64::log2` over 128 buckets) for all words shorter than 10
/// chars and all pure single-script alphabetic words.
#[inline]
pub(crate) fn is_high_entropy_secret_after_hard(s: &str, threshold_bits: f64) -> bool {
    if s.len() < 8 {
        return false;
    }
    let (mut char_len, mut has_lower, mut has_upper, mut has_digit, mut has_sym) =
        (0usize, false, false, false, false);
    let mut all_alpha_or_zwnj = true;
    if s.is_ascii() {
        char_len = s.len();
        for &b in s.as_bytes() {
            if b.is_ascii_lowercase() {
                has_lower = true;
            } else if b.is_ascii_uppercase() {
                has_upper = true;
            } else if b.is_ascii_digit() {
                has_digit = true;
                all_alpha_or_zwnj = false;
            } else if !b.is_ascii_whitespace() {
                has_sym = true;
                all_alpha_or_zwnj = false;
            } else {
                all_alpha_or_zwnj = false;
            }
        }
    } else {
        for c in s.chars() {
            char_len += 1;
            if c.is_ascii_lowercase() {
                has_lower = true;
            } else if c.is_ascii_uppercase() {
                has_upper = true;
            } else if c.is_ascii_digit() {
                has_digit = true;
                all_alpha_or_zwnj = false;
            } else if c.is_ascii() && !c.is_whitespace() {
                has_sym = true;
                all_alpha_or_zwnj = false;
            } else if !(c.is_alphabetic() || c == '\u{200c}') {
                all_alpha_or_zwnj = false;
            }
        }
        if char_len < 8 {
            return false;
        }
    }

    let classes = (has_lower as u8) + (has_upper as u8) + (has_digit as u8) + (has_sym as u8);
    if classes >= 3 {
        return true;
    }

    let pure_single_script_alpha =
        !has_digit && !has_sym && !(has_lower && has_upper) && all_alpha_or_zwnj;
    if char_len < 10 || pure_single_script_alpha {
        return false;
    }

    let h = shannon_entropy_bits(s);
    if (char_len as f64) * h >= 44.0 {
        return true;
    }
    char_len >= 14 && h >= threshold_bits
}

pub fn is_high_entropy_secret(s: &str, threshold_bits: f64) -> bool {
    if s.is_empty() {
        return false;
    }
    if is_hard_secret_format(s) {
        return true;
    }
    is_high_entropy_secret_after_hard(s, threshold_bits)
}
