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

const SECRET_PREFIXES: [&str; 7] = [
    "sk-",
    "ghp_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "AKIA",
];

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
pub fn is_hard_secret_format(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.chars().count() > 24 {
        return true;
    }
    for p in SECRET_PREFIXES {
        if s.starts_with(p) {
            return true;
        }
    }
    is_uuid(s) || is_hex_run(s, 16) || is_base32_secret(s)
}

pub fn is_high_entropy_secret(s: &str, threshold_bits: f64) -> bool {
    let char_len = s.chars().count();
    if char_len == 0 {
        return false;
    }
    if is_hard_secret_format(s) {
        return true;
    }
    let (mut has_lower, mut has_upper, mut has_digit, mut has_sym) = (false, false, false, false);
    for c in s.chars() {
        if c.is_ascii_lowercase() {
            has_lower = true;
        } else if c.is_ascii_uppercase() {
            has_upper = true;
        } else if c.is_ascii_digit() {
            has_digit = true;
        } else if c.is_ascii() && !c.is_whitespace() {
            has_sym = true;
        }
    }
    let classes = (has_lower as u8) + (has_upper as u8) + (has_digit as u8) + (has_sym as u8);
    if char_len >= 8 && classes >= 3 {
        return true;
    }

    let pure_single_script_alpha =
        !has_digit && !has_sym && !(has_lower && has_upper) && s.chars().all(|c| c.is_alphabetic() || c == '\u{200c}');
    let h = shannon_entropy_bits(s);
    if char_len >= 10 && !pure_single_script_alpha && (char_len as f64) * h >= 44.0 {
        return true;
    }
    char_len >= 14 && !pure_single_script_alpha && h >= threshold_bits
}
