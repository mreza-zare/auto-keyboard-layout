# auto-keyboard-layout

Automatically detect and switch keyboard language while typing (**English ⇄ Persian** on Windows) — built for a frictionless, fast, privacy-first, and accurate bilingual typing experience.

> **وضعیت فعلی:** **فاز ۰ و هسته‌ی فاز ۱ (`akl-tray.exe`، `platform-win`، `engine`، `SeedTracker`، مکمل `MIT` اصطلاحات فنی، `pwhint` و پاپ‌آپ `Tab`) پیاده‌سازی و در Release تأیید شده‌اند** (`Rust: 70 passed, 1 ignored` · `Python: 5/5` · `Golden: 56/56` · `Zero-FP: 93/93`). تست دستی ۸ اپلیکیشن روی ویندوز طبق [docs/operations.md](docs/operations.md) در انتظار است؛ فازهای ۲ و ۳ (`CharGRU-LM`/`ContextGRU-LM` و `settings-ui`) برنامه‌ریزی‌شده (`planned`) هستند.

## ساخت و اجرا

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

- **[operations.md](docs/operations.md)** — راهنمای اجرا، لایسنس فایل‌های دیتا، میانبرها، UIPI/SmartScreen، نکته‌ی بنچمارک و چک‌لیست QA زنده‌ی ۸ اپلیکیشن
- **[product.md](docs/product.md)** — قطب‌نمای ۱۱ ستاره، `frictionless`، قوانین UX و محدودیت‌ها
- **[architecture.md](docs/architecture.md)** — پایپ‌لاین فنی، برخوردهای `EN×FA`، ساختار crateها و نقشه راه فازهای ۰ تا ۳
- **[decisions.md](docs/decisions.md)** — تصمیمات ماندگار (`ADR-001` تا `ADR-009`)
- **[oss-research.md](docs/oss-research.md)** — تشریح کدبه‌کد ۱۱ ریپوی اوپن‌سورس و گزینش بهترین جزء

## لایسنس

- کد پروژه: `MIT OR Apache-2.0` *(فایل‌های لایسنس در فاز ۰ اضافه می‌شوند)*
- دیتای فرکانس مبتنی بر `FrequencyWords`: جداگانه تحت `CC BY-SA 4.0`.
