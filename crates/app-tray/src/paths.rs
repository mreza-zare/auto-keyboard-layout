use core_types::Phase1Config;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub en_fst: PathBuf,
    pub fa_fst: PathBuf,
    pub tech_supplement: PathBuf,
    pub fa_supplement: PathBuf,
    pub bip39_en: PathBuf,
    pub config_json: PathBuf,
    pub exceptions_json: PathBuf,
    /// Optional metadata-only diagnostic log path (`%TEMP%\akl-diag.log`), enabled ONLY when
    /// `--diag` is passed explicitly. Never records raw keystrokes, words, or window titles.
    pub diag_log: Option<PathBuf>,
}

/// Returns `true` when `--diag` was passed explicitly on the command line.
pub fn diag_enabled_for(args: &[String]) -> bool {
    args.iter().any(|a| a == "--diag")
}

/// Returns `true` only in debug builds or when `--dev-data` is explicitly passed.
/// Release builds never fall back to an untrusted `./data/` directory in the current working dir.
pub fn allow_cwd_fallback_for(is_debug: bool, args: &[String]) -> bool {
    is_debug || args.iter().any(|a| a == "--dev-data")
}

fn has_required_fsts(dir: &Path) -> bool {
    dir.join("en.fst").is_file() && dir.join("fa.fst").is_file()
}

pub fn resolve_data_dir(exe_dir: &Path, cwd: &Path, allow_cwd_fallback: bool) -> PathBuf {
    let exe_data = exe_dir.join("data");
    if has_required_fsts(&exe_data) {
        return exe_data;
    }
    if allow_cwd_fallback {
        let cwd_data = cwd.join("data");
        if has_required_fsts(&cwd_data) {
            return cwd_data;
        }
    }
    exe_data
}

impl AppPaths {
    pub fn resolve(args: &[String]) -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let cwd = std::env::current_dir().unwrap_or_else(|_| exe_dir.clone());
        let allow_cwd = allow_cwd_fallback_for(cfg!(debug_assertions), args);
        let data_dir = resolve_data_dir(&exe_dir, &cwd, allow_cwd);

        let appdata_base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| exe_dir.clone());
        let appdata_dir = appdata_base.join("auto-keyboard-layout");

        let diag_log = diag_enabled_for(args).then(|| std::env::temp_dir().join("akl-diag.log"));

        Self {
            en_fst: data_dir.join("en.fst"),
            fa_fst: data_dir.join("fa.fst"),
            tech_supplement: data_dir.join("en_tech_supplement.tsv"),
            fa_supplement: data_dir.join("fa_modern_supplement.tsv"),
            bip39_en: data_dir.join("bip39_en.txt"),
            data_dir,
            config_json: appdata_dir.join("config.json"),
            exceptions_json: appdata_dir.join("exceptions.json"),
            diag_log,
        }
    }
}

fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, contents)?;
    fs::rename(&tmp, path)
}

/// Ensures `exceptions.json` exists with an empty JSON array `[]` before opening in an editor.
pub fn ensure_exceptions_file(path: &Path) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    write_atomic(path, b"[]\n")
}

pub fn load_config(path: &Path) -> Phase1Config {
    let Ok(raw) = fs::read_to_string(path) else {
        return Phase1Config::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_config_atomic(path: &Path, cfg: &Phase1Config) -> io::Result<()> {
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    write_atomic(path, json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("akl_paths_{tag}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_resolve_data_dir_restricts_cwd_fallback_to_debug_or_dev_flag() {
        let root = make_temp_dir("cwd_guard");
        let exe_dir = root.join("downloads");
        let cwd_dir = root.join("repo");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::create_dir_all(cwd_dir.join("data")).unwrap();
        fs::write(cwd_dir.join("data/en.fst"), b"stub").unwrap();
        fs::write(cwd_dir.join("data/fa.fst"), b"stub").unwrap();

        // Release mode without --dev-data MUST ignore ./data/ in CWD!
        assert!(!allow_cwd_fallback_for(false, &[]));
        assert!(!diag_enabled_for(&[]));
        assert!(diag_enabled_for(&["--diag".to_owned()]));
        assert_eq!(
            resolve_data_dir(&exe_dir, &cwd_dir, allow_cwd_fallback_for(false, &[])),
            exe_dir.join("data")
        );

        // Release mode WITH explicit --dev-data allows CWD fallback when <exe_dir>/data lacks FSTs.
        let dev_args = vec!["--dev-data".to_owned()];
        assert!(allow_cwd_fallback_for(false, &dev_args));
        assert_eq!(
            resolve_data_dir(&exe_dir, &cwd_dir, allow_cwd_fallback_for(false, &dev_args)),
            cwd_dir.join("data")
        );

        // Debug mode allows CWD fallback when <exe_dir>/data lacks FSTs.
        assert!(allow_cwd_fallback_for(true, &[]));
        assert_eq!(
            resolve_data_dir(&exe_dir, &cwd_dir, allow_cwd_fallback_for(true, &[])),
            cwd_dir.join("data")
        );

        // When <exe_dir>/data HAS en.fst and fa.fst, it always wins over CWD.
        fs::create_dir_all(exe_dir.join("data")).unwrap();
        fs::write(exe_dir.join("data/en.fst"), b"exe").unwrap();
        fs::write(exe_dir.join("data/fa.fst"), b"exe").unwrap();
        assert_eq!(
            resolve_data_dir(&exe_dir, &cwd_dir, true),
            exe_dir.join("data")
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_ensure_exceptions_file_creates_empty_json_array() {
        let root = make_temp_dir("exceptions");
        let path = root.join("nested/exceptions.json");
        ensure_exceptions_file(&path).expect("create exceptions.json");
        let raw = fs::read_to_string(&path).expect("read exceptions.json");
        assert_eq!(raw.trim(), "[]");
        fs::write(&path, "[\"docker\"]\n").unwrap();
        ensure_exceptions_file(&path).expect("must not overwrite existing file");
        assert_eq!(fs::read_to_string(&path).unwrap().trim(), "[\"docker\"]");
        let _ = fs::remove_dir_all(&root);
    }
}
