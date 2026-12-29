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
