# Architecture & Product Decisions (ADR)

- **Status:** `current`
- **Audience:** مهندسان و ایجنت‌های کدنویسی
- **Rule:** تصمیمات ماندگار را اینجا با دلیل و پیامد ثبت کن. اگر تصمیمی عوض شد، رکورد قبلی را حذف نکن؛ یک ADR جدید اضافه کن و قبلی را `superseded` علامت بزن.

---

## ADR-001: Rust workspace with `MIT OR Apache-2.0` code license
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** مالک پروژه اولویت مطلق را روی روان‌ترین، سریع‌ترین، دقیق‌ترین، کم‌اشتباه‌ترین و `frictionless`-ترین تجربه گذاشت و بر پایه‌ی تجزیه‌ی اجزا ([oss-research.md](oss-research.md)) بهترین اجزای آماده (`RightType`, `retype`, `PolterType`) همگی Rust با لایسنس `MIT`/`Apache-2.0` هستند.
- **Decision:** هسته در **Rust** (باینری سبک، بدون GC، `Zeroize` بومی، استنتاج Pure Rust بدون DLL سنگین `ONNX Runtime`) و لایسنس کد **`MIT OR Apache-2.0`**.
- **Consequences:** حداکثر سرعت و کنترل روی `WH_KEYBOARD_LL`؛ امکان بازگرداندن بهبودها (PR) به پروژه‌های `MIT/Apache-2.0`؛ پورت منطق کوتاه فارسی از `HomiKey` و `LayoutFixer` (`MIT`) به Rust.

## ADR-002: Strict clean-room for `GPL-3.0` and separate data licensing
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** چند مرجع قوی (`KeySwitch`, `FluentSwitcher`, `SimpleSwitcher`, `AURA Switcher`) تحت `GPL-3.0` هستند، و لیست‌های `en_50k.txt`/`fa_50k.txt` در `LayoutFixer` از `FrequencyWords` (OpenSubtitles) تحت **`CC BY-SA 4.0`** آمده‌اند.
- **Decision:** استفاده از ریپوهای `GPL-3.0` اکیداً به‌صورت **clean-room** (فقط ایده‌ها و رفتار عمومی، بدون کپی کد یا جدول/ثابت‌ها). جداسازی فایل‌های دیتای مبتنی بر `FrequencyWords` تحت **`CC BY-SA 4.0`** در `data/LICENSE-DATA.md` و ثبت attributionها در `THIRD_PARTY_NOTICES.md`.
- **Consequences:** کد اصلی پاک و سازگار با `MIT OR Apache-2.0` می‌ماند؛ نیاز به ممیزی لایسنس هر کورپوس جدید در فاز ۰ و فاز ۲.

## ADR-003: Three-tier confidence UX & `Enter Guard`
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** برخوردهای واقعی میان فارسی و انگلیسی (`of`/`خب`، `an`/`شد`، `hi`/`اه`) با اصلاح خشن باعث False Positive آزاردهنده می‌شوند؛ از طرفی درخواست مداوم تأیید هم اصطکاک ایجاد می‌کند.
- **Decision:** مسیر سه‌سطحی: (۱) اطمینان بالا ← اصلاح خودکار و بی‌صدا + Undo پشته‌ای `LIFO`، (۲) مبهم ← تعلیق و اصلاح پس‌رو (حداکثر ۲ کلمه / ۲۴ کاراکتر)، (۳) همچنان مرزی ← پیشنهاد ظریف با `Tab` (TTL کوتاه، خاموش در اپ‌های Tab-محور) + `Enter Guard` که هرگز `Enter` را کورکورانه replay نمی‌کند.
- **Consequences:** توازن بهینه میان سرعت `frictionless` و صفر خطای مخرب.

## ADR-004: Non-blocking hook (`≤ 6.5 µs`) & flag-only `UIA IsPassword` check
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** تأخیر داخل `WH_KEYBOARD_LL` باعث لگ تایپ یا حذف hook توسط ویندوز می‌شود؛ و تنها بررسی لیست `exe` پسوردهای کوتاه در مرورگرها را از دست می‌دهد.
- **Decision:** کلیدهای عادی فوری pass-through (`≤ 6.5 µs`)؛ مدل‌های عصبی در worker thread؛ برچسب `dwExtraInfo` + `LLKHF_INJECTED` روی تزریق‌ها؛ `Enter Guard` مبتنی بر حکم پیش‌محاسبه‌شده؛ بررسی پرچم `UIA IsPassword` فقط روی عنصر فوکوس‌شده در STA worker کش‌شده **بدون خواندن متن فیلد**.
- **Consequences:** ایمنی واقعی پسورد در مرورگرها بدون هیچ لاگ یا کندی تایپ.

## ADR-005: Plaintext user-editable exception store with secret veto
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** مالک پروژه نیاز دارد کاربر بتواند لیست کلمات استثنا (یادگرفته‌شده یا دستی) را ببیند و **افزودن / ویرایش / حذف** کند.
- **Decision:** ذخیره‌ی محلی لیست استثناها به‌صورت متن ساده، **مشروط به وتوی سخت اسرار**: هیچ توکن تایپ‌شده در فیلد پسورد، password manager، seed phrase یا با `Entropy ≥ 3.8 bits/char` هرگز به‌صورت خودکار وارد این فایل نمی‌شود.
- **Consequences:** کنترل و شفافیت کامل کاربر همراه با حفظ امنیت رمزها و توکن‌ها؛ در UI توضیح حریم خصوصی واضح نمایش داده می‌شود.

## ADR-006: In-RAM window-title check for web chats
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** بررسی فقط نام `chrome.exe`/`msedge.exe` نمی‌تواند `Telegram Web` یا `WhatsApp Web` را از سرچ گوگل و فرم‌ها جدا کند.
- **Decision:** خواندن عنوان پنجره‌ی فعال **فقط لحظه‌ای در RAM** (بدون هیچ ذخیره یا ارسال) برای فعال‌سازی هدفمند `Enter Guard` در چت‌های تحت وب.
- **Consequences:** پوشش دقیق چت‌های وب بدون مزاحمت برای سایر تب‌های مرورگر.

## ADR-007: Keep ASCII digits untouched & dual manual hotkeys
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** تبدیل خودسرانه‌ی `123` به `۱۲۳` کدها، پورت‌ها و شماره‌ها را خراب می‌کند، و بسیاری از لپ‌تاپ‌های جدید کلید `Pause` ندارند.
- **Decision:** `convert_digits: false` به‌صورت پیش‌فرض؛ میانبرهای پیش‌فرض: `Shift + Backspace` (Undo پشته‌ای ۸کلمه‌ای)، `Ctrl + Shift + Space` **و** `Pause` (تبدیل دستی)، `Ctrl + Alt + P` (مکث سریع) — همگی قابل تغییر در تنظیمات.
- **Consequences:** کمترین خطا روی داده‌های عددی/فنی و دسترسی آسان روی همه‌ی لپ‌تاپ‌ها.

## ADR-008: Layout-safe boundaries, dual Persian layouts & 3-class `Finglish` model
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** روی کیبورد فارسی کلیدهای `, ; ' [ ]` حرف هستند (`]x,vd` = `چطوری`)؛ `Persian Legacy` کلید `پ` را روی `\` و `ئ` را روی `m` می‌گذارد (متفاوت با `ISIRI 9147`)؛ و فینگلیش عمدی (`salam`) نباید مومنتوم جمله را خراب کند.
- **Decision:** هرگز روی ASCII `, ; ' [ ]` یا `Shift+Space` (`ZWNJ`) توکن را نمی‌شکنیم؛ `EN ⇄ آخرین HKL فعال فارسی` با پشتیبانی دقیق از هر دو لی‌آوت؛ در فاز ۲ کلاس سوم **`Finglish` (pass-through)** در مدل‌ها اضافه می‌شود؛ نرمال‌سازی `ي/ك/ة/أ/إ` در دیکشنری و ورودی الزامی است.
- **Consequences:** رفع ریشه‌ای باگ‌های رایج سوئیچرهای خارجی هنگام کار با زبان فارسی.

## ADR-009: Pre-implementation audit & 11-repo dissection hardening
- **Date:** 2026-12-29 · **Status:** `accepted` *(refines ADR-002, ADR-004, ADR-005, ADR-006, ADR-008)*
- **Context:** Adversarial audit and line-by-line dissection of all 11 OSS repos ([oss-research.md](oss-research.md)) uncovered critical bugs that would break Persian, security, licensing, or Windows hooks if unfixed.
- **Decision:**
  1. **License boundary (refines ADR-002):** Never `include_bytes!` `CC BY-SA 4.0` artifacts (`en.fst`, `fa.fst`, `FrequencyWords`-trained weights) inside `MIT OR Apache-2.0` binaries; ship them as separate external files with full §3(a) attribution (incl. OpenSubtitles + modification notice) and audit Phase 2 training corpora before bundling weights.
  2. **Persian key model & boundaries (refines ADR-008):** Represent keys with a `KeyCode` enum (`Char`, `Oem102`, non-char nav/control keys) + `caps_lock` + `alt_gr` + `is_zwnj`. `Shift+Space` is `ZWNJ` **only** on `Fa + Standard (ISIRI 9147)`; **`Ctrl+Shift+2`** is `ZWNJ` on `Fa + Legacy (00000429)`; `Shift+Space` on `En`/`Legacy` remains a normal boundary. `normalize_fa` runs NFC and composes `هٔ`/`یٔ`/`آ` *before* stripping vowel diacritics, preserves internal `ZWNJ`, and uses a ZWNJ-stripped lookup fallback for subtitle-derived lexicons.
  3. **`source_lang`-aware shields & secret veto (refines ADR-005):** Skip EN `camelCase`/`ALL-CAPS` shields when `source_lang == Fa` (so `iPhone`/`API` recover) and defer them on `source_lang == En` when the Shift-layer sequence forms a valid FA word (`می‌خوام`, `پروژه`, `رژیم`, `قرآن`, `مسئله`). Secret veto combines `len * H` (stack-only `[u16; 128]`), format/class checks (`hex ≥ 16`, `Base32 ≥ 16`, `UUID`, token prefixes, 3+ char classes `len ≥ 8`, `len > 24`), and **strictly refuses to auto-persist** any guarded/mixed-case/non-single-script/terminal token. Delay auto-persistence past BIP-39 `SeedTracker` (4-word run across raw + mapped keys).
  4. **Hook, UIA, title cache & Undo safety (refines ADR-004, ADR-006):** Minimum OS **Windows 10 1607+** (`ToUnicodeEx(..., 0x4)`). Separate hook-thread budget (`≤ 6.5 µs` incl. `p99`) from worker budget (`< 1 ms`). Invalidate `UIA IsPassword` on `FocusChanged`/`Tab`/click/`Enter` and **fail closed** while pending. Cache window titles asynchronously via `SetWinEventHook` (unread-badge stripped, never `GetWindowTextW` in hook), attach `token_seq` to `Enter Guard` verdicts, and skip standalone collision greetings (`hi`, `is`, `do`, `id`) without prior FA context. Clear Undo & `back-correction` on **plain `Backspace` and `Enter`** too.
  5. **No silent 2-char `AutoFix` in Phase 0/1:** High-Zipf 2-letter FA words collide with CLI/dev tokens (`fn`, `ls`, `ln`, `ps`, `md`, `fd`, `mv`, `cv`, `ng`, `ld`, `fi`); route them to `OfferTab`/`DeferAmbiguous` until context models arrive.
- **Consequences:** Eliminates catastrophic correctness, privacy, latency, and ShareAlike issues before writing Phase 0 code; slightly widens Phase 0 `core-types`/`layout`/`guards` interfaces to prevent Phase 0→1 rework.
