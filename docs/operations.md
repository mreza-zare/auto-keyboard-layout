# Operations & Live QA Guide (`akl-tray.exe`)

- **Status:** `current` (فاز ۱ پیاده‌سازی شده؛ تست زنده‌ی ۸ اپلیکیشن روی ویندوز در انتظار اجرای دستی)
- **Audience:** کاربران، تست‌کنندگان QA و ایجنت‌های کدنویسی
- **See also:** معماری در [architecture.md](architecture.md) · تصمیمات ماندگار در [decisions.md](decisions.md) · مجوز دیتای خارجی در [../data/LICENSE-DATA.md](../data/LICENSE-DATA.md)

---

## ۱. نصب، اجرا و فایل‌های پیکربندی

- باینری فاز ۱: `target\release\akl-tray.exe` (ساخته‌شده با `windows_subsystem = "windows"` در بیلد Release، بدون پنجره‌ی کنسول).
- **DPI Awareness:** در ابتدای `main()` پیش از ساخت هر پنجره، `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)` فعال می‌شود.
- **تک‌نمونه‌ای (Single-Instance):** با `CreateMutexW("Local\\AutoKeyboardLayout_SingleInstance")` و بررسی `GetLastError() == ERROR_ALREADY_EXISTS` از اجرای هم‌زمان دو نمونه جلوگیری می‌شود.
- **بازیابی آیکون tray:** پیام broadcast ویندوز `TaskbarCreated` (`RegisterWindowMessageW`) ثبت شده تا پس از ری‌استارت `explorer.exe` آیکون دوباره نمایش داده شود.
- **خروج امن نشست:** پیام `WM_QUERYENDSESSION` مقدار `TRUE` برمی‌گرداند و `WM_ENDSESSION` خروج محدود و مرتب (`HookHandle` → `WinEventGuard` → `worker` با `VirtualUnlock` و `Zeroize` → `UiaWorkerHandle`) را انجام می‌دهد.
- **حالت خواب بی‌صدا:** اگر هیچ لی‌آوت فارسی با `LANGID == 0x0429` روی سیستم نصب نباشد، برنامه بدون نصب hook به حالت خواب می‌رود و پیام راهنما را در tooltip آیکون tray نمایش می‌دهد.

### مسیرهای فایل

| مسیر | نقش | لایسنس |
| --- | --- | --- |
| `<exe_dir>\data\en.fst`, `fa.fst` | واژه‌نامه‌های استخراج‌شده از `FrequencyWords` / OpenSubtitles | `CC BY-SA 4.0` (جدا از باینری؛ هرگز `include_bytes!`) |
| `<exe_dir>\data\en_tech_supplement.tsv` | مکمل اصطلاحات فنی انگلیسی (مثل `api`, `github`, `cursor`, `typescript`, `pdf`) | `MIT OR Apache-2.0` |
| `<exe_dir>\data\fa_modern_supplement.tsv` | مکمل واژگان مدرن، نوشتاری و محاوره‌ای فارسی (`5,425` واژه؛ شامل داده‌ی `MIT` از `Hazm`) | `MIT OR Apache-2.0` |
| `<exe_dir>\data\bip39_en.txt` | لیست ۲۰۴۸ کلمه‌ای BIP-0039 برای `SeedTracker` | `MIT` (`bitcoin/bips`) |
| `%APPDATA%\auto-keyboard-layout\config.json` | تنظیمات کاربر (`fa_layout_override`, `excluded_apps`, کلیدها) | داده‌ی محلی کاربر |
| `%APPDATA%\auto-keyboard-layout\exceptions.json` | لیست متن‌باز استثناهای کاربر (در صورت نبودن، قبل از باز شدن به‌صورت `[]` ساخته می‌شود) | داده‌ی محلی کاربر |

> **محدودیت امنیتی مسیر `data\`:** در بیلد `release` فقط `<exe_dir>\data\` خوانده می‌شود تا فایل‌های دست‌کاری‌شده در پوشه‌ی دانلود (`CWD`) بارگذاری نشوند. fallback به `.\data\` صرفاً در بیلد `debug` یا با فلگ صریح `--dev-data` فعال است.

```powershell
# ساخت باینری Release
cargo build --release -p app-tray

# اجرا در کنار پوشه‌ی data/ (حالت استاندارد تولید)
.\target\release\akl-tray.exe

# اجرا از ریشه‌ی مخزن با استفاده از ./data/
.\target\release\akl-tray.exe --dev-data

# حالت تشخیصی موقت فقط-متادیتا (بدون ثبت کلید، کلمه، متن یا عنوان پنجره؛ خروجی در %TEMP%\akl-diag.log)
.\target\release\akl-tray.exe --dev-data --diag
```

---

## ۲. میانبرها و منوی tray

| میانبر / گزینه | عملکرد |
| --- | --- |
| `Shift+Backspace` | Undo پشته‌ای تا ۸ اصلاح اخیر (`original_hkl` هر ورودی حفظ می‌شود) |
| `Ctrl+Shift+Space` و `Pause` / `Ctrl+Break` | تبدیل دستی متن انتخاب‌شده از طریق کلیپ‌بورد امن (`ClipboardSnapshot`)؛ در صورت خالی بودن انتخاب، تبدیل آخرین کلمه‌ی غیرتبدیل‌شده |
| `Ctrl+Alt+P` | توقف موقت / از سرگیری (`Pause / Resume`) |
| `Tab` (وقتی پاپ‌آپ فعال است) | پذیرش پیشنهاد دوحرفی با `CAS` تک‌برنده (`Alt+Tab` / `Ctrl+Tab` / `Shift+Tab` دست‌نخورده می‌مانند) |
| `Esc` یا ادامه‌ی تایپ | بستن پاپ‌آپ `Tab` (TTL خودکار `3500 ms`) |
| منوی tray → `Layout` | `Auto` / `ISIRI 9147` / `Legacy` |
| منوی tray → `Open Exceptions File...` | ساخت اتمی `[]` در صورت نبودن فایل و باز کردن `exceptions.json` |
| منوی tray → `Exclude Recent App` | افزودن سریع یکی از ۶ اپلیکیشن اخیر (`RecentExeRing`) به لیست استثناها |

---

## ۳. دو لی‌آوت فارسی و سازگاری با ویندوز ۱۰/۱۱

- **`ISIRI 9147` (`00050429`, `kbdfar.dll`):** کلید `پ` روی `m` و `ZWNJ` روی `Shift+B` و `Shift+Space`. روی Windows 10/11 هندل `HKL` جایگزین‌شده (`0xF0xx0429`) از طریق تطبیق `Layout Id` در رجیستری (`HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layouts`) شناسایی می‌شود.
- **`Persian Legacy` (`00000429`, `kbdfa.dll`):** کلید `پ` روی `\`, `ئ` روی `m`, `ZWNJ` روی `Ctrl+Shift+2` (`Shift+Space` فاصله‌ی معمولی است).
- اگر هر دو نصب باشند، برنامه آخرین `HKL` فارسی انتخاب‌شده‌ی کاربر را بین سوییچ‌های `EN ⇄ FA` حفظ می‌کند و از منوی tray می‌توان حالت را روی `Auto` / `ISIRI 9147` / `Legacy` قفل کرد.
- روی `FA→EN` وقتی `target_hkl == 0` برگردد، آخرین `HKL` انگلیسی فعال (یا `0x0409` در صورت موجود بودن) انتخاب می‌شود.

---

## ۴. محدودیت‌های ویندوز: UIPI، SmartScreen و Quirk اپلیکیشن‌ها

- **پنجره‌های Elevated / Admin (UIPI):** `akl-tray.exe` بدون درخواست اجباری دسترسی Administrator اجرا می‌شود. ویندوز اجازه‌ی `SendInput` یا `WM_INPUTLANGCHANGEREQUEST` به پنجره‌های سطح بالاتر را نمی‌دهد (`ERROR_ACCESS_DENIED = 5`). در این پنجره‌ها باید یا به‌صورت دستی زبان را تغییر دهید یا برنامه را آگاهانه با همان سطح اجرا کنید (پیش‌فرض توصیه‌شده: غیرادمین).
- **هشدار SmartScreen:** باینری‌های بدون امضای دیجیتال (Digital Signature) ممکن است هشدار Windows Defender SmartScreen نشان دهند. قبل از اجرا، `SHA-256` فایل Release را بررسی کنید (امضای کد / انتشار Store در فاز ۳ برنامه است).
- **Quirk اپلیکیشن‌ها:**
  - **Windows 11 Notepad (`RichEditD2DPT`):** به‌جای `EM_REPLACESEL` از پروفایل `notepad_d2d_pacing` (`40 ms` فاصله پس از پاک‌سازی + `1 ms` فاصله بین کاراکترها) استفاده می‌شود (و هنگام `Alt+Tab` نیز کلاس فرزند فوکوس‌شده با `GetGUIThreadInfo` خوانده می‌شود). مسیر `EM_GETSEL`/`EM_SETSEL`/`EM_REPLACESEL` با `SMTO_ABORTIFHUNG = 150 ms` صرفاً برای کلاس‌های کلاسیک Win32 `Edit` / `RichEdit*` (`is_win32_edit_class`) فعال است و سایر پنجره‌ها به `SendInput` می‌روند.
  - **مرورگرهای Chromium و Gecko (`chrome.exe`, `msedge.exe`, `brave.exe`, `vivaldi.exe`, `opera.exe`, `arc.exe`, `chromium.exe`, `thorium.exe`, `firefox.exe`, `zen.exe`, `librewolf.exe`, `floorp.exe`, `waterfox.exe`, `thunderbird.exe`):** در Chromium، تکرار کاراکترهای مجاور (مثل `rr`) با شکافتن چانک و فاصله‌ی `3 ms` (`build_chromium_split_chunks`)، مکث `12 ms` پس از `VK_BACK` (با scan code سخت‌افزاری `0x0E`) و `drop_completion` (هنگام نبود فاصله‌ی انتهایی) اعمال می‌شود. در Gecko (`MozillaWindowClass`) مسیر مستقیم `SendInput` بدون `EM_REPLACESEL` فعال است.
  - **اپلیکیشن‌های Electron / CEF / WebView2 (`Chrome_WidgetWin_*` / `Chrome_RenderWidgetHostHWND` و میزبان‌هایی مانند `antigravity.exe`, `olk.exe` New Outlook, `ms-teams.exe`, `notion.exe`, `figma.exe`, `claude.exe`, `chatgpt.exe`, `postman.exe`, `linear.exe`, `spotify.exe`, `discord.exe`, `slack.exe`):** بدون `EM_REPLACESEL` و بدون `drop_completion`، همراه با `split_chromium_repeats` و مکث `12 ms` اجرا می‌شوند (و فوکوس روی پنجره‌های داخلی مثل `Intermediate D3D Window` کلاس Chromium را از بین نمی‌برد).
  - **ادیتورهای وب Canvas / سنگین در همه‌ی مرورگرها (تشخیص صرفاً در RAM از عنوان تب):** Google Docs / Sheets / Slides (عناوین انگلیسی و فارسی)، Microsoft Office Online (`.docx`/`.pptx`/`Microsoft Word`/`PowerPoint`/`OneNote`)، Canva، Figma، Miro و Excalidraw پروفایل `slow_web_editor` (`18 ms` مکث پیش از پاک‌سازی + ارسال تک‌تک `VK_BACK` با فاصله‌ی `4 ms` + مکث `25 ms` پیش از متن، بدون `drop_completion`) را دریافت می‌کنند. *(اصلاح خودکار روی کلید `Enter` عمداً تا فاز ۲ و `Enter Guard` غیرفعال است تا در چت‌ها و فرم‌ها باعث ارسال/ثبت ناخواسته نشود.)*
  - **Microsoft Office (`winword.exe`, `outlook.exe`, `powerpnt.exe`, `onenote.exe`) و صفحه‌گسترده‌ها (`excel.exe`, `scalc.exe`):** آفیس از `word_prepare_layout` استفاده می‌کند تا `WM_INPUTLANGCHANGEREQUEST` پیش از تزریق ارسال شود؛ در صفحه‌گسترده‌ها `AutoFix` خاموش است تا فرمول‌ها دست‌نخورده بمانند.
  - **ترمینال‌ها و IDEهای کد (`wt.exe`, `windowsterminal.exe`, `powershell.exe`, `pwsh.exe`, `putty.exe`, `tabby.exe`, `alacritty.exe`, `wezterm-gui.exe`, `termius.exe`, `wsl.exe`, کلاس‌های `ConsoleWindowClass`/`CASCADIA_HOSTING_WINDOW_CLASS`/`xterm-helper-textarea` و IDEهای `code.exe`, `code-insiders.exe`, `devenv.exe`, خانواده‌ی JetBrains، `sublime_text.exe`, `zed.exe`):** `AutoFix` و پاپ‌آپ `Tab` غیرفعال هستند تا کد و دستورات CLI مختل نشوند. در اپ‌های چت هوش مصنوعی مثل `antigravity.exe` تبدیل خودکار فعال است و فقط در ترمینال داخلی آن (`xterm-helper-textarea`) خاموش می‌شود.
  - **حریم خصوصی و کنترل از راه دور (`HARD_EXCLUDE_PATTERNS`):** مدیران رمز عبور و کیف‌پول‌ها (`keepass*`, `1password`, `bitwarden`, `nordpass`, `keeper`, `authy`, `exodus`, `electrum`, `ledger`, `trezor` و ...) و ابزارهای ریموت/VM (`mstsc`, `vmware`, `virtualbox`, `vmconnect`, `qemu`, `anydesk`, `teamviewer`, `rustdesk`, `vncviewer`, `moonlight`, `scrcpy`, `citrix` و ...) به‌طور کامل مستثنی هستند.
  - **دیالوگ فایل (`#32770`):** مهلت `1000 ms` پس از باز شدن اعمال می‌شود و `AutoFix` روی آن غیرفعال است.
  - **Telegram Desktop / Qt:** مستطیل‌های جعلی `≤ 2 px` مکان‌نما (به‌خصوص در DPI `200%`) توسط `filter_caret_rect` رد می‌شوند.
  - **WinUI3 `FocusInWindow` و Chromium `ComboOfItem`:** از UIA `TextPattern` caret probing مستثنی شده‌اند تا از کرش/هنگ سمت اپ جلوگیری شود.

---

## ۵. نکات مهم در تفسیر بنچمارک‌ها

سه معیار جداگانه وجود دارند و نباید با هم اشتباه گرفته شوند:

1. **`KeyGate::evaluate` (در `crates/platform-win`):** فقط تصمیم lock-free اتمی روی رویداد خام (`avg = 0.068 µs`, `p99 = 0.100 µs` در `200,000` تکرار Release؛ سقف `≤ 6.5 µs`). شامل سربار OS hook dispatch، `GetTickCount64()`، `try_send` به کانال، و `CallNextHookEx` نیست.
2. **Callback کامل `WH_KEYBOARD_LL`:** شامل `KeyGate::evaluate` به‌علاوه‌ی سربار ویندوز، خواندن `KBDLLHOOKSTRUCT`، `GetTickCount64()`، ارسال non-blocking روی `crossbeam_channel` و فراخوانی `CallNextHookEx`. هیچ I/O، UIA، `GetWindowTextW`، قفل `Mutex` یا تخصیص حافظه در آن وجود ندارد.
3. **`akl bench --iters 200000` (آفلاین):** پایپ‌لاین تشخیص کلمه (`Detector::detect_events`: decode + normalizer + hard guards + lookup FST + supplement) روی ترد کارگر (`avg = 1.492 µs`, `p50 = 1.200 µs`, `p95 = 2.900 µs`, `p99 = 4.000 µs`؛ سقف `avg ≤ 6.5 µs` و `p99 ≤ 20.0 µs`).

---

## ۶. تضمین‌های حریم خصوصی

- **صفر تماس شبکه:** هیچ کد شبکه یا تله‌متری در workspace وجود ندارد.
- **صفر لاگ خام کلیدها:** هیچ کلمه یا کلید تایپ‌شده‌ای در فایل یا کنسول ثبت نمی‌شود.
- **پاک‌سازی و قفل حافظه:** `DecodedPair`، `TabOffer`، بافرهای کلیپ‌بورد و `WordBuffer` از `Zeroize`/`ZeroizeOnDrop` استفاده می‌کنند و هر دو اسلایس ثابت `WordBuffer` در زمان اجرای `runtime` با `VirtualLock` پین و هنگام خروج `VirtualUnlock` می‌شوند.
- **UIA فقط-پرچم:** `UiaWorkerHandle` فقط `CurrentIsPassword`، `CurrentClassName` (صرفاً مقایسه با `"xterm-helper-textarea"`) و `BoundingRectangle` (برای جای‌گذاری `pwhint`) را می‌خواند و هرگز `ValuePattern` یا `TextPattern.GetText` را صدا نمی‌زند.
- **`pwhint` بدون متن کلید:** برچسب نمایشی صرفاً `"FA"`, `"EN"`, `"FA · CAPS"` یا `"EN · CAPS"` است و با `WS_EX_TRANSPARENT | WS_EX_NOACTIVATE` کلیک/فوکوس را نمی‌رباید.
- **کلیپ‌بورد ایمن و `SeedTracker`:** تبدیل انتخاب دستی با `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`, `CanUploadToCloudClipboard` (`DWORD 0`) و بررسی `GetClipboardSequenceNumber` داخل قفل باز کلیپ‌بورد محافظت می‌شود. `SeedTracker` کلمات BIP-0039 را با بافر پشته‌ی صفرشده `[u8; 8]` و بدون نگه‌داشتن هیچ کلمه‌ی کاربری بررسی می‌کند (۴ کلمه متوالی → سپر فعال و وتوی `60 s`).
- **وتوی اسرار در `ExceptionStore`:** توکن‌های پرانتروپی، رمزها، کلمات ترمینال و کلمات حروف‌بزرگ/مخلوط در مسیر خودکار ذخیره نمی‌شوند.

---

## ۷. چک‌لیست QA زنده‌ی ۸ اپلیکیشن روی ویندوز

> این چک‌لیست برای اجرای دستی روی ماشین Windows 10/11 (شامل اسکیلینگ DPI بالا) طراحی شده است و در زمان بیلد خودکار هنوز تکمیل‌شده علامت‌گذاری نشده است.

- [ ] **1. Windows 11 Notepad (`RichEditD2DPT`)**
  - تایپ `sghl ` (EN→FA) بدون افت یا جابه‌جایی کاراکتر؛ بررسی `Shift+Backspace` Undo و بازگشت `HKL`.
  - تایپ `fBi ` و پذیرش با `Tab` (مطمئن شوید `Tab` کلید رهاشده اضافه یا tab واقعی درج نمی‌کند).
  - بررسی Notepad کلاسیک (`Edit`) روی Windows 10 در صورت دسترسی (`EM_REPLACESEL`).
- [ ] **2. Google Chrome / Microsoft Edge (+ فیلد Password و `pwhint`)**
  - تایپ کلمات دارای حروف تکراری (مثل `bookkeeper` / `hello` / `ممنون`) بدون حذف کاراکتر در تزریق.
  - ورود به یک `<input type="password">`: نمایش فوری `pwhint` فقط با `"EN"`/`"FA"` و به‌روزرسانی زنده با `CapsLock` و `Alt+Shift`.
  - بررسی عدم سرقت فوکوس و عبور کلیک (`WS_EX_TRANSPARENT`) از روی `pwhint` و مخفی‌شدن فوری هنگام خروج از فیلد رمز یا در حالت تمام‌صفحه.
- [ ] **3. Telegram Desktop (مکان‌نمای جعلی `≤ 2 px` در DPI `200%`)**
  - روی نمایشگر با مقیاس `200%`، تایپ `fBi ` و بررسی اینکه پاپ‌آپ `Tab` در گوشه‌ی `(0, 0)` یا روی مکان‌نمای جعلی `2 px` ظاهر نمی‌شود و در RTL لبه‌ی راست به caret تراز است.
  - بررسی عدم تداخل با unread badge در عنوان پنجره (`(3) Telegram` فقط در RAM حذف می‌شود).
- [ ] **4. WhatsApp WinUI3**
  - بررسی پایداری UI بدون هنگ/کرش تحت گارد `FocusInWindow`.
  - تایپ `sghl `، `]x,vd `، و `ldBo,hl ` (`می‌خوام`) و بررسی حفظ نیم‌فاصله و راست‌به‌چپ.
- [ ] **5. Microsoft Word (`winword.exe`)**
  - بررسی `word_prepare_layout` در تبدیل `sghl ` و سپس ادامه‌ی تایپ فارسی (نباید اولین حرف بعدی انگلیسی تایپ شود).
  - بررسی `Ctrl+Shift+Space` روی متن انتخاب‌شده‌ی چندکلمه‌ای و حفظ نشدن در تاریخچه‌ی `Win+V`.
- [ ] **6. Obsidian (Electron)**
  - تایپ در ادیتور Markdown (چک کردن عدم خوردن حروف تکراری و Undo متوالی ۲ کلمه با `Shift+Backspace`).
  - بررسی که `api`, `github`, `sdk`, `cfg`, `svg` هرگز تبدیل اشتباه `EN→FA` نمی‌شوند.
- [ ] **7. VS Code + ترمینال داخلی (`xterm-helper-textarea`)**
  - اطمینان از غیرفعال بودن `AutoFix` و پاپ‌آپ `Tab` هم در ادیتور و هم داخل ترمینال یکپارچه (`xterm-helper-textarea`) و عدم نمایش کاذب `pwhint`.
  - بررسی تبدیل دستی `Ctrl+Shift+Space` روی یک **انتخاب واقعی** و یک **حالت بدون انتخاب** (`vscode-editor-data` با `isFromEmptySelection: true` نباید کل خط را اشتباهاً جایگزین کند!).
- [ ] **8. Windows Terminal (`wt.exe`)**
  - تایپ دستورات دوحرفی و سه‌حرفی (`ls`, `cd`, `git`, `sdk`, `cfg`, `sghl`) بدون هیچ `AutoFix`، هیچ پاپ‌آپ `Tab` و هیچ هشدار کاذب `pwhint`.
  - بررسی اینکه `Ctrl+Shift+Space` یا `Pause` / `Ctrl+Break` در صورت فشردن دستی فقط روی انتخاب واقعی کار می‌کند و `Ctrl+Alt+P` کل ابزار را متوقف/فعال می‌کند.
- [ ] **بررسی تکمیلی سیستم:** ری‌استارت `explorer.exe` (بازیابی آیکون tray با `TaskbarCreated`)، `AltGr+P` (نباید Pause بزند)، و `Log out / Shutdown` (`WM_QUERYENDSESSION`).
