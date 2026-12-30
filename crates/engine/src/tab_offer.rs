use core_types::{DeleteSpan, Lang};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub const TAB_OFFER_TTL_MS: u64 = 3500;

#[derive(Debug, Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct TabOffer {
    pub replacement: String,
    #[zeroize(skip)]
    pub target_lang: Lang,
    #[zeroize(skip)]
    pub span: DeleteSpan,
    pub trailing_space: bool,
    pub target_hkl: isize,
    pub created_at_ms: u64,
    pub ttl_ms: u64,
}

impl TabOffer {
    pub fn new(
        replacement: String,
        target_lang: Lang,
        span: DeleteSpan,
        trailing_space: bool,
        target_hkl: isize,
        created_at_ms: u64,
    ) -> Self {
        Self {
            replacement,
            target_lang,
            span,
            trailing_space,
            target_hkl,
            created_at_ms,
            ttl_ms: TAB_OFFER_TTL_MS,
        }
    }

    #[inline]
    pub fn is_expired(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.created_at_ms) >= self.ttl_ms
    }
}
