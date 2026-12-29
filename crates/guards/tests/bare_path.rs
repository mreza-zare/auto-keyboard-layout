use std::env;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use guards::ExceptionStore;

#[test]
fn test_save_to_path_allows_bare_relative_filename() {
    let orig = env::current_dir().expect("cwd");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = env::temp_dir().join(format!("akl_guards_bare_path_{nonce}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    env::set_current_dir(&dir).expect("chdir temp dir");

    let mut store = ExceptionStore::new();
    store.add_manual("docker");
    let res = store.save_to_path(Path::new("exceptions.json"));

    env::set_current_dir(&orig).expect("restore cwd");
    let loaded_ok = res.is_ok()
        && ExceptionStore::load_from_path(&dir.join("exceptions.json"))
            .map(|s| s.contains_normalized("docker"))
            .unwrap_or(false);
    let _ = fs::remove_dir_all(&dir);

    assert!(res.is_ok(), "bare filename save failed: {res:?}");
    assert!(loaded_ok, "saved bare filename could not be reloaded");
}
