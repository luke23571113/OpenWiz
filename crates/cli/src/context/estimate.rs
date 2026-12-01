//! The estimate: UTF-8 bytes divided by four, rounded up (#4895, CW2), and the
//! margin per agent family read from the margin file (#4901, CW7).
use super::report::{Margin, Margins, Tokens, TokensUnknown};

/// The report's `estimate.method`.
pub const METHOD: &str = "utf8-bytes-div-4-ceil";

/// Stub: CW2 returns the contract's estimate for `text`, the exact bytes the
/// agent loads for an item. Until then every count is `unknown`, never zero.
pub fn tokens(_text: &[u8]) -> Tokens {
    Tokens::Unknown {
        reason: TokensUnknown::NotRead,
    }
}

/// Both families stay `unmeasured` until the margin file
/// (`contracts/context-window.v1.margin.json`) holds a measured band.
pub fn margins() -> Margins {
    Margins {
        claude: Margin::Unmeasured,
        gpt: Margin::Unmeasured,
    }
}
