//! The publisher signs the exact checksum line, including the canonical versioned
//! filename. The embedded SPKI is independent of GitHub's release metadata.
use super::Version;
use windows::Security::Cryptography::{
    Core::{
        AsymmetricAlgorithmNames, AsymmetricKeyAlgorithmProvider, CryptographicEngine,
        CryptographicPublicKeyBlobType,
    },
    CryptographicBuffer,
};

const PUBLIC_KEY: &[u8] = include_bytes!("publisher.der");
pub(super) const SIZE: u64 = 64;

fn verify_bytes(data: &[u8], signature: &[u8]) -> windows::core::Result<bool> {
    if signature.len() != SIZE as usize {
        return Ok(false);
    }
    let algorithm = AsymmetricKeyAlgorithmProvider::OpenAlgorithm(
        &AsymmetricAlgorithmNames::EcdsaP256Sha256()?,
    )?;
    let buffer = CryptographicBuffer::CreateFromByteArray;
    let key = algorithm.ImportPublicKeyWithBlobType(
        &buffer(PUBLIC_KEY)?,
        CryptographicPublicKeyBlobType::X509SubjectPublicKeyInfo,
    )?;
    CryptographicEngine::VerifySignature(&key, &buffer(data)?, &buffer(signature)?)
}

pub(super) fn verify(version: Version, digest: &str, signature: &[u8]) -> Result<(), &'static str> {
    let line = format!("{digest}  Windows-Island-v{version}-windows-x64.zip\n");
    if verify_bytes(line.as_bytes(), signature).unwrap_or(false) {
        Ok(())
    } else {
        Err("Release signature could not be verified")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publisher_signature_binds_the_archive_name_and_digest() {
        let signed = include_bytes!("zero-test.sig");
        let digest = "00".repeat(32);
        assert!(verify(Version(0, 0, 0), &digest, signed).is_ok());
        assert!(verify(Version(0, 0, 1), &digest, signed).is_err());
        assert!(verify(Version(0, 0, 0), &"01".repeat(32), signed).is_err());
    }

    #[test]
    fn pinned_publisher_accepts_only_the_signed_bytes() {
        let message = b"Windows Island offline signature self-test v1";
        let signed = include_bytes!("publisher-test.sig");
        assert!(verify_bytes(message, signed).unwrap());
        assert!(!verify_bytes(b"different", signed).unwrap_or(false));
        assert!(!verify_bytes(message, &signed[..63]).unwrap());
        let mut changed = *signed;
        changed[0] ^= 1;
        assert!(!verify_bytes(message, &changed).unwrap_or(false));
        assert!(verify(Version(1, 2, 3), &"00".repeat(32), signed).is_err());
    }
}
