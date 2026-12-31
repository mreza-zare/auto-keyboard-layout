# auto-keyboard-layout

Automatically detect and switch keyboard language while typing (**English ⇄ Persian** on Windows) — built for a frictionless, fast, privacy-first, and accurate bilingual typing experience.

> **وضعیت فعلی (`v0.1.0` — Milestone فاز ۱):** **فاز ۰ و هسته‌ی فاز ۱ (`akl-tray.exe`، `platform-win`، `engine`، `SeedTracker`، مکمل‌های `MIT` فنی و فارسی، علائم نگارشی/پرانتز/گیومه، ترکیب‌های انگلیسی+فارسی و کلمات مرکب، پوشش Electron/Gecko/Office/Canvas، `Auto-Return`، `pwhint` و پاپ‌آپ `Tab`) پیاده‌سازی و در Release تأیید شده‌اند** (`Rust: 94 passed, 1 ignored` · `Python: 5/5` · `Golden: 64/64` · `Zero-FP: 101/101` · `User-Regressions: 11/11` · `Scenarios: 57/57` · `Extra-Keys: 0` · `KeyGate: 0.068 µs` · `Detect: 1.492 µs`). فازهای ۲ و ۳ (`Enter Guard`، `CharGRU-LM`/`ContextGRU-LM` و `settings-ui`) برنامه‌ریزی‌شده (`planned`) هستند.

## نصب و اجرا (نسخه‌ی پرتابل)

1. فایل `auto-keyboard-layout-v0.1.0-windows-x86_64.zip` را از صفحه‌ی [GitHub Releases](https://github.com/mreza-zare/auto-keyboard-layout/releases) دانلود و `SHA256SUMS.txt` را بررسی کنید.
2. پوشه را اکسترکت کنید و روی `akl-tray.exe` دوبار کلیک کنید (پوشه‌ی `data\` کنار `.exe` است و نیازی به نصب یا `--dev-data` نیست).
3. حداقل یک لی‌آوت فارسی (`ISIRI 9147 Standard` یا `Persian Legacy`) باید در ویندوز نصب باشد.

## ساخت از سورس و توسعه

```powershell
# تست کامل، ارزیابی، بنچمارک و ساخت باینری Release
cargo test --workspace --release
cargo run --release -p akl-cli -- eval
cargo run --release -p akl-cli -- test "of sghl ]x,vd salam docker ls 123"
cargo run --release -p akl-cli -- collisions --top 25
cargo run --release -p akl-cli -- bench --iters 200000
cargo build --release -p app-tray

# اجرای برنامه از ریشه‌ی مخزن (استفاده از ./data/)
.\target\release\akl-tray.exe --dev-data
```

## مستندات

نقطه‌ی شروع: **[docs/index.md](docs/index.md)**

- **[CHANGELOG.md](CHANGELOG.md)** — تاریخچه‌ی انتشارها و تغییرات هر نسخه (`v0.1.0`)
- **[operations.md](docs/operations.md)** — راهنمای اجرا، لایسنس فایل‌های دیتا، میانبرها، UIPI/SmartScreen، نکته‌ی بنچمارک و چک‌لیست QA زنده‌ی ۸ اپلیکیشن
- **[product.md](docs/product.md)** — قطب‌نمای ۱۱ ستاره، `frictionless`، قوانین UX و محدودیت‌ها
- **[architecture.md](docs/architecture.md)** — پایپ‌لاین فنی، برخوردهای `EN×FA`، ساختار crateها و نقشه راه فازهای ۰ تا ۳
- **[decisions.md](docs/decisions.md)** — تصمیمات ماندگار (`ADR-001` تا `ADR-009`)
- **[oss-research.md](docs/oss-research.md)** — تشریح کدبه‌کد ۱۱ ریپوی اوپن‌سورس و گزینش بهترین جزء

## لایسنس

- کد پروژه: `MIT OR Apache-2.0`
- دیتای فرکانس مبتنی بر `FrequencyWords`: جداگانه تحت `CC BY-SA 4.0`.
