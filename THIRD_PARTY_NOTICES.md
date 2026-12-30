# Third-Party Notices

The source code of `auto-keyboard-layout` is dual-licensed under `MIT OR Apache-2.0`.

---

## 1. HomiKey (MIT) — Dual Persian Layout Tables & Parity Vectors

`data/vectors.json` and the `PersianStandard` (`ISIRI 9147`) / `PersianLegacy` 47-key mappings in `crates/layout` are adapted from [amir2139/HomiKey](https://github.com/amir2139/HomiKey):

```text
MIT License

Copyright (c) 2026 Amir Homayoun

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

---

## 2. Other Permissive Design References (`MIT` / `Apache-2.0`)

Architectural patterns and design inspiration (reimplemented cleanly in Rust without copying external GPL code):

- **RightType** (`k-affan-th/RightType`, `MIT OR Apache-2.0`) — hook latency discipline (`≤ 6.5 µs`), stack-only Shannon entropy shield, BIP-39 `SeedTracker` concept, `Zeroize` discipline, `pwhint`, `CapsKey`, Windows injection hardening.
- **retype** (`uriva/retype`, `MIT`) — `RTWF`/`zipf_x1000` scale concept, `HookState` 3-way `dwExtraInfo`, `CharGRU-LM`/`ContextGRU-LM` design.
- **PolterType** (`Just-Code-NET/PolterType`, `MIT`) — `KeyClaims`, `Enter Guard`, `WordBuffer` flag separation, `os_keymap` overlay concept, isolated settings process.
- **LayoutFixer** (`sina-developer/LayoutFixer`, `MIT`) — `GUITHREADINFO.hwndFocus` + `ToUnicodeEx(..., 0x4)` pattern, acrylic `Tab` popup concept.
- **KeyboardSwitcher** (`kertser/KeyboardSwitcher`, `MIT`) — CSR-DAWG triage & asymmetric `base+delta` EWMA calibration math.
- **KeyFlip** (`diamondrubinny/keyflip`, `Apache-2.0`) — `_shiftLetters` & `DualRatio` / `Sandwich` scoring concepts.

---

## 3. Clean-Room References (`GPL-3.0`)

High-level ideas only; **zero code, constants, weights, or heuristic tables copied**:
- `olegius88/keyswitch` (`GPL-3.0`)
- `DmitryN71/FluentSwitcher` (`GPL-3.0`)
- `Aegel5/SimpleSwitcher` (`GPL-3.0`)
- `klbk/aura-switcher-app` (`GPL-3.0`)

---

## 4. External Data (`CC BY-SA 4.0`, NOT under `MIT OR Apache-2.0`)

Derived word-frequency TSV/FST artifacts and collision tables in `data/` originate from **FrequencyWords** by Hermit Dave (https://github.com/hermitdave/FrequencyWords), derived from **OpenSubtitles** (http://www.opensubtitles.org/), licensed under **CC BY-SA 4.0**. See [data/LICENSE-DATA.md](data/LICENSE-DATA.md) for full §3(a) attribution, modification notes, and the strict separation rule (never embedded via `include_bytes!`).

---

## 5. BIP-0039 English Wordlist (`MIT`, `data/bip39_en.txt`)

`data/bip39_en.txt` is the verbatim 2048-word English wordlist from [`bitcoin/bips`](https://github.com/bitcoin/bips/blob/master/bip-0039/english.txt) (`bip-0039/english.txt`), licensed under the **MIT License**:

- Upstream repository: https://github.com/bitcoin/bips
- File: `bip-0039/english.txt` (2048 lines)
- Verified SHA-256: `2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda`
- Purpose: loaded by `crates/guards` (`SeedTracker`) to detect 4-word BIP-0039 runs using a stack-only zeroized `[u8; 8]` lookup buffer with zero user words retained.

---

## 6. Hazm (`MIT`, `data/fa_modern_supplement.tsv`)

Written and colloquial Persian vocabulary entries in `data/fa_modern_supplement.tsv` are filtered and adapted from [roshan-research/hazm](https://github.com/roshan-research/hazm) (`hazm/data/words.dat` and `hazm/data/iwords.dat`), licensed under the **MIT License**:

```text
The MIT License (MIT)

Copyright (c) 2013 Alireza Nourian

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```
