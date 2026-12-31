//! Parse the entire attachment before inserting any bytes into SQLite. We only
//! extract public metadata. X.509 trust chain validation is outside this app.
use std::{io::Read, path::Path};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{TimeDelta, Utc};
use pgp::{
    armor::{Dearmor, DearmorOptions},
    composed::{Deserializable, SignedPublicKey},
    crypto::public_key::PublicKeyAlgorithm,
    packet::PacketHeader,
    types::{KeyDetails, KeyVersion, PacketLength, Tag},
};
use sha2::{Digest, Sha256};
use x509_parser::{extensions::GeneralName, parse_x509_certificate};

use crate::{
    model::{Attachment, CertKind, Certificate, Id},
    time::Instant,
};

pub const MAX_FILE_SIZE: usize = 4 * 1024 * 1024;
const PRIVATE: &str = "只接受公钥证书，不能导入私钥或包含私钥的文件";

pub struct PublicFile {
    pub(crate) meta: Attachment,
    pub(crate) content: Vec<u8>,
    pub(crate) certificates: Vec<Certificate>,
}

impl PublicFile {
    pub fn read(path: &Path) -> Result<Self> {
        ensure!(path.is_file(), "请选择有效的证书文件");
        let name = path.file_name().and_then(|n| n.to_str()).context("文件名无效")?;
        let mut content = Vec::new();
        std::fs::File::open(path)?.take(MAX_FILE_SIZE as u64 + 1).read_to_end(&mut content)?;
        Self::new(name, content)
    }

    pub fn new(filename: &str, content: Vec<u8>) -> Result<Self> {
        let id = Id::new_v4();
        let certificates = parse(id, &content)?;
        let meta = Attachment {
            id,
            filename: filename_only(filename)?.to_string(),
            content_type: "application/octet-stream".into(),
            size: content.len() as u64,
            created_at: Utc::now(),
        };
        Ok(Self { meta, content, certificates })
    }

    pub fn certificates(&self) -> &[Certificate] {
        &self.certificates
    }
}

pub(crate) fn filename_only(filename: &str) -> Result<&str> {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or_default();
    ensure!(
        !matches!(name.trim(), "" | "." | "..")
            && !name.chars().any(char::is_control)
            && name.chars().count() <= 255
            && !name.contains(':'),
        "证书文件名无效或超过 255 个字符"
    );
    Ok(name)
}

pub(crate) fn parse(id: Id, bytes: &[u8]) -> Result<Vec<Certificate>> {
    ensure!((1..=MAX_FILE_SIZE).contains(&bytes.len()), "证书文件不能为空或超过 4 MiB");
    let trimmed = bytes.trim_ascii();
    if trimmed.starts_with(b"-----BEGIN") {
        let text = std::str::from_utf8(trimmed).context("无法读取证书文本")?;
        ensure!(!text.contains("PRIVATE KEY-----"), PRIVATE);
        if text.starts_with("-----BEGIN PGP PUBLIC KEY BLOCK-----") {
            ensure!(
                text.matches("-----BEGIN").count() == 1
                    && text.matches("-----END").count() == 1
                    && text.ends_with("-----END PGP PUBLIC KEY BLOCK-----"),
                "请导入一个完整的 GPG 公钥块"
            );
            let mut decoder = Dearmor::with_options(
                trimmed,
                DearmorOptions::new().set_limit(MAX_FILE_SIZE).enable_crc24_check(),
            );
            let mut data = Vec::new();
            decoder.read_to_end(&mut data).context("GPG 公钥格式错误")?;
            return pgp_keys(id, &data);
        }
        return pem_chain(id, text);
    }
    if bytes[0] == 0x30 {
        return der_chain(id, bytes);
    }
    pgp_keys(id, bytes)
}

fn pem_chain(id: Id, mut remaining: &str) -> Result<Vec<Certificate>> {
    let mut out = Vec::new();
    while !remaining.is_empty() {
        remaining = remaining
            .strip_prefix("-----BEGIN CERTIFICATE-----")
            .context("PEM 只能包含完整的 CERTIFICATE 证书块")?;
        let (data, rest) = remaining.split_once("-----END CERTIFICATE-----").context("PEM 证书不完整")?;
        let data: Vec<u8> = data.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let der = STANDARD.decode(data).context("PEM 证书格式错误")?;
        out.extend(der_chain(id, &der)?);
        remaining = rest.trim();
    }
    Ok(out)
}

fn instant(seconds: i64) -> Result<Instant> {
    Instant::from_timestamp(seconds, 0).context("证书时间超出有效范围")
}

fn der_chain(id: Id, mut remaining: &[u8]) -> Result<Vec<Certificate>> {
    let mut out = Vec::new();
    while !remaining.is_empty() {
        let (rest, cert) = parse_x509_certificate(remaining)
            .map_err(|_| anyhow::anyhow!("无效的 X.509 证书或包含多余数据"))?;
        let mut dns_names = Vec::new();
        let mut emails = Vec::new();
        if let Some(alt) = cert.subject_alternative_name()? {
            for name in &alt.value.general_names {
                match name {
                    GeneralName::DNSName(s) => dns_names.push((*s).to_owned()),
                    GeneralName::RFC822Name(s) => emails.push((*s).to_owned()),
                    _ => (),
                }
            }
        }
        let oid = cert.public_key().algorithm.algorithm.to_id_string();
        out.push(Certificate {
            id: Id::new_v4(),
            attachment_id: id,
            kind: CertKind::X509,
            common_name: cert
                .subject()
                .iter_common_name()
                .find_map(|v| v.as_str().ok())
                .unwrap_or_default()
                .to_owned(),
            subject: cert.subject().to_string(),
            issuer: cert.issuer().to_string(),
            serial_number: cert.serial.to_str_radix(16).to_uppercase(),
            fingerprint: hex(&Sha256::digest(cert.as_raw())),
            algorithm: algorithm(&oid).to_string(),
            dns_names,
            emails,
            user_ids: vec![],
            not_before: instant(cert.validity().not_before.timestamp())?,
            expires_at: Some(instant(cert.validity().not_after.timestamp())?),
            revoked: false,
            countdown_unit_id: None,
        });
        remaining = rest;
    }
    ensure!(!out.is_empty(), "证书内容为空");
    Ok(out)
}

fn algorithm(oid: &str) -> &str {
    const NIST: [&str; 15] = [
        "ML-DSA-44",
        "ML-DSA-65",
        "ML-DSA-87",
        "SLH-DSA-SHA2-128s",
        "SLH-DSA-SHA2-128f",
        "SLH-DSA-SHA2-192s",
        "SLH-DSA-SHA2-192f",
        "SLH-DSA-SHA2-256s",
        "SLH-DSA-SHA2-256f",
        "SLH-DSA-SHAKE-128s",
        "SLH-DSA-SHAKE-128f",
        "SLH-DSA-SHAKE-192s",
        "SLH-DSA-SHAKE-192f",
        "SLH-DSA-SHAKE-256s",
        "SLH-DSA-SHAKE-256f",
    ];
    match oid {
        "1.2.840.113549.1.1.1" => "RSA",
        "1.2.840.10045.2.1" => "ECDSA",
        "1.2.840.10040.4.1" => "DSA",
        "1.3.101.112" => "Ed25519",
        "1.3.101.113" => "Ed448",
        other => other
            .strip_prefix("2.16.840.1.101.3.4.3.")
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| n.checked_sub(17))
            .and_then(|n| NIST.get(n).copied())
            .unwrap_or(other),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

// Check *all* packet tags (including trailing packets) before constructing a
// public-key parser. In particular, never ask it to decode a secret packet.
fn pgp_keys(id: Id, bytes: &[u8]) -> Result<Vec<Certificate>> {
    let mut remaining = bytes;
    let mut count = 0;
    while !remaining.is_empty() {
        let header = PacketHeader::try_from_reader(&mut remaining).context("无效的 X.509 或 GPG 公钥证书")?;
        match header.tag() {
            Tag::SecretKey | Tag::SecretSubkey => bail!(PRIVATE),
            Tag::PublicKey => count += 1,
            Tag::UserId
            | Tag::UserAttribute
            | Tag::Signature
            | Tag::PublicSubkey
            | Tag::Marker
            | Tag::Trust
            | Tag::Padding => (),
            _ => bail!("GPG 文件包含非公钥证书数据"),
        }
        let PacketLength::Fixed(len) = header.packet_length() else {
            bail!("GPG 证书数据包长度无效");
        };
        remaining = remaining.get(len as usize..).context("GPG 公钥数据包不完整")?;
    }
    ensure!(count > 0, "文件中没有 GPG 公钥");
    let mut out = Vec::new();
    for key in SignedPublicKey::from_bytes_many(bytes)? {
        out.push(pgp_metadata(id, key.context("GPG 公钥解析失败")?)?);
    }
    ensure!(out.len() == count, "GPG 公钥数据不完整");
    Ok(out)
}

fn pgp_metadata(id: Id, key: SignedPublicKey) -> Result<Certificate> {
    let primary = &key.primary_key;
    let direct = key
        .details
        .direct_signatures
        .iter()
        .filter(|sig| sig.verify_key(primary).is_ok())
        .max_by_key(|sig| sig.created());
    let mut users = Vec::new();
    for user in &key.details.users {
        if let Some(sig) = user
            .signatures
            .iter()
            .filter(|sig| sig.verify_certification(primary, Tag::UserId, &user.id).is_ok())
            .max_by_key(|sig| sig.created())
        {
            users.push((String::from_utf8_lossy(user.id.id()).into_owned(), sig));
        }
    }
    let preferred = users.iter().max_by_key(|(_, sig)| (sig.is_primary(), sig.created()));
    let signature =
        if key.version() == KeyVersion::V6 { direct } else { preferred.map(|(_, sig)| *sig).or(direct) }
            .context("GPG 主公钥缺少有效的自签名")?;
    let revoked = key.details.revocation_signatures.iter().any(|sig| sig.verify_key(primary).is_ok());
    let subject = preferred.map(|(s, _)| s.clone()).unwrap_or_default();
    let common_name = subject.split(['<', '(']).next().unwrap_or_default().trim().to_string();
    let mut user_ids: Vec<_> = users.into_iter().map(|(uid, _)| uid).collect();
    user_ids.sort();
    let mut emails: Vec<_> = user_ids
        .iter()
        .filter_map(|uid| {
            let email = uid
                .split_once('<')
                .and_then(|(_, tail)| tail.split_once('>'))
                .map(|(addr, _)| addr)
                .unwrap_or(uid)
                .trim();
            (email.contains('@') && !email.contains(' ')).then(|| email.to_string())
        })
        .collect();
    emails.sort();
    let not_before = instant(primary.created_at().as_secs().into())?;
    let expires_at = signature
        .key_expiration_time()
        .and_then(|d| d.as_secs())
        .map(|n| not_before + TimeDelta::seconds(n.into()));
    let algorithm = match primary.algorithm() {
        PublicKeyAlgorithm::EdDSALegacy => "EdDSA".into(),
        PublicKeyAlgorithm::RSASign | PublicKeyAlgorithm::RSAEncrypt => "RSA".into(),
        other => format!("{other:?}"),
    };
    Ok(Certificate {
        id: Id::new_v4(),
        attachment_id: id,
        kind: CertKind::Gpg,
        common_name,
        subject,
        issuer: String::new(),
        serial_number: hex(primary.legacy_key_id().as_ref()),
        fingerprint: hex(primary.fingerprint().as_bytes()),
        algorithm,
        dns_names: vec![],
        emails,
        user_ids,
        not_before,
        expires_at,
        revoked,
        countdown_unit_id: None,
    })
}
