//! Verificação de certificados TLS do Yasmin OS.
//!
//! O `CertVerifier` do embedded-tls valida assinaturas da cadeia, validade e
//! hostname, mas (na 0.19) **não** confere `basicConstraints`, aceita apenas uma
//! raiz e exige uma ordem fixa. Este módulo fecha essas lacunas:
//!   1. Toda entrada da cadeia exceto a folha precisa ser uma CA (`basicConstraints cA=TRUE`).
//!      Sem isso, qualquer dono de um certificado válido para `evil.com` poderia
//!      assinar um certificado falso para `github.com` com a chave da própria folha.
//!   2. A raiz confiável é escolhida entre várias embutidas, comparando o DN do
//!      emissor do último certificado enviado com o DN do sujeito de cada raiz.
//!   3. A verificação de assinaturas/validade/hostname é delegada ao `CertVerifier`.
//!
//! Este arquivo não depende do kernel (só `core`/`alloc`/`embedded-tls`), então
//! também é compilado pelo teste de host em `tools/tls-host-test`.

use alloc::boxed::Box;
use alloc::string::String;
use embedded_tls::blocking::{
    Certificate, CertificateEntryRef, CertificateRef, CertificateVerifyRef, CryptoProvider,
    TlsCipherSuite, TlsClock, TlsError, TlsVerifier,
};
use embedded_tls::pki::CertVerifier;
use embedded_tls::CryptoRngCore;

/// Espaço reservado para a cadeia guardada entre `verify_certificate` e `verify_signature`.
const CERT_STORE: usize = 12 * 1024;

// ---------------------------------------------------------------- DER mínimo

struct Tlv<'a> {
    tag: u8,
    /// Conteúdo (sem cabeçalho).
    value: &'a [u8],
    /// TLV completo (cabeçalho + conteúdo).
    raw: &'a [u8],
    /// Bytes restantes após este TLV.
    rest: &'a [u8],
}

fn read_tlv(buf: &[u8]) -> Option<Tlv<'_>> {
    let tag = *buf.first()?;
    if tag & 0x1F == 0x1F {
        return None; // tags multi-byte não aparecem em X.509 comum
    }
    let first = *buf.get(1)?;
    let (len, hdr) = if first & 0x80 == 0 {
        (first as usize, 2)
    } else {
        let n = (first & 0x7F) as usize;
        if n == 0 || n > 4 {
            return None;
        }
        let mut len = 0usize;
        for i in 0..n {
            len = (len << 8) | *buf.get(2 + i)? as usize;
        }
        (len, 2 + n)
    };
    let end = hdr.checked_add(len)?;
    if end > buf.len() {
        return None;
    }
    Some(Tlv { tag, value: &buf[hdr..end], raw: &buf[..end], rest: &buf[end..] })
}

fn expect(buf: &[u8], tag: u8) -> Option<Tlv<'_>> {
    let t = read_tlv(buf)?;
    (t.tag == tag).then_some(t)
}

/// Campos do TBSCertificate que interessam aqui.
struct TbsInfo<'a> {
    issuer: &'a [u8],
    subject: &'a [u8],
    extensions: Option<&'a [u8]>,
}

fn parse_tbs(cert_der: &[u8]) -> Option<TbsInfo<'_>> {
    let cert = expect(cert_der, 0x30)?; // Certificate
    let tbs = expect(cert.value, 0x30)?; // TBSCertificate
    let mut p = tbs.value;
    if p.first() == Some(&0xA0) {
        p = read_tlv(p)?.rest; // [0] version
    }
    p = expect(p, 0x02)?.rest; // serialNumber
    p = expect(p, 0x30)?.rest; // signature AlgorithmIdentifier
    let issuer = expect(p, 0x30)?;
    p = issuer.rest;
    p = expect(p, 0x30)?.rest; // validity
    let subject = expect(p, 0x30)?;
    p = subject.rest;
    p = expect(p, 0x30)?.rest; // subjectPublicKeyInfo
    let mut extensions = None;
    while let Some(t) = read_tlv(p) {
        if t.tag == 0xA3 {
            extensions = Some(expect(t.value, 0x30)?.value);
        }
        p = t.rest;
    }
    Some(TbsInfo { issuer: issuer.raw, subject: subject.raw, extensions })
}

/// OID 2.5.29.19 (basicConstraints) codificado.
const OID_BASIC_CONSTRAINTS: &[u8] = &[0x55, 0x1D, 0x13];
const OID_KEY_USAGE: &[u8] = &[0x55, 0x1D, 0x0F];

fn extension_value<'a>(cert_der: &'a [u8], wanted_oid: &[u8]) -> Option<&'a [u8]> {
    let info = parse_tbs(cert_der)?;
    let mut exts = info.extensions?;
    while let Some(ext) = read_tlv(exts) {
        if ext.tag != 0x30 { return None; }
        exts = ext.rest;
        let oid = expect(ext.value, 0x06)?;
        let mut value = oid.rest;
        if value.first() == Some(&0x01) {
            value = read_tlv(value)?.rest;
        }
        let octets = expect(value, 0x04)?;
        if oid.value == wanted_oid {
            if !octets.rest.is_empty() { return None; }
            return Some(octets.value);
        }
    }
    None
}

/// `true` se o certificado declara `basicConstraints cA=TRUE`.
fn is_ca(cert_der: &[u8]) -> bool {
    let Some(raw) = extension_value(cert_der, OID_BASIC_CONSTRAINTS) else { return false; };
    let Some(seq) = expect(raw, 0x30) else { return false; };
    let Some(first) = read_tlv(seq.value) else { return false; };
    first.tag == 0x01 && first.value == [0xFF]
}

/// CAs que assinam certificados precisam declarar keyCertSign no KeyUsage.
fn can_sign_certificates(cert_der: &[u8]) -> bool {
    let Some(raw) = extension_value(cert_der, OID_KEY_USAGE) else { return false; };
    let Some(bits) = expect(raw, 0x03) else { return false; };
    bits.rest.is_empty() && bits.value.len() >= 2 && bits.value[0] <= 7 && (bits.value[1] & 0x04) != 0
}

// ------------------------------------------------------------- Verificador

pub struct YasminVerifier<CS: TlsCipherSuite, Clock: TlsClock> {
    roots: &'static [&'static [u8]],
    host: Option<String>,
    inner: Option<Box<CertVerifier<'static, CS, Clock, CERT_STORE>>>,
}

impl<CS: TlsCipherSuite, Clock: TlsClock> YasminVerifier<CS, Clock> {
    pub fn new(roots: &'static [&'static [u8]]) -> Self {
        Self { roots, host: None, inner: None }
    }

    fn pick_root(&self, last: &[u8]) -> Option<&'static [u8]> {
        let last = parse_tbs(last)?;
        // Servidor enviou a própria raiz: casa pelo sujeito. Senão, pelo emissor.
        self.roots
            .iter()
            .copied()
            .find(|r| is_ca(r) && can_sign_certificates(r)
                && parse_tbs(r).is_some_and(|ri| ri.subject == last.subject))
            .or_else(|| {
                self.roots
                    .iter()
                    .copied()
                    .find(|r| is_ca(r) && can_sign_certificates(r)
                        && parse_tbs(r).is_some_and(|ri| ri.subject == last.issuer))
            })
    }
}

/// Parses a DER UTCTime/GeneralizedTime prefix into a 4-digit year for X.509 validity checks.
#[allow(dead_code)]
fn parse_asn1_year(t: &Tlv<'_>) -> Option<u16> {
    let s = core::str::from_utf8(t.value).ok()?;
    match t.tag {
        0x17 if s.len() >= 2 => {
            let yy: u16 = s[..2].parse().ok()?;
            Some(if yy >= 50 { 1900 + yy } else { 2000 + yy })
        }
        0x18 if s.len() >= 4 => s[..4].parse().ok(),
        _ => None,
    }
}

/// Checks whether a certificate's X.509 validity window includes `current_year`.
#[allow(dead_code)]
pub fn check_cert_year_window(cert_der: &[u8], current_year: u16) -> bool {
    let Some(cert) = expect(cert_der, 0x30) else { return false; };
    let Some(tbs) = expect(cert.value, 0x30) else { return false; };
    let mut p = tbs.value;
    if p.first() == Some(&0xA0) {
        let Some(v) = read_tlv(p) else { return false; };
        p = v.rest;
    }
    let Some(serial) = expect(p, 0x02) else { return false; };
    let Some(sig) = expect(serial.rest, 0x30) else { return false; };
    let Some(issuer) = expect(sig.rest, 0x30) else { return false; };
    let Some(validity) = expect(issuer.rest, 0x30) else { return false; };
    let Some(not_before) = read_tlv(validity.value) else { return false; };
    let Some(not_after) = read_tlv(not_before.rest) else { return false; };
    let (Some(y_start), Some(y_end)) = (parse_asn1_year(&not_before), parse_asn1_year(&not_after)) else {
        return false;
    };
    current_year >= y_start && current_year <= y_end
}

static REVOKED_CERT_SHA256: spin::Mutex<alloc::vec::Vec<[u8; 32]>> = spin::Mutex::new(alloc::vec::Vec::new());

/// Add a certificate DER SHA-256 fingerprint to the runtime revocation denylist.
#[allow(dead_code)]
pub fn revoke_cert_sha256(hash: [u8; 32]) {
    let mut list = REVOKED_CERT_SHA256.lock();
    if list.len() < 128 && !list.contains(&hash) {
        list.push(hash);
    }
}

fn is_cert_revoked(der: &[u8]) -> bool {
    let list = REVOKED_CERT_SHA256.lock();
    if list.is_empty() {
        return false;
    }
    let digest = <sha2::Sha256 as sha2::Digest>::digest(der);
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&digest);
    list.contains(&arr)
}

impl<CS: TlsCipherSuite, Clock: TlsClock> TlsVerifier<CS> for YasminVerifier<CS, Clock> {
    fn set_hostname_verification(&mut self, hostname: &str) -> Result<(), TlsError> {
        self.host = Some(String::from(hostname));
        Ok(())
    }

    fn verify_certificate(
        &mut self,
        transcript: &CS::Hash,
        cert: CertificateRef,
    ) -> Result<(), TlsError> {
        // Sem hostname não há como amarrar o certificado ao servidor pedido.
        let host = self.host.clone().ok_or(TlsError::InvalidCertificate)?;
        if cert.entries.is_empty() || cert.entries.len() > 16 {
            return Err(TlsError::InvalidCertificate);
        }
        let mut ders: [&[u8]; 16] = [&[]; 16];
        for (i, e) in cert.entries.iter().enumerate() {
            match e {
                CertificateEntryRef::X509(d) => ders[i] = d,
                _ => return Err(TlsError::InvalidCertificate),
            }
        }
        let n = cert.entries.len();
        // Rejeita qualquer certificado revogado na denylist SHA-256.
        if ders[..n].iter().any(|d| is_cert_revoked(d)) {
            crate::subsystems::audit::record("TLS", 0, "Certificado revogado rejeitado");
            return Err(TlsError::InvalidCertificate);
        }
        // Todo certificado acima da folha precisa ser CA.
        if ders[1..n].iter().any(|d| !is_ca(d) || !can_sign_certificates(d)) {
            return Err(TlsError::InvalidCertificate);
        }
        let root = self.pick_root(ders[n - 1]).ok_or(TlsError::InvalidCertificate)?;
        let mut v: Box<CertVerifier<'static, CS, Clock, CERT_STORE>> =
            Box::new(CertVerifier::new(Certificate::X509(root)));
        v.set_hostname_verification(&host)?;
        v.verify_certificate(transcript, cert)?;
        self.inner = Some(v);
        Ok(())
    }

    fn verify_signature(&mut self, verify: CertificateVerifyRef) -> Result<(), TlsError> {
        self.inner
            .as_mut()
            .ok_or(TlsError::InvalidCertificate)?
            .verify_signature(verify)
    }
}

/// Provider TLS que usa o verificador acima e um RNG fornecido.
pub struct VerifyingProvider<CS: TlsCipherSuite, Clock: TlsClock, R: CryptoRngCore> {
    rng: R,
    verifier: YasminVerifier<CS, Clock>,
}

impl<CS: TlsCipherSuite, Clock: TlsClock, R: CryptoRngCore> VerifyingProvider<CS, Clock, R> {
    pub fn new(rng: R, roots: &'static [&'static [u8]]) -> Self {
        Self { rng, verifier: YasminVerifier::new(roots) }
    }
}

impl<CS: TlsCipherSuite, Clock: TlsClock, R: CryptoRngCore> CryptoProvider
    for VerifyingProvider<CS, Clock, R>
{
    type CipherSuite = CS;
    type Signature = &'static [u8];

    fn rng(&mut self) -> impl CryptoRngCore {
        &mut self.rng
    }

    fn verifier(&mut self) -> Result<&mut impl TlsVerifier<CS>, TlsError> {
        Ok(&mut self.verifier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tlv_long_form() {
        let buf = [0x30, 0x81, 0x02, 0xAA, 0xBB, 0xCC];
        let t = read_tlv(&buf).unwrap();
        assert_eq!(t.value, &[0xAA, 0xBB]);
        assert_eq!(t.rest, &[0xCC]);
    }

    #[test]
    fn tlv_truncated_is_rejected() {
        assert!(read_tlv(&[0x30, 0x05, 0x00]).is_none());
        assert!(read_tlv(&[0x30, 0x85, 0, 0, 0, 0, 1]).is_none());
    }
}
