# auto-keyboard-layout

Automatically detect and switch keyboard language while typing (**English ⇄ Persian** on Windows) — built for a frictionless, fast, privacy-first, and accurate bilingual typing experience.

> **وضعیت فعلی:** **فاز ۰ (هسته‌ی آفلاین، نگاشت دو لی‌آوت فارسی، گاردهای امنیتی، کورپوس/برخوردهای واقعی `EN×FA` و سندباکس `akl`) پیاده‌سازی شده است.** فازهای ۱ تا ۳ (hook ویندوز، مدل‌های کانتکست و UI) برنامه‌ریزی‌شده (`planned`) هستند.

## اجرای سریع سندباکس آفلاین (`akl`)

```powershell
cargo test --workspace --release
cargo run --release -p akl-cli -- eval
cargo run --release -p akl-cli -- test "of sghl ]x,vd salam docker ls 123"
cargo run --release -p akl-cli -- collisions --top 25
cargo run --release -p akl-cli -- bench --iters 200000
```

## مستندات

نقطه‌ی شروع: **[docs/index.md](docs/index.md)**

- **[product.md](docs/product.md)** — قطب‌نمای ۱۱ ستاره، `frictionless`، قوانین UX و محدودیت‌ها
- **[architecture.md](docs/architecture.md)** — پایپ‌لاین فنی، برخوردهای `EN×FA`، ساختار crateها و نقشه راه فازهای ۰ تا ۳
- **[decisions.md](docs/decisions.md)** — تصمیمات ماندگار (`ADR-001` تا `ADR-009`)
- **[oss-research.md](docs/oss-research.md)** — تشریح کدبه‌کد ۱۱ ریپوی اوپن‌سورس و گزینش بهترین جزء

## لایسنس

- کد پروژه: `MIT OR Apache-2.0` *(فایل‌های لایسنس در فاز ۰ اضافه می‌شوند)*
- دیتای فرکانس مبتنی بر `FrequencyWords`: جداگانه تحت `CC BY-SA 4.0`.
