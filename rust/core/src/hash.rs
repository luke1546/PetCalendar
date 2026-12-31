//! SHA-256, as Windows provides it.
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

/// Lowercase hexadecimal.
pub fn sha256(bytes: &[u8]) -> String {
    let mut hash = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) };
    assert!(status.is_ok(), "Windows did not provide SHA-256");
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn a_known_hash() {
    assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}
