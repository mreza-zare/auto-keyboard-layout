import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import normalize_corpus  # noqa: E402
import extract_collisions  # noqa: E402


class TestModelPipeline(unittest.TestCase):
    def test_normalize_fa_unifies_arabic_composes_hamza_and_cleans_zwnj(self) -> None:
        self.assertEqual(normalize_corpus.normalize_fa("اين"), "این")
        self.assertEqual(normalize_corpus.normalize_fa("كتاب"), "کتاب")
        self.assertEqual(normalize_corpus.normalize_fa("مدرسة"), "مدرسه")
        self.assertEqual(normalize_corpus.normalize_fa("أحمد"), "احمد")
        self.assertEqual(normalize_corpus.normalize_fa("ه\u0654"), "ۀ")
        self.assertEqual(normalize_corpus.normalize_fa("ا\u0653"), "آ")
        self.assertEqual(normalize_corpus.normalize_fa("ی\u0654"), "ئ")
        self.assertEqual(normalize_corpus.normalize_fa("و\u0654"), "ؤ")
        self.assertEqual(normalize_corpus.normalize_fa("\u200cمی  \u200c\u200cخوام\u200c"), "می\u200cخوام")
        self.assertEqual(normalize_corpus.normalize_fa("\u200e\u200bسلام\u200f\ufeff"), "سلام")

    def test_normalize_en_merges_case_retains_contraction_heads_and_clamps_zipf(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p_in = Path(tmp) / "en.txt"
            p_out = Path(tmp) / "en_freq.tsv"
            p_in.write_text("May 100\nmay 200\nain 50\ndon 90\nwon 120\na 1000\nz 500\nof 400\nhello 1\n", encoding="utf-8")
            stats = normalize_corpus.process_en(p_in, p_out)
            rows = dict(line.split("\t") for line in p_out.read_text(encoding="utf-8").splitlines())
            self.assertIn("may", rows)
            self.assertNotIn("May", rows)
            # Retain ain/don/won so they stay protected from false EN->FA AutoFix (e.g. ain -> شهد).
            self.assertIn("ain", rows)
            self.assertIn("don", rows)
            self.assertIn("won", rows)
            self.assertIn("a", rows)
            self.assertNotIn("z", rows)
            self.assertGreaterEqual(int(rows["hello"]), 0)
            self.assertLessEqual(int(rows["hello"]), 9000)
            self.assertGreater(stats["duplicates_merged"], 0)

    def test_normalize_fa_drops_punctuation_joined_noise_and_merges_variants(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p_in = Path(tmp) / "fa.txt"
            p_out = Path(tmp) / "fa_freq.tsv"
            p_in.write_text(
                "، 9999\nاين 100\nاین 200\nمتاسفم.من 18\nhello 50\nو 700\nا 20\nكتاب 10\nکتاب 20\n\n",
                encoding="utf-8",
            )
            stats = normalize_corpus.process_fa(p_in, p_out)
            rows = dict(line.split("\t") for line in p_out.read_text(encoding="utf-8").splitlines())
            self.assertEqual(set(rows.keys()), {"این", "و", "کتاب"})
            self.assertEqual(stats["arabic_variants_fixed"], 2)
            self.assertEqual(stats["duplicates_merged"], 2)

    def test_zipf_x1000_handles_zero_and_tiny_ratios(self) -> None:
        self.assertEqual(normalize_corpus.to_zipf_x1000(0, 1000), 0)
        self.assertEqual(normalize_corpus.to_zipf_x1000(1, 10_000_000_000), 0)
        self.assertEqual(normalize_corpus.to_zipf_x1000(1000, 1000), 9000)

    def test_extract_collisions_finds_verified_pairs_shift_flag_and_legacy_divergence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            en_tsv = Path(tmp) / "en.tsv"
            fa_tsv = Path(tmp) / "fa.tsv"
            en_tsv.write_text(
                "of\t7000\nan\t6500\nhi\t6000\ndo\t6200\nid\t5500\nis\t6900\nfad\t3500\nha\t5000\n",
                encoding="utf-8",
            )
            fa_tsv.write_text(
                "خب\t6800\nشد\t6600\nاه\t5200\nیخ\t4200\nهی\t4500\nهس\t4100\nبشی\t5000\nآش\t4000\nپدر\t5500\nئدر\t1000\n",
                encoding="utf-8",
            )
            out_dir = Path(tmp) / "out"
            out_dir.mkdir()
            vectors = Path(__file__).resolve().parent.parent / "data" / "vectors.json"
            extract_collisions.self_verify_vectors(vectors)
            summary = extract_collisions.run(en_tsv, fa_tsv, out_dir)
            std_rows = [
                line.split("\t")
                for line in (out_dir / "collisions_isiri9147.tsv").read_text(encoding="utf-8").splitlines()[1:]
            ]
            pairs = {(r[2], r[4]): r for r in std_rows}
            for en_w, fa_w in [
                ("of", "خب"),
                ("an", "شد"),
                ("hi", "اه"),
                ("do", "یخ"),
                ("id", "هی"),
                ("is", "هس"),
                ("fad", "بشی"),
            ]:
                self.assertIn((en_w, fa_w), pairs)
                self.assertEqual(pairs[(en_w, fa_w)][1], "0")
            # Linear ratio for of (7000) vs خب (6800) = 10^0.2 ≈ 1.585
            ratio = float(pairs[("of", "خب")][6])
            self.assertAlmostEqual(ratio, 10 ** 0.2, places=2)
            # Shift-sensitive collision: Ha -> آش
            self.assertIn(("ha", "آش"), pairs)
            self.assertEqual(pairs[("ha", "آش")][1], "1")
            self.assertIn("standard_total", summary)
            self.assertIn("legacy_total", summary)


if __name__ == "__main__":
    unittest.main()
