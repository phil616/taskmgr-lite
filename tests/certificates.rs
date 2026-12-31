use base64::{Engine, engine::general_purpose::STANDARD};
use taskmgr_lite::{
    certificates::{MAX_FILE_SIZE, PublicFile},
    model::{CertKind, Validity},
    time::parse,
};

const X509: &[u8] = include_bytes!("fixtures/example.pem");
const PQ_CHAIN: &[u8] = include_bytes!("fixtures/ml-dsa-chain.pem");
const V4: &[u8] = include_bytes!("fixtures/gpg-v4.asc");
const V6: &[u8] = include_bytes!("fixtures/gpg-v6.asc");
const GPG: &[u8] = include_bytes!("fixtures/unlimited.gpg");

fn load(bytes: &[u8]) -> PublicFile {
    PublicFile::new("test.crt", bytes.to_vec()).unwrap()
}

#[test]
fn pem_der_and_multicert() {
    let der = STANDARD
        .decode(
            std::str::from_utf8(X509).unwrap().lines().filter(|s| !s.starts_with("---")).collect::<String>(),
        )
        .unwrap();
    let chain = load(&[X509, X509].concat());
    assert_eq!(chain.certificates().len(), 2);
    let single = load(&der);
    let cert = &single.certificates()[0];
    assert_eq!(cert.kind, CertKind::X509);
    assert_eq!(cert.common_name, "example.com");
    assert_eq!(cert.dns_names, ["example.com", "www.example.com"]);
    assert_eq!(cert.emails, ["ops@example.com"]);
    assert_eq!(cert.serial_number, "2A");
    assert_eq!(cert.fingerprint.len(), 64);
    assert_eq!(cert.fingerprint, chain.certificates()[0].fingerprint);
    assert_eq!(cert.algorithm, "ECDSA");
    assert_eq!(cert.validity(parse("2026-01-12").unwrap()), Validity::Future);
    assert_eq!(cert.validity(parse("2026-02-03 14:00").unwrap()), Validity::Expiring);
    assert_eq!(cert.validity(parse("2026-02-04 12:05:06").unwrap()), Validity::Expired);
    assert!(PublicFile::new("mixed.der", [der.as_slice(), &[0]].concat()).is_err());
}

#[test]
fn original_ml_dsa_chain() {
    let file = load(PQ_CHAIN);
    let certs = file.certificates();
    assert_eq!(certs.len(), 2);
    assert_eq!(certs[0].algorithm, "ML-DSA-44");
    assert_eq!(certs[1].algorithm, "ML-DSA-65");
    assert_eq!(certs[0].issuer, certs[1].subject);
    assert_eq!(certs[0].not_before, parse("2026-01-02T03:04:05Z").unwrap());
    assert_eq!(certs[0].expires_at, Some(parse("2030-01-02T03:04:05Z").unwrap()));
}

#[test]
fn gpg_signed_identities_and_expiry() {
    for (bytes, algo, len) in [(V4, "EdDSA", 40), (V6, "Ed25519", 64)] {
        let file = load(bytes);
        let cert = &file.certificates()[0];
        assert_eq!(cert.kind, CertKind::Gpg);
        assert_eq!(cert.common_name, "Alice");
        assert_eq!(cert.emails, ["alice@example.com"]);
        assert_eq!(cert.algorithm, algo);
        assert_eq!(cert.fingerprint.len(), len);
        assert_eq!(cert.not_before, parse("2026-02-03T04:05:06Z").unwrap());
        assert_eq!(cert.expires_at, Some(parse("2026-02-03T06:05:06Z").unwrap()));
    }
    let file = load(&[GPG, GPG].concat());
    assert_eq!(file.certificates().len(), 2);
    assert_eq!(file.certificates()[0].expires_at, None);
    assert_eq!(file.certificates()[0].common_name, "Bob");
}

#[test]
fn rejects_mixed_secret_truncated_and_oversized_files() {
    let private = b"-----BEGIN EC PRIVATE KEY-----\nAA==\n-----END EC PRIVATE KEY-----\n".as_slice();
    for input in [
        vec![],
        vec![1; MAX_FILE_SIZE + 1],
        b"not a certificate".to_vec(),
        private.to_vec(),
        [private, X509].concat(),
        [X509, private].concat(),
        [X509, b"extra"].concat(),
        [b"-----BEGIN CERTIFICATE-----\n", X509].concat(),
        [V4, b"extra"].concat(),
        [GPG, &[0xc5, 1, 0]].concat(),
        [GPG, &[0xc7, 1, 0]].concat(),
        [GPG, &[0, 1]].concat(),
        GPG[..GPG.len() - 1].to_vec(),
    ] {
        assert!(PublicFile::new("test", input).is_err());
    }
}
