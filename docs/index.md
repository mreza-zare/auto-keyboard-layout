# Documentation Index

مخاطب: مالک پروژه، مشارکت‌کنندگان و ایجنت‌های کدنویسی. قبل از هر کار، فقط اسناد مرتبط با تسک را از اینجا پیدا کن و بخوان.

**راهنمای وضعیت:** `current` (واقعیت همین لحظه) · `reference` (مرجع تحقیق) · `planned` (برنامه‌ی تصویب‌شده ولی پیاده‌سازی‌نشده)

*(هر سند دقیقاً یک مسئولیت مشخص دارد تا هیچ همپوشانی یا پیچیدگی اضافه‌ای ایجاد نشود. فاز ۰ و هسته‌ی فاز ۱ پیاده‌سازی شده‌اند؛ QA زنده‌ی ۸ اپلیکیشن فاز ۱ در انتظار اجرای دستی است و فازهای ۲ و ۳ هنوز `planned` هستند.)*

| سند | وضعیت | چه زمانی بخوانیم | مسئولیت واحد |
| --- | :---: | --- | --- |
| [README.md](../README.md) | `current` | اولین نگاه | معرفی کوتاه، وضعیت فعلی، نصب پرتابل و لینک به همین نقشه |
| [CHANGELOG.md](../CHANGELOG.md) | `current` | بررسی انتشارها و تغییرات | تاریخچه‌ی رسمی نسخه‌ها (`v0.1.0` و بعدتر) |
| [AGENTS.md](../AGENTS.md) | `current` | قبل از هر کار ایجنتی | قواعد نگهداری مستندات، خط قرمزهای لایسنس و بودجه‌ی تاخیر |
| [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) | `current` | بررسی لایسنس و ارجاعات | متن لایسنس MIT `HomiKey`، مراجع `MIT/Apache-2.0` و یادداشت clean-room `GPL-3.0` |
| [data/LICENSE-DATA.md](../data/LICENSE-DATA.md) | `current` | کار با فایل‌های دیکشنری و مدل | مستندات `CC BY-SA 4.0` دیتای `FrequencyWords`/OpenSubtitles و ممنوعیت `include_bytes!` |
| [product.md](product.md) | `current` *(با بخش‌های planned)* | تصمیمات محصول و UX | بیانیه مالک، Design Thinking، `frictionless`، نردبان ۱۱ ستاره، قوانین UX سه‌سطحی، میانبرها و ضد-اهداف |
| [architecture.md](architecture.md) | `current` *(فاز ۰ و هسته‌ی فاز ۱ پیاده‌سازی‌شده؛ فازهای ۲–۳ planned)* | کارهای فنی، معماری و فازبندی | برخوردهای واقعی `EN×FA`، تله‌ی مرز کلمه، پایپ‌لاین ۶مرحله‌ای، ساختار crateها، مرز اعتماد/خطا/لایسنس، علت نبود `database.md` و نقشه راه فازهای ۰ تا ۳ |
| [decisions.md](decisions.md) | `current` | قبل از تغییر تصمیمات کلیدی | ثبت ADR-001 تا ADR-009 همراه با زمینه، دلیل و پیامد |
| [oss-research.md](oss-research.md) | `reference` | انتخاب اجزا، بررسی لایسنس و PRها | تشریح کدبه‌کد ۱۱ ریپو، ماتریس Best-of-Breed و فهرست موارد ردشده |
| [Phase 0 plan](superpowers/plans/2026-12-29-phase-0-groundwork-and-offline-sandbox.md) | `completed` | مرجع اجرای فاز ۰ | ۷ تسک TDD برای راه‌اندازی workspace، دو لی‌آوت فارسی، گاردها، کورپوس/برخوردها و CLI آفلاین `akl` |
| [Phase 1 plan](superpowers/plans/2026-12-30-phase-1-windows-core-and-safety.md) | `completed` | مرجع اجرای فاز ۱ *(هسته پیاده‌سازی‌شده؛ QA زنده‌ی ۸ اپ در انتظار)* | ۸ تسک TDD برای مکمل `MIT` اصطلاحات فنی، `engine`، `SeedTracker`، `platform-win`، `app-tray` و `docs/operations.md` |
| [Phase 2 plan](superpowers/plans/2026-12-31-phase-2-context-disambiguation-and-enter-guard.md) | `planned` | اجرای فاز ۲ (ابهام‌زدایی کانتکست، مدل‌های عصبی و `Enter Guard`) | ۱۰ تسک TDD برای ممیزی لایسنس، `PrefixTrie`، `CharGRU-LM` سه‌کلاسه، `ContextGRU-LM`، شکستن زیرتوکن‌ها، اصلاح پس‌رو، `layout_back` متقارن، تشخیص میان‌کلمه + `re-eval origin` و `Enter Guard` (`KeyClaims`/`token_seq`) |
| [operations.md](operations.md) | `current` | نصب، اجرا، عیب‌یابی و QA زنده‌ی ویندوز | اجرای `akl-tray.exe`، مسیر فایل‌های `CC BY-SA 4.0`/`MIT`، میانبرها، UIPI، SmartScreen، quirk اپ‌ها، نکته‌ی بنچمارک و چک‌لیست ۸ اپلیکیشن |

## اسناد شرطی (هنوز نیاز یا ساخته نشده)

- **`docs/database.md`:** نیاز **نیست** (شرح در [architecture.md](architecture.md#۵-مرزهای-اعتماد-خطا-لایسنس-و-نبود-databasemd)).
