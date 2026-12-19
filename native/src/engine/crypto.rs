//! HAP TLV8, HKDF and SRP-6a primitives.
use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit,
    aead::{Aead, Payload},
};
use hkdf::Hkdf;
use num_bigint::BigUint;
use rand::RngCore;
use sha2::{Digest, Sha512};
use std::collections::BTreeMap;
pub type Tlv = BTreeMap<u8, Vec<u8>>;
pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b
}
pub fn tlv(values: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (tag, v) in values {
        for part in v.chunks(255) {
            out.extend([*tag, part.len() as u8]);
            out.extend(part)
        }
    }
    out
}
pub fn untlv(bytes: &[u8]) -> Result<Tlv, String> {
    let mut result = Tlv::new();
    let mut pos = 0;
    while pos < bytes.len() {
        if pos + 2 > bytes.len() {
            return Err(crate::tr!("인증 응답 형식 오류").into());
        }
        let tag = bytes[pos];
        let len = bytes[pos + 1] as usize;
        pos += 2;
        if pos + len > bytes.len() {
            return Err(crate::tr!("인증 응답 길이 오류").into());
        }
        result
            .entry(tag)
            .or_default()
            .extend(&bytes[pos..pos + len]);
        pos += len;
    }
    if result.contains_key(&7) {
        return Err(
            crate::tr!("TV 인증에 실패했습니다. PIN과 TV AirPlay 설정을 확인하세요.").into(),
        );
    }
    Ok(result)
}
pub fn field(map: &Tlv, tag: u8) -> Result<&[u8], String> {
    map.get(&tag)
        .map(Vec::as_slice)
        .ok_or_else(|| crate::tr!("TV 인증 응답에 필수 항목이 없습니다.").into())
}
pub fn hkdf(secret: &[u8], salt: &str, info: &str) -> [u8; 32] {
    let mut out = [0; 32];
    Hkdf::<Sha512>::new(Some(salt.as_bytes()), secret)
        .expand(info.as_bytes(), &mut out)
        .expect("fixed HKDF length");
    out
}
pub fn encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    data: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, String> {
    ChaCha20Poly1305::new(key.into())
        .encrypt(nonce.into(), Payload { msg: data, aad })
        .map_err(|_| crate::tr!("암호화 실패").into())
}
pub fn decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    data: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, String> {
    ChaCha20Poly1305::new(key.into())
        .decrypt(nonce.into(), Payload { msg: data, aad })
        .map_err(|_| crate::tr!("TV 인증 서명 또는 암호화 응답이 올바르지 않습니다.").into())
}
pub fn nonce(label: &[u8]) -> [u8; 12] {
    let mut out = [0; 12];
    out[4..].copy_from_slice(label);
    out
}
pub fn counter_nonce(counter: u64) -> [u8; 12] {
    let mut n = [0; 12];
    n[4..].copy_from_slice(&counter.to_le_bytes());
    n
}
fn hash(parts: &[&[u8]]) -> Vec<u8> {
    let mut h = Sha512::new();
    for p in parts {
        h.update(p)
    }
    h.finalize().to_vec()
}
fn number(bytes: &[u8]) -> BigUint {
    BigUint::from_bytes_be(bytes)
}
fn pad(n: &BigUint) -> Vec<u8> {
    let b = n.to_bytes_be();
    let mut out = vec![0; 384 - b.len()];
    out.extend(b);
    out
}
pub struct Srp {
    pub public: Vec<u8>,
    pub proof: Vec<u8>,
    pub server_proof: Vec<u8>,
    pub key: Vec<u8>,
}
impl Srp {
    pub fn new(private: &[u8], salt: &[u8], server: &[u8], pin: &str) -> Result<Self, String> {
        // Reject untrusted encodings before allocating a BigUint or padding it.
        if server.is_empty() || server.len() > 384 {
            return Err(crate::tr!("올바르지 않은 SRP 공개키").into());
        }
        let n = BigUint::parse_bytes(include_str!("srp3072.txt").trim().as_bytes(), 16)
            .expect("RFC group");
        let g = BigUint::from(5u8);
        let a = number(private);
        let b = number(server);
        if b == BigUint::from(0u8) || b >= n {
            return Err(crate::tr!("올바르지 않은 SRP 공개키").into());
        }
        let public = g.modpow(&a, &n);
        let k = number(&hash(&[&n.to_bytes_be(), &pad(&g)]));
        let x = number(&hash(&[
            salt,
            &hash(&[format!("Pair-Setup:{pin}").as_bytes()]),
        ]));
        let u = number(&hash(&[&pad(&public), &pad(&b)]));
        if u == BigUint::from(0u8) {
            return Err(crate::tr!("올바르지 않은 SRP 세션").into());
        }
        let kg = (&k * g.modpow(&x, &n)) % &n;
        let base = (&b + &n - kg) % &n;
        let shared = base.modpow(&(a + &u * &x), &n);
        let key = hash(&[&shared.to_bytes_be()]);
        let hn = hash(&[&n.to_bytes_be()]);
        let hg = hash(&[&g.to_bytes_be()]);
        let xor: Vec<u8> = hn.iter().zip(hg).map(|(a, b)| a ^ b).collect();
        let proof = hash(&[
            &number(&xor).to_bytes_be(),
            &number(&hash(&[b"Pair-Setup"])).to_bytes_be(),
            salt,
            &public.to_bytes_be(),
            &b.to_bytes_be(),
            &key,
        ]);
        let server_proof = hash(&[&public.to_bytes_be(), &proof, &key]);
        Ok(Self {
            public: public.to_bytes_be(),
            proof,
            server_proof,
            key,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn srp_rejects_invalid_public_keys_without_panicking() {
        let n = BigUint::parse_bytes(include_str!("srp3072.txt").trim().as_bytes(), 16).unwrap();
        for server in [
            vec![],
            vec![0],
            vec![0; 384],
            vec![1; 385],
            vec![0xff; 384],
            n.to_bytes_be(),
            (&n + BigUint::from(1u8)).to_bytes_be(),
        ] {
            assert!(Srp::new(&[1; 32], &[2; 16], &server, "1234").is_err());
        }
    }
    #[test]
    fn tlv_chunk_roundtrip() {
        let b = vec![42; 700];
        assert_eq!(field(&untlv(&tlv(&[(3, &b)])).unwrap(), 3).unwrap(), b);
    }
    #[test]
    fn authenticated_cipher_rejects_tampering() {
        let k = [1; 32];
        let n = counter_nonce(7);
        let mut c = encrypt(&k, &n, b"payload", b"header").unwrap();
        assert_eq!(decrypt(&k, &n, &c, b"header").unwrap(), b"payload");
        c[0] ^= 1;
        assert!(decrypt(&k, &n, &c, b"header").is_err());
    }
}

#[cfg(test)]
mod vectors {
    use super::*;
    #[test]
    fn srp_matches_independent_reference() {
        let v: serde_json::Value = serde_json::from_str(include_str!("srp-vector.json")).unwrap();
        let b = |name: &str| hex::decode(v[name].as_str().unwrap()).unwrap();
        let srp = Srp::new(
            &b("private"),
            &b("salt"),
            &b("server"),
            v["pin"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(srp.public, b("public"));
        assert_eq!(srp.proof, b("proof"));
        assert_eq!(srp.server_proof, b("server_proof"));
        assert_eq!(srp.key, b("key"));
    }
}
