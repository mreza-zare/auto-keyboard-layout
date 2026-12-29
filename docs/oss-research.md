# بررسی ریپوهای اوپن‌سورس و گزینش بهترین جزء (Best-of-Breed)

- **Status:** `reference` (مرجع تحقیق و انتخاب اجزا؛ تصمیمات نهایی در [decisions.md](decisions.md) ثبت شده‌اند)
- **Audience:** مهندسان، مشارکت‌کنندگان و ایجنت‌های کدنویسی
- **راهنمای لایسنس:**
  - ✅ **`MIT` / `Apache-2.0`** — قابل ترکیب مستقیم با حفظ attribution در `THIRD_PARTY_NOTICES.md`
  - 📘 **`GPL-3.0`** — صرفاً مرجع مطالعه و الهام معماری (clean-room)، بدون کپی کد یا جدول/ثابت‌ها

---

## ۱. ریپوهای بررسی‌شده

| نام | زبان / لایسنس | ستاره | آخرین فعالیت | فارسی؟ | ویژگی برجسته |
| --- | --- | :---: | :---: | :---: | --- |
| [k-affan-th/RightType](https://github.com/k-affan-th/RightType) | Rust / ✅ `MIT \| Apache-2.0` | 33 | 2026-12-25 | ❌ (TH⇄EN) | سقف تاخیر `≤ 6.5 µs`، سپر آنتروپی رمزها، Undo پشته‌ای ۸ کلمه، بنچمارک‌های دقیق |
| [uriva/retype](https://github.com/uriva/retype) | Rust / ✅ `MIT` | 13 | 2026-12-29 | ❌ (HE/RU⇄EN) | پایپ‌لاین عصبی سبک (`CharGRU-LM` + `TypoMLP` + `ContextGRU-LM`)، زیر ۱ms، back-correction |
| [Just-Code-NET/PolterType](https://github.com/Just-Code-NET/PolterType) | Rust / ✅ `MIT` | 65 | 2026-12-20 | ✅ `fa-IR` | ۱۳-crate ماژولار، `Enter Guard`، پک‌های دیکشنری امضاشده Ed25519، UI در پروسه‌ی جدا |
| [kertser/KeyboardSwitcher](https://github.com/kertser/KeyboardSwitcher) | C++ / ✅ `MIT` | 10 | 2026-11-06 | ❌ (HE/RU⇄EN) | کالیبراسیون `EWMA`، حفظ پرچم `Shift` روی الفبای بدون حروف بزرگ، DAWG + ONNX LSTM |
| [sina-developer/LayoutFixer](https://github.com/sina-developer/LayoutFixer) | C# / ✅ `MIT` | 21 | 2026-11-04 | ✅ اختصاصی | خواندن پویای لی‌آوت پنجره‌ی فوکوس‌شده (`GUITHREADINFO` + `ToUnicodeEx`)، پاپ‌آپ `Tab` |
| [amir2139/HomiKey](https://github.com/amir2139/HomiKey) | C# / ✅ `MIT` | — | 2026-10-14 | ✅ اختصاصی | جدول دقیق `ISIRI 9147` و `Legacy`، نیم‌فاصله، Snapshot امن کلیپ‌بورد، تست‌های وکتور |
| [TatoStas/KeySwitcher](https://github.com/TatoStas/KeySwitcher) | C# / ✅ `MIT` | 1 | 2026-12-22 | ❌ (RU/UA/PL/EN) | شبیه‌سازی داینامیک `ToUnicodeEx` + دیکشنری ۶۰k + غلط‌گیر فاصله‌ی ۱ |
| [olegius88/keyswitch](https://github.com/olegius88/keyswitch) | Rust / 📘 `GPL-3.0` | 61 | 2026-12-29 | ❌ (RU⇄EN) | ویژگی‌های کانتکست غنی، برگشت موقت زبان بعد از کلمه انگلیسی، safety corpus برخوردها |
| [DmitryN71/FluentSwitcher](https://github.com/DmitryN71/FluentSwitcher) | C++ / 📘 `GPL-3.0` | 58 | 2026-12-29 | ❌ (RU/UK/EN) | قواعد همسایگی کوتاه، اصلاح جزئی کلمات خط‌تیره‌دار (`API-کلید`)، نشانگر کنار مکان‌نما |
| [klbk/aura-switcher-app](https://github.com/klbk/aura-switcher-app) | C++ / 📘 `GPL-3.0` | 15 | 2026-12-28 | ✅ `fa.txt` | درس عبرت مهم: `fa.txt` شامل `ي/ك` نرمال‌نشده و نیم‌فاصله‌های حذف‌شده است |
| [mahmoudiav/Keyboard-Language-Fix](https://github.com/mahmoudiav/Keyboard-Language-Fix) | C# / ✅ `MIT` | 3 | 2026-09-03 | ✅ دستی | الگوی تبدیل تک‌کلید در افزونه مرورگر + ویندوز |

*(مراجع جانبی بررسی‌شده: `KeyFlip` عربی/عبری/روسی دارد ولی فارسی ندارد؛ `RuSwitcher` مخصوص macOS است؛ `dotSwitcher` و `fingil` قدیمی/راکد هستند؛ `BladeMight/Mahou` روی گیتهاب 404 داد؛ `Punto Switcher`/`Caramba Switcher`/`EveryLang` متن‌باز نیستند.)*

---

## ۲. ماتریس تجزیه به ۱۲ جزء فنی و گزینش Best-of-Breed

| # | جزء فنی | بهترین گزینه‌ها و فایل مرجع | گزینش نهایی |
| --- | --- | --- | --- |
| 1 | **Hook، `KeyGate` و `Enter Guard`** | `RightType` ✅ (`hook.rs`, `HOOK_TIMING.md`) · `PolterType` ✅ (`KeyGate`, `DECISIONS.md`) · `retype` ✅ (`platform_win.rs`) | انضباط `≤ 6.5 µs` از `RightType` + الگوی `KeyGate`/`Enter Guard` از `PolterType` |
| 2 | **نگاشت دو لی‌آوت فارسی و `Shift`** | `HomiKey` ✅ (`Layouts.cs`, `vectors.json`) · `LayoutFixer` ✅ (`GUITHREADINFO` + `ToUnicodeEx 0x4`) · `KeyboardSwitcher` ✅ (Shift flag) · `PolterType` ✅ (`fa_ir.toml`) | خواندن پویا (`LayoutFixer`) + دو جدول آزموده‌ی `ISIRI 9147`/`Legacy` (`HomiKey`) + پرچم `Shift` (`KeyboardSwitcher`) |
| 3 | **سپرهای سخت ایمنی و امنیت** | `RightType` ✅ (`safety.rs`, `code.rs`, `domain.rs`) · `KeySwitch` 📘 (manual switch protection) · `AURA` 📘 (game pause) | کد/طراحی `RightType` (`Entropy ≥ 3.8`, `Zeroize`, Dev Shield) + ایده‌ی clean-room محافظت سوییچ دستی و مکث در بازی تمام‌صفحه |
| 4 | **نرمال‌سازی فارسی و واژه‌نامه** | `PolterType` ✅ (`FST` packs) · `retype` ✅ (`wordfreq.rs`) · `LayoutFixer` ✅ (`fa_50k.txt`, `CC BY-SA 4.0`) · `AURA` 📘 (⚠️ نرمال‌نشده) | `FST` + فرکانس `Zipf` روی نرمال‌ساز اختصاصی فارسی (جدا از لایسنس کد تحت `CC BY-SA 4.0`) |
| 5 | **تشخیص تک‌کلمه و OOV/محاوره** | `retype` ✅ (`neural_lm.rs`: `CharGRU-LM`) · `KeyboardSwitcher` ✅ (`Triage.cpp`) · `KeySwitch` 📘 (`KSLM`) | `FST`/`Zipf` سریع + `CharGRU-LM` سبک به سبک `retype` برای کلمات محاوره‌ای و خارج از دیکشنری |
| 6 | **حل ابهام و مدل کانتکست** | `retype` ✅ (`context_lm.rs`, `back_correct_keys`) · `KeySwitch` 📘 (`context_action_features/`, `layout_back.rs`) · `FluentSwitcher` 📘 · `PolterType` ✅ (`poltertype-ai`) | پایپ‌لاین سه‌مرحله‌ای: heuristics سریع ← بافر معلق و back-correction ← `ContextGRU-LM` سه‌کلاسه (`EN/FA/Finglish`) |
| 7 | **غلط املایی، میان‌کلمه و ترکیبی** | `retype` ✅ (`TypoMLP`, `SkipBigram`, `detect_mid_word`) · `KeyboardSwitcher` ✅ (`ConsecutiveAgreement`, `drop-one`) · `FluentSwitcher` 📘 (`API-کلید`) | توافق پیاپی + اصلاح تکه‌ای خط‌تیره‌دار/`@`/`#` (فاز ۲) + `drop-one`/`TypoMLP` (فاز ۳) |
| 8 | **جایگزینی متن و سوییچ سیستم** | `PolterType` ✅ / `retype` ✅ (`SendInput`) · `HomiKey` ✅ (`ClipboardSnapshot.cs` خارج از `Win+V`) · `LayoutFixer` ✅ | مسیر سریع `SendInput` برای کلمات کوتاه + `ClipboardSnapshot` امن برای متن انتخاب‌شده |
| 9 | **Undo، استثنا و کالیبراسیون** | `RightType` ✅ (`UNDO.md`: ۸ کلمه) · `KeyboardSwitcher` ✅ (`EWMA`) · `KeySwitch` 📘 (`retyped.rs`) · `HomiKey` ✅ | `Shift+Backspace` پشته‌ای (`RightType`) + سیگنال پاک‌کردن/دوباره‌زدن + `EWMA` (`KeyboardSwitcher`) |
| 10 | **UX و بازخورد بصری** | `LayoutFixer` ✅ (`Popup.cs`: `Tab`) · `RightType` ✅ (`atcaret.rs`) · `HomiKey` ✅ (`Vazirmatn`, RTL) · `FluentSwitcher` 📘 | UX سه‌سطحی + پاپ‌آپ ظریف `Tab` + UI فارسی RTL با `Vazirmatn` |
| 11 | **تنظیمات ایزوله و تست آفلاین** | `PolterType` ✅ (`settings_proc`, Ed25519 packs) · `retype` ✅ (`retype test`) · `KeySwitch` 📘 (aim picker) | UI در پروسه‌ی جدا (`PolterType`) + سندباکس CLI (`retype`) + aim picker |
| 12 | **بنچمارک و ارزیابی ایمنی** | `retype` ✅ (`golden_cases.json`, `zero_fp_corpus.rs`) · `RightType` ✅ (`policy_latency.rs`, audit examples) · `KeySwitch` 📘 (collision corpus) · `HomiKey` ✅ (`vectors.json`) | مجموعه‌ی تست اختصاصی `EN × FA` شامل بردارها، `zero_fp`، برخوردهای واقعی و گیت `≤ 6.5 µs` |

---

## ۳. ۶ مسئله‌ی حل‌نشده (فرصت جهش `10x Better`)

1. **ماتریس جامع رفع ابهام `EN × FA`** (استخراج کامل برخوردهای دو لی‌آوت و حل با کانتکست، back-correction و `ContextGRU-LM`).
2. **کد-سوییچینگ واقعی ایرانی** (کلمه‌ی فنی انگلیسی وسط جمله‌ی فارسی همراه با برگشت هوشمند).
3. **چالش‌های خاص فارسی** (`ZWNJ`، `ي/ك`، محاوره، و کلاس سوم `Finglish` برای محافظت از فینگلیش عمدی).
4. **پشتیبانی بدون باگ از دو لی‌آوت `Legacy` و `ISIRI 9147`** روی `پ`، `ژ`، `ئ`، علائم و `Shift`.
5. **UX سه‌سطحی مبتنی بر اطمینان** (`AutoFix` / `Defer` / `Tab Offer`) با کالیبراسیون شخصی `EWMA`.
6. **سازگاری واقعی BiDi/مکان‌نما** در Telegram، WhatsApp، مرورگرها، Word، Obsidian، VS Code و Windows Terminal.

*(نکته کلیدی درباره `data`: فایل‌های `en_50k.txt` و `fa_50k.txt` در `LayoutFixer` از `FrequencyWords` / OpenSubtitles و تحت `CC BY-SA 4.0` هستند — نه `MIT`!)*
