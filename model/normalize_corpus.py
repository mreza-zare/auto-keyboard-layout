#!/usr/bin/env python3
"""Normalize English and Persian FrequencyWords corpora (CC BY-SA 4.0)."""

from __future__ import annotations

import argparse
import json
import math
import re
import unicodedata
from collections import Counter
from pathlib import Path

EN_RE = re.compile(r"^[a-z]+$")
FA_RE = re.compile(r"^[\u0621-\u0655\u067e\u0686\u0698\u06a9\u06af\u06cc\u06c0\u200c]+$")
EN_ONE_LETTER = {"a", "i"}
FA_ONE_LETTER = {"و"}

EN_CONTRACTION_FRAGMENTS = {
    "ll",
    "ve",
    "re",
    "don",
    "isn",
    "ain",
    "didn",
    "doesn",
    "wouldn",
    "shouldn",
    "couldn",
    "won",
    "shan",
    "aren",
    "weren",
    "hasn",
    "haven",
    "hadn",
}

INVISIBLE_NOISE = str.maketrans(
    {
        "\u0640": None,  # tatweel
        "\u200b": None,  # ZWSP
        "\u200d": None,  # ZWJ
        "\u200e": None,  # LRM
        "\u200f": None,  # RLM
        "\u202a": None,
        "\u202b": None,
        "\u202c": None,
        "\u202d": None,
        "\u202e": None,
        "\u2066": None,
        "\u2067": None,
        "\u2068": None,
        "\u2069": None,
        "\ufeff": None,  # BOM
    }
)

ARABIC_TO_PERSIAN = str.maketrans(
    {
        "\u064a": "\u06cc",  # ي -> ی
        "\u0649": "\u06cc",  # ى -> ی
        "\u0643": "\u06a9",  # ك -> ک
        "\u0629": "\u0647",  # ة -> ه
        "\u0623": "\u0627",  # أ -> ا
        "\u0625": "\u0627",  # إ -> ا
        "\u0671": "\u0627",  # ٱ -> ا
    }
)

VOWEL_DIACRITICS_RE = re.compile(r"[\u064b-\u0652\u0656-\u065f\u0670]")
ZWNJ_SPACE_RE = re.compile(r"[ \t]*\u200c+[ \t]*")


def normalize_fa(text: str) -> str:
    """NFC-safe Persian normalizer preserving internal ZWNJ and hamza letters."""
    s = unicodedata.normalize("NFC", text)
    s = s.translate(INVISIBLE_NOISE)
    s = s.translate(ARABIC_TO_PERSIAN)
    # Compose hamza/maddah sequences explicitly BEFORE stripping vowel diacritics.
    s = (
        s.replace("\u0647\u0654", "\u06c0")  # ه + ٔ -> ۀ
        .replace("\u06cc\u0654", "\u0626")   # ی + ٔ -> ئ
        .replace("\u0627\u0653", "\u0622")   # ا + ٓ -> آ
        .replace("\u0648\u0654", "\u0624")   # و + ٔ -> ؤ
    )
    s = VOWEL_DIACRITICS_RE.sub("", s)
    s = ZWNJ_SPACE_RE.sub("\u200c", s)
    s = s.strip(" \t\r\n\u200c")
    return s


def to_zipf_x1000(count: int, total_count: int) -> int:
    if count <= 0 or total_count <= 0:
        return 0
    val = round(1000.0 * (math.log10(count / total_count) + 9.0))
    return max(0, min(9000, int(val)))


def _read_raw_lines(path: Path) -> list[tuple[str, int]]:
    out: list[tuple[str, int]] = []
    for raw_line in path.read_text(encoding="utf-8-sig").splitlines():
        line = raw_line.strip()
        if not line:
            continue
        parts = line.split()
        if len(parts) < 2:
            continue
        try:
            cnt = int(parts[-1])
        except ValueError:
            continue
        word = " ".join(parts[:-1])
        out.append((word, cnt))
    return out


def _write_tsv(path: Path, counts: Counter[str], total_count: int) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    rows = [(w, to_zipf_x1000(c, total_count)) for w, c in counts.items()]
    rows.sort(key=lambda item: (-item[1], item[0]))
    path.write_text("".join(f"{w}\t{z}\n" for w, z in rows), encoding="utf-8")


def process_en(in_path: Path, out_path: Path) -> dict[str, int]:
    entries = _read_raw_lines(in_path)
    total_count = sum(c for _, c in entries if c > 0)
    counts: Counter[str] = Counter()
    noise_dropped = 0
    contractions_dropped = 0
    duplicates_merged = 0
    for word, cnt in entries:
        if cnt <= 0:
            continue
        low = word.lower()
        if not EN_RE.match(low):
            noise_dropped += 1
            continue
        if len(low) == 1 and low not in EN_ONE_LETTER:
            noise_dropped += 1
            continue
        if low in EN_CONTRACTION_FRAGMENTS:
            contractions_dropped += 1
            continue
        if low in counts:
            duplicates_merged += 1
        counts[low] += cnt
    _write_tsv(out_path, counts, total_count)
    return {
        "raw_entries": len(entries),
        "total_raw_count": total_count,
        "noise_dropped": noise_dropped,
        "contractions_dropped": contractions_dropped,
        "duplicates_merged": duplicates_merged,
        "final_entries": len(counts),
    }


def process_fa(in_path: Path, out_path: Path) -> dict[str, int]:
    entries = _read_raw_lines(in_path)
    total_count = sum(c for _, c in entries if c > 0)
    counts: Counter[str] = Counter()
    noise_dropped = 0
    arabic_variants_fixed = 0
    duplicates_merged = 0
    for word, cnt in entries:
        if cnt <= 0:
            continue
        norm = normalize_fa(word)
        if not norm or not FA_RE.match(norm):
            noise_dropped += 1
            continue
        if len(norm) == 1 and norm not in FA_ONE_LETTER:
            noise_dropped += 1
            continue
        if norm != word:
            arabic_variants_fixed += 1
        if norm in counts:
            duplicates_merged += 1
        counts[norm] += cnt
    _write_tsv(out_path, counts, total_count)
    return {
        "raw_entries": len(entries),
        "total_raw_count": total_count,
        "noise_dropped": noise_dropped,
        "arabic_variants_fixed": arabic_variants_fixed,
        "duplicates_merged": duplicates_merged,
        "final_entries": len(counts),
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--en-in", type=Path, required=True)
    parser.add_argument("--fa-in", type=Path, required=True)
    parser.add_argument("--en-out", type=Path, required=True)
    parser.add_argument("--fa-out", type=Path, required=True)
    args = parser.parse_args()
    summary = {
        "en": process_en(args.en_in, args.en_out),
        "fa": process_fa(args.fa_in, args.fa_out),
    }
    print(json.dumps(summary, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
