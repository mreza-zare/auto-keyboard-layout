pub fn is_exact_collision(en_zipf: Option<u16>, fa_zipf: Option<u16>) -> bool {
    en_zipf.is_some() && fa_zipf.is_some()
}
