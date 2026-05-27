use thiserror::Error;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("Received None from decoding")]
    InvalidDecoding,
    #[error("account state list had the {0} number of fields, expected 4")]
    IncorrectNumFields(usize),
    #[error("expected {field} to be 32 bytes, got {actual_len}")]
    InvalidFixedBytesLength {
        field: &'static str,
        actual_len: usize,
    },
    #[error("trailing bytes after account state")]
    TrailingBytes,
    #[error("RLP decode error: {0}")]
    Rlp(#[from] alloy_rlp::Error),
}
