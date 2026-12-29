#!/usr/bin/env python3
"""Extract shift-aware EN x FA keyboard layout collisions for ISIRI 9147 and Legacy."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from normalize_corpus import normalize_fa

ZWNJ = "\u200c"
ZWJ = "\u200d"

# Exact 47-key mappings adapted from amir2139/HomiKey (MIT, Copyright (c) 2026 Amir Homayoun).
US_UNSHIFTED = "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./"
US_SHIFTED = "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>?"

FA_STANDARD_UNSHIFTED = [
    ZWJ, "۱", "۲", "۳", "۴", "۵", "۶", "۷", "۸", "۹", "۰", "-", "=",
    "ض", "ص", "ث", "ق", "ف", "غ", "ع", "ه", "خ", "ح", "ج", "چ", "\\",
    "ش", "س", "ی", "ب", "ل", "ا", "ت", "ن", "م", "ک", "گ",
    "ظ", "ط", "ز", "ر", "ذ", "د", "پ", "و", ".", "/",
]
FA_STANDARD_SHIFTED = [
    "÷", "!", "\u066c", "\u066b", "\ufdfc", "\u066a", "×", "،", "*", ")", "(", "ـ", "+",
    "\u0652", "\u064c", "\u064d", "\u064b", "\u064f", "\u0650", "\u064e", "\u0651", "]", "[", "}", "{", "|",
    "ؤ", "ئ", "ي", "إ", "أ", "آ", "ة", "»", "«", ":", "؛",
    "ك", "\u0653", "ژ", "\u0670", ZWNJ, "\u0654", "ء", ">", "<", "؟",
]

FA_LEGACY_UNSHIFTED = [
    ZWJ, "۱", "۲", "۳", "۴", "۵", "۶", "۷", "۸", "۹", "۰", "-", "=",
    "ض", "ص", "ث", "ق", "ف", "غ", "ع", "ه", "خ", "ح", "ج", "چ", "پ",
    "ش", "س", "ی", "ب", "ل", "ا", "ت", "ن", "م", "ک", "گ",
    "ظ", "ط", "ز", "ر", "ذ", "د", "ئ", "و", ".", "/",
]
FA_LEGACY_SHIFTED = [
    "÷", "!", "@", "#", "$", "%", "^", "&", "*", ")", "(", "_", "+",
    "\u064b", "\u064c", "\u064d", "ريال", "،", "؛", ",", "]", "[", "\\", "}", "{", "|",
    "\u064e", "\u064f", "\u0650", "\u0651", "ۀ", "آ", "ـ", "«", "»", ":", "\"",
    "ة", "ي", "ژ", "ؤ", "إ", "أ", "ء", ">", "<", "؟",
]


def _build_maps(unshifted: list[str], shifted: list[str]) -> tuple[dict[str, str], dict[str, tuple[str, bool]]]:
    en_to_fa: dict[str, str] = {}
    fa_to_en_key: dict[str, tuple[str, bool]] = {}
    for ch, out in zip(US_UNSHIFTED, unshifted):
        en_to_fa[ch] = out
        fa_to_en_key.setdefault(out, (ch, False))
    for ch, out in zip(US_SHIFTED, shifted):
        en_to_fa[ch] = out
        fa_to_en_key.setdefault(out, (ch, True))
    return en_to_fa, fa_to_en_key


LAYOUTS = {
    "standard": _build_maps(FA_STANDARD_UNSHIFTED, FA_STANDARD_SHIFTED),
    "legacy": _build_maps(FA_LEGACY_UNSHIFTED, FA_LEGACY_SHIFTED),
}


def decode_raw_to_fa(raw: str, layout: str, convert_digits: bool = False) -> str:
    en_to_fa, _ = LAYOUTS[layout]
    out: list[str] = []
    for ch in raw:
        if not convert_digits and ch.isascii() and ch.isdigit():
            out.append(ch)
        else:
            out.append(en_to_fa.get(ch, ch))
    return "".join(out)


def fa_to_physical_keys(fa_word: str, layout: str) -> tuple[str, bool] | None:
    """Return (us_physical_ascii_string, uses_shift) or None if unmappable."""
    _, fa_to_en = LAYOUTS[layout]
    keys: list[str] = []
    uses_shift = False
    i = 0
    # Longest-match for multi-char outputs such as Legacy "ريال"
    max_len = max(len(k) for k in fa_to_en)
    while i < len(fa_word):
        matched = False
        for span in range(min(max_len, len(fa_word) - i), 0, -1):
            piece = fa_word[i : i + span]
            if piece in fa_to_en:
                key_ch, is_shift = fa_to_en[piece]
                keys.append(key_ch)
                if is_shift:
                    uses_shift = True
                i += span
                matched = True
                break
        if not matched:
            return None
    return "".join(keys), uses_shift


def self_verify_vectors(vectors_path: Path) -> None:
    data = json.loads(vectors_path.read_text(encoding="utf-8"))
    for case in data["layout_cases"]:
        got = decode_raw_to_fa(case["raw"], case["layout"], case.get("convert_digits", False))
        if got != case["fa"]:
            raise AssertionError(
                f"Vector mismatch ({case['layout']}): raw={case['raw']!r} expected={case['fa']!r} got={got!r}"
            )
    for case in data["normalize_cases"]:
        got = normalize_fa(case["input"])
        if got != case["expected"]:
            raise AssertionError(
                f"Normalize mismatch: input={case['input']!r} expected={case['expected']!r} got={got!r}"
            )


def _load_tsv(path: Path) -> dict[str, int]:
    out: dict[str, int] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        w, z = line.split("\t")
        out[w] = max(out.get(w, 0), int(z))
    return out


def _extract_for_layout(
    en_map: dict[str, int], fa_map: dict[str, int], layout: str
) -> list[tuple[str, int, str, int, str, int, float]]:
    # Build lowercase EN lookup for unshifted keys AND shift-insensitive collisions.
    rows: list[tuple[str, int, str, int, str, int, float]] = []
    seen: set[tuple[str, str]] = set()
    for fa_word, fa_zipf in fa_map.items():
        mapped = fa_to_physical_keys(fa_word, layout)
        if mapped is None:
            continue
        phys, uses_shift = mapped
        en_key = phys.lower()
        en_zipf = en_map.get(en_key)
        if en_zipf is None:
            continue
        pair = (en_key, fa_word)
        if pair in seen:
            continue
        seen.add(pair)
        ratio = 10.0 ** ((en_zipf - fa_zipf) / 1000.0)
        rows.append((phys, 1 if uses_shift else 0, en_key, en_zipf, fa_word, fa_zipf, ratio))
    rows.sort(key=lambda r: (-min(r[3], r[5]), r[1], r[0]))
    return rows


def _write_collisions(path: Path, rows: list[tuple[str, int, str, int, str, int, float]]) -> None:
    lines = ["keys\tshift_sensitive\ten_word\ten_zipf\tfa_word\tfa_zipf\tfreq_ratio\n"]
    for phys, ss, en_w, en_z, fa_w, fa_z, ratio in rows:
        lines.append(f"{phys}\t{ss}\t{en_w}\t{en_z}\t{fa_w}\t{fa_z}\t{ratio:.4f}\n")
    path.write_text("".join(lines), encoding="utf-8")


def run(en_tsv: Path, fa_tsv: Path, out_dir: Path) -> dict[str, object]:
    en_map = _load_tsv(en_tsv)
    fa_map = _load_tsv(fa_tsv)
    std_rows = _extract_for_layout(en_map, fa_map, "standard")
    leg_rows = _extract_for_layout(en_map, fa_map, "legacy")
    _write_collisions(out_dir / "collisions_isiri9147.tsv", std_rows)
    _write_collisions(out_dir / "collisions_legacy.tsv", leg_rows)

    std_pairs = {(r[2], r[4]) for r in std_rows}
    leg_pairs = {(r[2], r[4]) for r in leg_rows}
    std_pure = [r for r in std_rows if r[1] == 0]
    return {
        "standard_total": len(std_rows),
        "standard_unshifted": len(std_pure),
        "legacy_total": len(leg_rows),
        "legacy_unshifted": sum(1 for r in leg_rows if r[1] == 0),
        "standard_only": len(std_pairs - leg_pairs),
        "legacy_only": len(leg_pairs - std_pairs),
        "top_25_standard_unshifted": [
            {
                "keys": r[0],
                "en": r[2],
                "en_zipf": r[3],
                "fa": r[4],
                "fa_zipf": r[5],
                "ratio": round(r[6], 3),
            }
            for r in std_pure[:25]
        ],
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--en", type=Path, required=True)
    parser.add_argument("--fa", type=Path, required=True)
    parser.add_argument("--vectors", type=Path, required=True)
    parser.add_argument("--out-dir", type=Path, required=True)
    args = parser.parse_args()
    self_verify_vectors(args.vectors)
    summary = run(args.en, args.fa, args.out_dir)
    print(json.dumps(summary, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
