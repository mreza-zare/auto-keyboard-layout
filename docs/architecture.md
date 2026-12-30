# Architecture & Roadmap

- **Status:** `current` (فاز ۰ و هسته‌ی فاز ۱ پیاده‌سازی شده‌اند؛ QA زنده‌ی ۸ اپ فاز ۱ در انتظار، فازهای ۲ و ۳ وضعیت **approved / planned** دارند)
- **Audience:** مهندسان و ایجنت‌های کدنویسی
- **See also:** محصول و قواعد UX در [product.md](product.md) · تصمیمات ماندگار در [decisions.md](decisions.md) · گزینش اجزای اوپن‌سورس در [oss-research.md](oss-research.md)

---

## ۱. وضعیت فعلی مخزن

**فاز ۰ (`core-types`, `layout`, `guards`, `detect`, `akl-cli`, `model/`, `data/`) و هسته‌ی فاز ۱ (`engine`, `platform-win`, `app-tray` / `akl-tray.exe`, مکمل `MIT` اصطلاحات فنی، `bip39_en.txt`، پشتیبانی علائم نگارشی/پرانتز/گیومه، واژه‌های ۲حرفیِ بدون ابهام `;`/`]` و `Auto-Return`) روی `main` پیاده‌سازی و تأیید شده‌اند** (QA زنده‌ی ۸ اپلیکیشن روی ویندوز در جریان است — فازهای ۲ و ۳ `planned` هستند).

- **نتایج اندازه‌گیری‌شده‌ی فاز ۰ و ۱:**
  - واژه‌نامه‌ها (جدا تحت `CC BY-SA 4.0`، بدون `include_bytes!`): `en.fst` **46,693** ورودی · `fa.fst` **37,407** ورودی (`19,703` اصلاح عربی/کثیف، `11,792` ادغام تکراری، `801` حذف نویز) + مکمل‌های جداگانه‌ی `MIT OR Apache-2.0` (`data/en_tech_supplement.tsv` با **142** ورودی و `data/fa_modern_supplement.tsv` با **5,425** ورودی مشتمل بر داده‌ی `MIT` از `Hazm`) + `data/bip39_en.txt` (`MIT`، `2048` کلمه)
  - برخوردهای واقعی `EN × FA`: **`ISIRI 9147`: 370** (`342` بدون Shift، `44` مختص Standard) · **`Legacy`: 330** (`310` بدون Shift، `4` مختص Legacy)
  - ارزیابی آفلاین و تست‌ها (`--release`): **`Golden: 64/64` · `Zero-FP: 101/101` · `User-Regressions: 9/9 fixed (1 planned)` · `Scenarios: 54/54 active (4 planned)` · `Extra-Keys: 0` (`data/user_bug_regressions.json` + `data/typing_scenarios.json` + `crates/engine/tests/user_regressions.rs`) · Rust tests `92 passed, 1 ignored` (تست لایو `0x0429`) · Python tests `5/5`**
  - بنچمارک (`--release` با `thin LTO`، `200,000` تکرار):
    - **`KeyGate::evaluate` (تصمیم lock-free داخل `platform-win`، بدون سربار OS hook dispatch / `try_send` / `CallNextHookEx`):** `avg = 0.069 µs` · `p99 = 0.100 µs` (سقف: `avg` و `p99 ≤ 6.5 µs`)
    - **`akl bench --iters 200000` (`Detector::detect_events` روی ترد کارگر، شامل decode + normalizer + guards + FST + supplements):** `avg = 1.506 µs` · `p50 = 1.300 µs` · `p95 = 2.900 µs` · `p99 = 3.400 µs` (سقف: `avg ≤ 6.5 µs`، `p99 ≤ 20.0 µs`)
  - باینری Release: `target\release\akl-tray.exe` (`1,050,112` بایت ≈ `1.00 MiB`، صفر `include_bytes!`).
  - جزئیات اجرا، نکات بنچمارک و چک‌لیست QA زنده‌ی ۸ اپلیکیشن در [operations.md](operations.md).

---

## ۲. چالش‌های ریشه‌ای فارسی ⇄ انگلیسی

### الف) جفت‌کلمات مبهم واقعی (Verified Real Collisions)
بر اساس نگاشت استاندارد فارسی (بخش حروف میان `Legacy` و `ISIRI 9147` مشترک است به جز `\` و `m` برای `پ`/`ئ`):

| کلیدها | انگلیسی | فارسی | چرا خطرناک است؟ |
| --- | --- | --- | --- |
| `o` `f` | `of` | `خب` | حرف اضافه تاپ-۱۰ انگلیسی و واژه‌ی محاوره‌ای تاپ-۲۰ فارسی |
| `a` `n` | `an` | `شد` | حرف تعریف انگلیسی و یکی از پرتکرارترین افعال فارسی |
| `h` `i` | `hi` | `اه` | سلام رایج انگلیسی و صوت پرکاربرد فارسی |
| `d` `o` | `do` | `یخ` | فعل پایه‌ی انگلیسی و اسم رایج فارسی |
| `i` `d` | `id` | `هی` | شناسه‌ی فنی رایج و صوت/ضمیر محاوره‌ای فارسی |
| `i` `s` | `is` | `هس` | فعل انگلیسی و شکل محاوره‌ای «هست» |
| `h` `a` | `ha` | `اش` | صوت انگلیسی و ضمیر/پسوند فارسی |
| `f` `a` `d` | `fad` | `بشی` | کلمه انگلیسی و فعل پرتکرار فارسی |
| `f` `a` `n` | `fan` | `بشد` | کلمه انگلیسی و فعل فارسی |
| `l` `a` `d` | `lad` | `مشی` | کلمه انگلیسی و اسم/صفت فارسی |

> **فاز ۰:** استخراج خودکار کل برخوردهای `en_50k × fa_50k` روی **هر دو** لی‌آوت `ISIRI 9147` و `Legacy`.

### ب) تله‌ی مرز کلمه و دو لی‌آوت فارسی
- روی کیبورد فارسی، `,`، `;`، `'`، `[` و `]` **حرف** هستند (`و`، `ک`، `گ`، `ج`، `چ` — مثلاً `]x,vd` = `چطوری`). مرز کلمه فقط بر اساس کلیدهای کنترلی/معنایی (`Space`, `Enter`, `Tab`, `Esc`, جهت‌نما، کلیک، فوکوس) تعیین می‌شود ([ADR-008](decisions.md#adr-008-layout-safe-boundaries-dual-persian-layouts--3-class-finglish-model)).
- **`Persian Legacy` (`00000429`, `kbdfa.dll`)** کلید `پ` را روی `\`، `ئ` را روی `m` و **`ZWNJ` را روی `Ctrl+Shift+2`** می‌گذارد (`Shift+Space` روی `Legacy` و `EN` یک فاصله‌ی عادی است!). **`ISIRI 9147` (`00050429`, `kbdfar.dll`)** کلید `پ` را روی `m` و **`ZWNJ` را روی `Shift+B` و `Shift+Space`** می‌گذارد. کیبوردهای ISO (۱۰۲/۱۰۵ کلید) دارای کلید مجزای `VK_OEM_102` هستند. بافر کلید رویداد خام `(KeyCode, scan_code, shift, caps_lock, alt_gr, is_zwnj, timestamp, hkl)` را در حافظه‌ی قفل‌شده (`VirtualLock` در فاز ۱) نگه می‌دارد تا `Shift` روی حروف فارسی (`iPhone`/`API` و `آ`/`ژ`/`ئ`/`ZWNJ`) بدون افت حفظ شود.
- تشخیص لی‌آوت فارسی در ویندوز: بر پایه‌ی `LANGID == 0x0429` (و کاوش `HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layouts` برای لی‌آوت‌های سفارشی MSKLC مثل `a0000429`) + بررسی `GetKeyboardLayoutName` روی ترد خودمان (`HomiKey` `InputLanguages.DetectPersianLayout`) + `os_keymap` overlay.
- **حداقل سیستم‌عامل:** **Windows 10 (1607+) / Windows 11** (به دلیل نیاز به `ToUnicodeEx(..., dwFlags = 0x4, hkl)` با `lpKeyState` سنتزی ۲۵۶بایتی و مدیریت خروجی‌های چندکاراکتری `n > 1` و `-1` dead key).
- تمام دیکشنری‌ها و ورودی‌های فارسی از یک **Persian Normalizer** واحد عبور می‌کنند: `NFC` و ترکیب `ه+\u{0654}→ۀ`، `ی+\u{0654}→ئ`، `ا+\u{0653}→آ` **پیش از** حذف اعراب مصوت (`\u{064B}..=\u{0652}, \u{0656}..=\u{065F}, \u{0670}`)، نگاشت `ي/ى→ی`، `ك→ک`، `ة→ه`، `أ/إ/ٱ→ا`، حذف `tatweel (\u{0640})` و کنترل‌های نامرئی BiDi/ZW (`\u{200B}`, `\u{200E}`, `\u{200F}`, `\u{202A}..=\u{202E}`, `\u{2066}..=\u{2069}`, `\u{FEFF}`) با **حفظ `\u{200C}` درونی** و بریدن `\u{200C}` ابتدا/انتها + fallback جستجوی بدون-ZWNJ در `fa.fst` (برای دیتای زیرنویس `fa_50k.txt`).

---

## ۳. پایپ‌لاین ۶مرحله‌ای (`planned`)

```mermaid
flowchart TD
    K["Raw Keystroke Event\n(vk, scan, shift, hkl, ts)"] --> S0["Stage 0: KeyGate & Hook\n(<= 6.5 us hot path, Enter Guard)"]
    S0 --> S1["Stage 1: Hard Safety & Context Shields\n(UIA IsPassword, H >= 3.5 & len*H >= 44, Code/URL, Terminal, Game)"]
    S1 -->|Blocked| PASS["Pass Through"]
    S1 -->|Safe| S2["Stage 2: Dual-Layout Decoder & FA Normalizer\n(GUITHREADINFO + ToUnicodeEx 0x4 + Shift Flag + ZWNJ)"]
    S2 --> S3["Stage 3: Single-Word Triage\n(FST + Zipf + Collision Check + 3-class CharGRU-LM)"]
    S3 -->|Clear| S5
    S3 -->|Ambiguous / Borderline| S4["Stage 4: Context & Ambiguity Resolver\n(Momentum, Neighbors, Defer Buffer, ContextGRU-LM, EWMA)"]
    S4 --> S5["Stage 5: 3-Tier Action Router"]
    S5 -->|Tier 1| T1["Silent Auto-Fix + OS Switch\n+ 8-word Undo Stack + Auto-Return"]
    S5 -->|Tier 2| T2["Defer (Leave Untouched)\nBack-Correct on Next 1-2 Words"]
    S5 -->|Tier 3| T3["Subtle Caret Popup (Tab/Esc)\n+ Enter Guard Hold"]
```

| مرحله | عملکرد کلیدی | ترد / بودجه تاخیر |
| --- | --- | --- |
| **Stage 0: Hook & KeyGate** | pass-through فوری کلیدهای عادی، برچسب ۳گانه‌ی `dwExtraInfo` (`OWN_KEY` / `REPLAYED_KEY` / نادیده‌گرفتن تزریق خارجی و `VK_PACKET=0xE7`)، فیلتر `scan_code == 541` (`AltGr` fake `LCtrl`) و کلیدهای گیم‌پد (`0x07`, `0x88..8F`, `0xC3..DA`)، تشخیص `foreignBurst` (`≥2` در `≤15ms`)، قفل‌نشده `KeyClaims` با `token_seq` + `TTL=10s` برای `Enter Guard`. | **Hook thread: کل مسیر هم‌زمان ≤ `6.5 µs` (با کنترل `p99`)** |
| **Stage 1: Hard Shields** | **`source_lang`-aware!** (بدون اجرای `camelCase`/`ALL-CAPS` روی `FA→EN` و تعویق آن روی `EN→FA` وقتی کلیدهای Shift کلمه‌ی فارسی معتبر می‌سازند مثل `می‌خوام`/`پروژه`/`قرآن`/`مسئله`!)؛ استثنای `password managers`/RDP/VM/`terminal`/`xterm-helper-textarea`/بازی (`SHQueryUserNotificationState` + `recentExe`)؛ `UIA IsPassword` **fail-closed** با ابطال روی `FocusChanged`/`Tab`/کلیک/`Enter`؛ سپر اسرار (`entropy_threshold_bits = 3.5` به‌همراه `len * H >= 44.0` روی `[u16;128]` + hex/UUID/Base32/prefix/3+ class/`len>24`) + `SeedTracker` (۴ کلمه BIP-39 روی خام + معادل)؛ URL/email/path/`0x`/version/domain؛ محافظت پس از سوییچ دستی (`SHORTCUT_SWITCH_WINDOW=700ms`). | **Hook/Fast path (بدون تخصیص heap، زیر `1.5 µs`)** |
| **Stage 2: Decoder & Normalizer** | تبدیل `(text_en, text_fa)` روی `EN ⇄ آخرین HKL فعال فارسی` با `GUITHREADINFO.hwndFocus` + `ToUnicodeEx(..., 0x4, hkl)` (کش‌شده به ازای `HKL`)، `KeyCode`/`caps_lock`/`alt_gr`/`is_zwnj`، حفظ پرچم `Shift`، `ZeroizeOnDrop` روی `DecodedPair` و `lookup_fa_normalized` بدون تکرار نرمال‌سازی. | **Hook/Fast path (`< 2.5 µs` در کش گرم)** |
| **Stage 3: Single-Word Triage** | جستجوی `FST`/`trie` ذخیره‌کننده‌ی `(count, max_freq)` روی نود + `Zipf×1000` + تشخیص دقیق برخورد + در فاز ۲ **`CharGRU-LM` سه‌کلاسه (`EN`/`FA`/`Finglish` pass-through)** + fallback بدون-ZWNJ در `fa.fst`. | **Worker thread: `< 200 µs`** |
| **Stage 4: Context & Ambiguity** | مومنتوم عددصحیح `i16` (`[-50, +50]`) + `lookback`/`Sandwich`/`DualRatio` + `name_reading` (`[u8;48]`) + بافر معلق (۲ کلمه / ۲۴ کاراکتر) + **`ContextGRU-LM`** (`GruScratch`, `prefix_cache`, `score_candidate_deconfounded`) + **`layout_back` متقارن** (بدون `is_lowercase()`) + `EWMA` نامتقارن `base+delta`. | **Worker thread: `< 1 ms` (کل Stage 3+4 `< 1 ms`)** |
| **Stage 5: Action Router & Injector** | مسیر سریع `EM_SETSEL`/`EM_REPLACESEL` در Edit/RichEdit · `SendInput` با `VK_MENU_MASK=0xE8`، `KEYEVENTF_EXTENDEDKEY` روی right/Win mods و arrows، `dropCompletion` (`VK_DELETE`)، `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`، **پروفایل اختصاصی Win11 Notepad (`RichEditD2DPT`: `DELETE_GAP=40ms` + real-key pacing)**، شکافتن تکرار `rr→r` در Chromium، `prepare_layout_for` (Word)، **بدون RTL `Shift+Left`** · در انتخاب دستی: `ClipboardSnapshot` (`MarkPrivate`، `IsEditorLineCopy`، `GetClipboardSequenceNumber`، fail-closed rich-format، `QS_SENDMESSAGE`+`TIMER_LATE_CLIP`) · `request_hkl` به `hwndFocus` + `foreground` + `GA_ROOT` با `note_unconfirmed_switch`. | **Async worker (خارج از Hook)** |

---

## ۴. ساختار پیشنهادی مخزن (`planned`, Rust Workspace)

*(کل باینری چندمگابایتی، Pure Rust بدون `ONNX Runtime` DLL، RAM idle `< 30 MB`؛ **دیکشنری‌ها و آرتیفکت‌های `CC BY-SA 4.0` هرگز با `include_bytes!` داخل باینری `MIT OR Apache-2.0` تعبیه نمی‌شوند** و به‌صورت فایل‌های دیتای جداگانه در پکیج آفلاین همراه با attribution کامل قرار می‌گیرند.)*

```text
auto-keyboard-layout/
├── Cargo.toml
├── LICENSE-MIT / LICENSE-APACHE
├── THIRD_PARTY_NOTICES.md   # attribution اجزای MIT/Apache-2.0
├── data/                    # LICENSE-DATA.md (CC BY-SA 4.0)، lexicons، collisions، vectors/golden/zero_fp
├── model/                   # اسکریپت‌های Python: نرمال‌سازی، استخراج برخورد، آموزش محلی مدل‌ها
├── crates/
│   ├── core-types/          # KeyEvent, Token, Lang, Decision, ActionTier, ShieldReason, AppConfig
│   ├── layout/              # Dual Persian keymaps (ISIRI 9147 & Legacy), Shift/ZWNJ, FA Normalizer, Win32 HKL (فاز ۱)
│   ├── guards/              # Entropy Shield, seed phrase, token shields, Zeroize, plaintext ExceptionStore
│   ├── detect/              # FST+Zipf, collision hard-skip, CharGRU-LM & ContextGRU-LM (فاز ۲)
│   ├── engine/              # 3-Tier Router, Auto-Return, 8-word LIFO Undo, EWMA (فاز ۳)
│   ├── platform-win/        # WH_KEYBOARD_LL (hook-timing), KeyGate/Enter Guard, UIA flag, SendInput, ClipboardSnapshot
│   ├── app-tray/            # System tray, caret Tab popup, IPC
│   ├── settings-ui/         # Crash-isolated settings process (Win11 style, FA RTL Vazirmatn)
│   └── akl-cli/             # Offline sandbox: build-fst, test, eval, collisions, bench
└── benches/                 # policy_latency (<= 6.5 us), false_positive_audit, ambiguity_eval
```

---

## ۵. مرزهای اعتماد، خطا، لایسنس و نبود `database.md`

- **مرزهای اعتماد و حریم خصوصی:** صفر تماس شبکه در کدهای Rust، صفر لاگ خام کلید روی دیسک (حتی در خطاهای داخلی!)، `Zeroize`/`ZeroizeOnDrop` روی `DecodedPair` و بافرهای حساس + `VirtualLock` روی `WordBuffer`، کش ناهم‌زمان عنوان پنجره فقط در RAM با `SetWinEventHook` و حذف unread badge `(N) ` (هرگز `GetWindowTextW` در hook)، وتوی سخت اسرار در `ExceptionStore` و نوشتن اتمی (temp+rename) + مالکیت IPC در فاز ۳ (`app-tray`) ([ADR-004](decisions.md#adr-004-non-blocking-hook--65-µs--flag-only-uia-ispassword-check), [ADR-005](decisions.md#adr-005-plaintext-user-editable-exception-store-with-secret-veto), [ADR-006](decisions.md#adr-006-in-ram-window-title-check-for-web-chats), [ADR-009](decisions.md#adr-009-pre-implementation-audit--11-repo-dissection-hardening)).
- **مرزهای لایسنس:** کد `MIT OR Apache-2.0`؛ دیتای `FrequencyWords` به‌صورت فایل مجزا تحت `CC BY-SA 4.0` با ذکر کامل OpenSubtitles و شرح تغییرات (§3(a))؛ پیش از آموزش وزن‌های فاز ۲ روی دیتای `CC BY-SA` ممیزی لایسنس اجباری انجام می‌شود؛ ریپوهای `GPL-3.0` فقط clean-room ([ADR-002](decisions.md#adr-002-strict-clean-room-for-gpl-30-and-separate-data-licensing), [ADR-009](decisions.md#adr-009-pre-implementation-audit--11-repo-dissection-hardening)).
- **رفتار در خطا:**
  - پنجره‌ی Elevated/UIPI → بدون اجبار به Admin، اطلاع شفاف در UI.
  - کندی/بی‌جوابی `UIA` → fallback به لیست `exe` + `Entropy Shield` + `seed phrase`.
  - نبود لی‌آوت فارسی در سیستم → خوابیدن بی‌صدا با راهنمای کوتاه در tray.
  - پرش BiDi در اپ‌های Electron/Telegram → fallback از طریق پروفایل quirk اپ به اصلاح روی مرز Space یا `Tab`.
  - هرگونه خطا یا حرکت مکان‌نما/کلیک/فوکوس → پاک‌سازی فوری (`Zeroize`) بافر Undo و لغو اصلاح پس‌رو.
- **ریسک‌ها و راهکارها:** هشدار SmartScreen روی hookهای بدون امضا (بیلدهای قطعی GitHub Actions با SHA-256، امضای کد یا Store در فاز ۳) · کیفیت پایین دیتای فارسی غیرمحاوره‌ای (ترکیب کورپوس رسمی و گفتاری و پاکسازی سختگیرانه) · حذف hook توسط ویندوز در صورت کندی (بنچمارک CI `≤ 6.5 µs` بدون I/O در callback).
- **علت نبود `docs/database.md`:** پروژه هیچ دیتابیس، schema یا migrationای مدیریت نمی‌کند؛ وضعیت ماندگار صرفاً فایل‌های محلی استثنا/تنظیمات و آرتیفکت‌های دیکشنری/مدل است.

---

## ۶. نقشه راه فازبندی‌شده و معیارهای عبور (`planned`)

| فاز | دامنه | معیار عبور (Exit Criteria) |
| --- | --- | --- |
| **فاز ۰ — زیرساخت و سندباکس آفلاین** *(برنامه‌ی دقیق آماده)* | workspace و لایسنس‌ها، `core-types`/`layout`/`guards`/`detect`/`akl-cli`، ممیزی لایسنس دیتا (`CC BY-SA 4.0`)، جدول کامل برخوردهای دو لی‌آوت، `vectors.json` / `golden_cases.json` / `zero_fp_corpus.json`. | صفر FP روی `zero_fp_corpus`، ۱۰۰٪ عبور بردارهای دو لی‌آوت، میانگین تاخیر `≤ 6.5 µs`، گزارش آماری برخوردها. |
| **فاز ۱ — هسته‌ی امن ویندوز (۷★)** *(هسته تکمیل‌شده؛ QA زنده‌ی ۸ اپ در انتظار)* | `platform-win` + `app-tray` (`akl-tray.exe`) + `UIA IsPassword` fail-closed + `pwhint` + `EM_REPLACESEL`/`SendInput` (با پروفایل Notepad و چک `SendInput`) + `ClipboardSnapshot` ایمن و میانبر دستی + Undo پشته‌ای ۸ کلمه + پاپ‌آپ ساده `Tab` (الگوی `CaretProbe`) + مکمل کم‌حجم `MIT` اصطلاحات/اختصارات فنی (`api`, `github`, `sdk`, `cfg`, `svg`) جدا از دیتای `CC BY-SA 4.0`؛ مرز فقط فاصله/کنترلی؛ **برخوردهای دقیق و کلمات ۲حرفی فعلاً `hard-skip` / `OfferTab`**. | `KeyGate::evaluate` `avg = 0.070 µs` / `p99 = 0.100 µs`، `akl bench` `avg = 1.702 µs` / `p99 = 3.100 µs`، `Golden 56/56`، `Zero-FP 93/93`، `akl-tray.exe` ساخته شد؛ تست دستی ۸ اپ در [operations.md](operations.md). |
| **فاز ۲ — ابهام و کانتکست (۱۰★)** | `CharGRU-LM` سه‌کلاسه (`EN/FA/Finglish`) + `ContextGRU-LM` خالص Rust (`GruScratch`، `score_candidate_deconfounded`)، `trie` پیشوندی با `(count, max_freq)` روی نود، اصلاح پس‌رو (۲ کلمه / ۲۴ کاراکتر)، `re-eval origin`، `Enter Guard` دسکتاپ/وب با `SetWinEventHook` + `token_seq`، `layout_back` متقارن، شکستن زیرتوکن‌های `. - @ #` (`API-کلید`، `NumberFix`) و تشخیص میان‌کلمه. | استنتاج worker `< 1 ms`، جهش محسوس recall روی برخوردها با حفظ FP نزدیک به `0%` روی `zero_fp_corpus`، ممیزی لایسنس دیتای آموزش. |
| **فاز ۳ — تطبیقی و آماده انتشار (۱۱★)** | کالیبراسیون خاموش `EWMA`، یادگیری خودکار «پاک‌کردن و دوباره‌زدن»، `settings-ui` ایزوله (Windows 11 RTL `Vazirmatn` + CRUD لیست استثناها + aim picker + فیلد تست)، غلط‌گیر تک‌حرفی اختیاری، بسته‌بندی و انتشار SHA-256 / WinGet / Scoop (+ امکان PR به پروژه‌های `MIT/Apache-2.0`). | بیلدهای قابل‌تکرار، تست end-to-end UX، مستندات `operations.md`. |

*(موارد سپرده‌شده به زمان اجرا: نام نهایی crates و باینری، فرمت دقیق فایل‌های دودویی مدل/config، انتخاب ابزارک `settings-ui` در شروع فاز ۳، هایپرپارامترهای دقیق مدل‌ها در فاز ۲.)*
