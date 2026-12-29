# Architecture & Roadmap

- **Status:** `current` (هنوز هیچ crate یا کدی ساخته نشده؛ معماری و فازهای زیر وضعیت **approved / planned** دارند)
- **Audience:** مهندسان و ایجنت‌های کدنویسی
- **See also:** محصول و قواعد UX در [product.md](product.md) · تصمیمات ماندگار در [decisions.md](decisions.md) · گزینش اجزای اوپن‌سورس در [oss-research.md](oss-research.md)

---

## ۱. وضعیت فعلی مخزن

مخزن در مرحله‌ی پیش از پیاده‌سازی است و فقط مستندات دارد (`AGENTS.md`, `README.md`, `docs/`). پیاده‌سازی از [برنامه‌ی فاز ۰](superpowers/plans/2026-12-29-phase-0-groundwork-and-offline-sandbox.md) آغاز می‌شود.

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
- **`Persian Legacy` (`00000429`)** کلید `پ` را روی `\` و `ئ` را روی `m` می‌گذارد؛ **`ISIRI 9147` (`00050429`)** کلید `پ` را روی `m` و `ZWNJ` را روی `Shift+B` می‌گذارد. بافر کلید رویداد خام فیزیکی `(vk, scan_code, shift, ctrl_alt, timestamp, hkl)` را نگه می‌دارد تا `Shift` روی حروف فارسی (برای `iPhone`/`API`) و `ZWNJ` (`Shift+Space` بدون شکستن کلمه) دقیق حفظ شوند.
- تمام دیکشنری‌ها و ورودی‌های فارسی از یک **Persian Normalizer** واحد عبور می‌کنند (`ي/ى→ی`، `ك→ک`، `ة→ه`، `أ/إ/ٱ→ا`، حذف tatweel و اعراب، تنظیم فاصله‌های اطراف `ZWNJ`).

---

## ۳. پایپ‌لاین ۶مرحله‌ای (`planned`)

```mermaid
flowchart TD
    K["Raw Keystroke Event\n(vk, scan, shift, hkl, ts)"] --> S0["Stage 0: KeyGate & Hook\n(<= 6.5 us hot path, Enter Guard)"]
    S0 --> S1["Stage 1: Hard Safety & Context Shields\n(UIA IsPassword, Entropy >= 3.8, Code/URL, Terminal, Game)"]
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

| مرحله | عملکرد کلیدی | بودجه تاخیر |
| --- | --- | --- |
| **Stage 0: Hook & KeyGate** | pass-through فوری کلیدهای عادی، نادیده‌گرفتن تزریق‌های خودمان (`dwExtraInfo` + `LLKHF_INJECTED`)، صف کوتاه `KeyGate` حین `SendInput`، `Enter Guard` از روی حکم پیش‌محاسبه‌شده. | تصمیم ≤ `6.5 µs` |
| **Stage 1: Hard Shields** | استثنای `password manager`/`terminal`/`game`، بررسی کش‌شده‌ی `UIA IsPassword` فقط روی عنصر فوکوس‌شده (بدون خواندن متن)، `Entropy ≥ 3.8 bits/char`، `seed phrase`، URL/ایمیل/مسیر، `camelCase`/`snake_case`/ALL-CAPS، محافظت پس از سوییچ دستی. | < `2 µs` |
| **Stage 2: Decoder & Normalizer** | تبدیل `(text_en, text_fa)` روی `EN ⇄ آخرین HKL فعال فارسی` با `GUITHREADINFO` + `ToUnicodeEx(..., 0x4, hkl)` (کش‌شده به ازای `HKL`)، پرچم `Shift`، `ZWNJ` و `normalize_fa`. | < `5 µs` |
| **Stage 3: Single-Word Triage** | جستجوی `FST` + `Zipf` + تشخیص دقیق برخورد + در فاز ۲ مدل خالص Rust **`CharGRU-LM` سه‌کلاسه (`EN`/`FA`/`Finglish` pass-through)** روی worker. | < `200 µs` (worker) |
| **Stage 4: Context & Ambiguity** | مومنتوم جمله + قواعد همسایگی + نسبت فرکانس در نبود کانتکست + بافر معلق (۲ کلمه / ۲۴ کاراکتر) + **`ContextGRU-LM`** (با داده‌ی EN + FA + کد-سوییچینگ + Finglish) + کالیبراسیون **`EWMA`**. | < `1 ms` (worker) |
| **Stage 5: Action Router** | اجرای Tier 1/2/3 با `SendInput` (سریع) یا `ClipboardSnapshot` ایمن (انتخاب‌های طولانی) و تغییر لی‌آوت روی ترد دارای فوکوس (`WM_INPUTLANGCHANGEREQUEST` با fallback). | — |

---

## ۴. ساختار پیشنهادی مخزن (`planned`, Rust Workspace)

*(کل باینری چندمگابایتی، Pure Rust بدون `ONNX Runtime` DLL، RAM idle `< 30 MB`، مدل‌های پایه آفلاین و توکار.)*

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

- **مرزهای اعتماد و حریم خصوصی:** صفر تماس شبکه در کدهای Rust، صفر لاگ خام کلید روی دیسک، `Zeroize` روی بافرهای حساس، بررسی عنوان پنجره فقط در RAM ([ADR-004](decisions.md#adr-004-non-blocking-hook--65-µs--flag-only-uia-ispassword-check), [ADR-005](decisions.md#adr-005-plaintext-user-editable-exception-store-with-secret-veto), [ADR-006](decisions.md#adr-006-in-ram-window-title-check-for-web-chats)).
- **مرزهای لایسنس:** کد `MIT OR Apache-2.0`؛ دیتای `FrequencyWords` جدا تحت `CC BY-SA 4.0`؛ ریپوهای `GPL-3.0` فقط clean-room ([ADR-002](decisions.md#adr-002-strict-clean-room-for-gpl-30-and-separate-data-licensing)).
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
| **فاز ۱ — هسته‌ی امن ویندوز (۷★)** | `platform-win` + `app-tray` مینیمال + `UIA IsPassword` + `SendInput` + `ClipboardSnapshot` و میانبر دستی تبدیل متن + Undo پشته‌ای ۸ کلمه + پاپ‌آپ ساده `Tab`؛ مرز کلمه فقط فاصله/کنترلی؛ برخوردهای دقیق فعلاً `hard-skip`. | تاخیر تصمیم `≤ 6.5 µs`، تست واقعی بی‌نقص در Notepad، Chrome/Edge، Telegram Desktop، WhatsApp، Word، Obsidian، VS Code و Windows Terminal. |
| **فاز ۲ — ابهام و کانتکست (۱۰★)** | `CharGRU-LM` سه‌کلاسه (`EN/FA/Finglish`) + `ContextGRU-LM` خالص Rust، اصلاح پس‌رو (۲ کلمه / ۲۴ کاراکتر)، `Enter Guard` دسکتاپ/وب، `Auto-Return`، شکستن زیرتوکن‌های `. - @ #` (`API-کلید`، `sghl.`) و تشخیص میان‌کلمه. | استنتاج `< 1 ms`، جهش محسوس recall روی برخوردها با حفظ FP نزدیک به `0%` روی `zero_fp_corpus`. |
| **فاز ۳ — تطبیقی و آماده انتشار (۱۱★)** | کالیبراسیون خاموش `EWMA`، یادگیری خودکار «پاک‌کردن و دوباره‌زدن»، `settings-ui` ایزوله (Windows 11 RTL `Vazirmatn` + CRUD لیست استثناها + aim picker + فیلد تست)، غلط‌گیر تک‌حرفی اختیاری، بسته‌بندی و انتشار SHA-256 / WinGet / Scoop (+ امکان PR به پروژه‌های `MIT/Apache-2.0`). | بیلدهای قابل‌تکرار، تست end-to-end UX، مستندات `operations.md`. |

*(موارد سپرده‌شده به زمان اجرا: نام نهایی crates و باینری، فرمت دقیق فایل‌های دودویی مدل/config، انتخاب ابزارک `settings-ui` در شروع فاز ۳، هایپرپارامترهای دقیق مدل‌ها در فاز ۲.)*
