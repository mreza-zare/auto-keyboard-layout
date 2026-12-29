use std::env;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use detect::build_fst_from_tsv;

#[test]
fn test_build_fst_from_tsv_allows_bare_relative_output_filename() {
    let orig = env::current_dir().expect("cwd");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = env::temp_dir().join(format!("akl_detect_bare_path_{nonce}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    fs::write(dir.join("en.tsv"), "hello\t6500\n").expect("write tsv");
    env::set_current_dir(&dir).expect("chdir temp dir");

    let res = build_fst_from_tsv(Path::new("en.tsv"), Path::new("en.fst"));

    env::set_current_dir(&orig).expect("restore cwd");
    let exists = dir.join("en.fst").is_file();
    let _ = fs::remove_dir_all(&dir);

    assert!(res.is_ok(), "bare fst output failed: {res:?}");
    assert_eq!(res.unwrap(), 1);
    assert!(exists);
}
