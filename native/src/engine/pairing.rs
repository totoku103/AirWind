//! HAP PIN setup and verified encrypted AirPlay sessions.
use super::{
    crypto::{self, field, tlv, untlv},
    transport::Transport,
};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use x25519_dalek::{PublicKey, StaticSecret};
pub struct Credentials {
    pub receiver_key: [u8; 32],
    pub secret: [u8; 32],
    pub receiver_id: Vec<u8>,
    pub client_id: Vec<u8>,
}
impl Credentials {
    pub fn parse(text: &str) -> Result<Self, String> {
        let parts: Vec<Vec<u8>> = text
            .split(':')
            .map(hex::decode)
            .collect::<Result<_, _>>()
            .map_err(|_| crate::tr!("저장된 인증 형식 오류"))?;
        if parts.len() != 4 {
            return Err(crate::tr!("저장된 인증 형식 오류").into());
        }
        Ok(Self {
            receiver_key: parts[0]
                .clone()
                .try_into()
                .map_err(|_| crate::tr!("저장된 TV 키 오류"))?,
            secret: parts[1]
                .clone()
                .try_into()
                .map_err(|_| crate::tr!("저장된 송신 키 오류"))?,
            receiver_id: parts[2].clone(),
            client_id: parts[3].clone(),
        })
    }
    pub fn encode(&self) -> String {
        [
            self.receiver_key.as_slice(),
            self.secret.as_slice(),
            &self.receiver_id,
            &self.client_id,
        ]
        .iter()
        .map(hex::encode)
        .collect::<Vec<_>>()
        .join(":")
    }
}
async fn post(
    conn: &mut Transport,
    path: &str,
    values: &[(u8, &[u8])],
    state: u8,
) -> Result<crypto::Tlv, String> {
    let response = conn
        .exchange("POST", path, &tlv(values), "application/octet-stream", true)
        .await?;
    let parsed = untlv(&response.body)?;
    if field(&parsed, 6)? != [state] {
        return Err(crate::tr!("TV 인증 단계 응답 오류").into());
    }
    Ok(parsed)
}
pub struct Pairing {
    conn: Transport,
    salt: Vec<u8>,
    server: Vec<u8>,
    secret: [u8; 32],
    client_id: Vec<u8>,
}
impl Pairing {
    pub async fn begin(host: &str, port: u16) -> Result<Self, String> {
        let mut conn = Transport::connect(host, port).await?;
        conn.exchange(
            "POST",
            "/pair-pin-start",
            &[],
            "application/octet-stream",
            true,
        )
        .await?;
        let resp = post(&mut conn, "/pair-setup", &[(0, &[0]), (6, &[1])], 2).await?;
        Ok(Self {
            conn,
            salt: field(&resp, 2)?.to_vec(),
            server: field(&resp, 3)?.to_vec(),
            secret: crypto::random(),
            client_id: uuid::Uuid::new_v4().to_string().into_bytes(),
        })
    }
    pub async fn finish(mut self, pin: &str) -> Result<Credentials, String> {
        if pin.len() != 4 || !pin.bytes().all(|c| c.is_ascii_digit()) {
            return Err(crate::tr!("PIN은 4자리 숫자입니다.").into());
        }
        let srp = crypto::Srp::new(&self.secret, &self.salt, &self.server, pin)?;
        let response = post(
            &mut self.conn,
            "/pair-setup",
            &[(6, &[3]), (3, &srp.public), (4, &srp.proof)],
            4,
        )
        .await?;
        if field(&response, 4)? != srp.server_proof {
            return Err(crate::tr!("TV PIN 인증 증명 검증 실패").into());
        }
        let signing = SigningKey::from_bytes(&self.secret);
        let public = signing.verifying_key().to_bytes();
        let mut info = crypto::hkdf(
            &srp.key,
            "Pair-Setup-Controller-Sign-Salt",
            "Pair-Setup-Controller-Sign-Info",
        )
        .to_vec();
        info.extend(&self.client_id);
        info.extend(public);
        let signature = signing.sign(&info).to_bytes();
        let sub = tlv(&[(1, &self.client_id), (3, &public), (10, &signature)]);
        let key = crypto::hkdf(
            &srp.key,
            "Pair-Setup-Encrypt-Salt",
            "Pair-Setup-Encrypt-Info",
        );
        let encrypted = crypto::encrypt(&key, &crypto::nonce(b"PS-Msg05"), &sub, &[])?;
        let response = post(
            &mut self.conn,
            "/pair-setup",
            &[(6, &[5]), (5, &encrypted)],
            6,
        )
        .await?;
        let plain = crypto::decrypt(&key, &crypto::nonce(b"PS-Msg06"), field(&response, 5)?, &[])?;
        let parts = untlv(&plain)?;
        let receiver_key: [u8; 32] = field(&parts, 3)?
            .try_into()
            .map_err(|_| crate::tr!("TV 공개키 길이 오류"))?;
        let receiver_id = field(&parts, 1)?.to_vec();
        let mut info = crypto::hkdf(
            &srp.key,
            "Pair-Setup-Accessory-Sign-Salt",
            "Pair-Setup-Accessory-Sign-Info",
        )
        .to_vec();
        info.extend(&receiver_id);
        info.extend(receiver_key);
        VerifyingKey::from_bytes(&receiver_key)
            .map_err(|_| crate::tr!("TV 공개키 오류"))?
            .verify(
                &info,
                &Signature::from_slice(field(&parts, 10)?)
                    .map_err(|_| crate::tr!("TV 서명 형식 오류"))?,
            )
            .map_err(|_| crate::tr!("TV 인증 서명 검증 실패"))?;
        Ok(Credentials {
            receiver_key,
            receiver_id,
            secret: self.secret,
            client_id: self.client_id,
        })
    }
}
pub async fn verify(conn: &mut Transport, credentials: &Credentials) -> Result<[u8; 32], String> {
    let private = StaticSecret::from(crypto::random::<32>());
    let public = PublicKey::from(&private).to_bytes();
    let response = post(conn, "/pair-verify", &[(6, &[1]), (3, &public)], 2).await?;
    let server: [u8; 32] = field(&response, 3)?
        .try_into()
        .map_err(|_| crate::tr!("TV 검증 키 길이 오류"))?;
    let shared = private.diffie_hellman(&PublicKey::from(server));
    if !shared.was_contributory() {
        return Err(crate::tr!("TV 검증 공유키 오류").into());
    }
    let key = crypto::hkdf(
        shared.as_bytes(),
        "Pair-Verify-Encrypt-Salt",
        "Pair-Verify-Encrypt-Info",
    );
    let plain = crypto::decrypt(&key, &crypto::nonce(b"PV-Msg02"), field(&response, 5)?, &[])?;
    let parts = untlv(&plain)?;
    if field(&parts, 1)? != credentials.receiver_id {
        return Err(crate::tr!("저장된 TV와 응답한 TV가 다릅니다. 다시 인증하세요.").into());
    }
    let mut info = server.to_vec();
    info.extend(&credentials.receiver_id);
    info.extend(public);
    VerifyingKey::from_bytes(&credentials.receiver_key)
        .map_err(|_| crate::tr!("TV 공개키 오류"))?
        .verify(
            &info,
            &Signature::from_slice(field(&parts, 10)?)
                .map_err(|_| crate::tr!("TV 서명 형식 오류"))?,
        )
        .map_err(|_| crate::tr!("TV 검증 서명이 올바르지 않습니다."))?;
    let mut info = public.to_vec();
    info.extend(&credentials.client_id);
    info.extend(server);
    let sig = SigningKey::from_bytes(&credentials.secret)
        .sign(&info)
        .to_bytes();
    let sub = tlv(&[(1, &credentials.client_id), (10, &sig)]);
    let encrypted = crypto::encrypt(&key, &crypto::nonce(b"PV-Msg03"), &sub, &[])?;
    post(conn, "/pair-verify", &[(6, &[3]), (5, &encrypted)], 4).await?;
    conn.enable(
        crypto::hkdf(
            shared.as_bytes(),
            "Control-Salt",
            "Control-Write-Encryption-Key",
        ),
        crypto::hkdf(
            shared.as_bytes(),
            "Control-Salt",
            "Control-Read-Encryption-Key",
        ),
    );
    Ok(*shared.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigUint;
    use sha2::{Digest, Sha512};
    use tokio::net::TcpListener;
    fn hash(parts: &[&[u8]]) -> Vec<u8> {
        let mut h = Sha512::new();
        for p in parts {
            h.update(p)
        }
        h.finalize().to_vec()
    }
    fn pad(n: &BigUint) -> Vec<u8> {
        let b = n.to_bytes_be();
        let mut out = vec![0; 384 - b.len()];
        out.extend(b);
        out
    }
    async fn reply(conn: &mut Transport, body: &[u8]) {
        let mut bytes =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
        bytes.extend(body);
        conn.write(&bytes).await.unwrap();
    }
    async fn roundtrip(tamper_signature: bool) -> Result<Credentials, String> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut conn = Transport::from_stream(socket);
            assert!(
                conn.read_message()
                    .await
                    .unwrap()
                    .first
                    .contains("/pair-pin-start")
            );
            reply(&mut conn, &[]).await;
            let request = conn.read_message().await.unwrap();
            assert_eq!(field(&untlv(&request.body).unwrap(), 6).unwrap(), [1]);
            let vector: serde_json::Value =
                serde_json::from_str(include_str!("srp-vector.json")).unwrap();
            let salt = hex::decode(vector["salt"].as_str().unwrap()).unwrap();
            let group =
                BigUint::parse_bytes(include_str!("srp3072.txt").trim().as_bytes(), 16).unwrap();
            let generator = BigUint::from(5u8);
            let password_hash =
                BigUint::from_bytes_be(&hash(&[&salt, &hash(&[b"Pair-Setup:3939"])]));
            let verifier = generator.modpow(&password_hash, &group);
            let multiplier =
                BigUint::from_bytes_be(&hash(&[&group.to_bytes_be(), &pad(&generator)]));
            let b_public = ((multiplier * verifier
                + generator.modpow(&BigUint::from_bytes_be(&[0x22; 32]), &group))
                % &group)
                .to_bytes_be();
            reply(&mut conn, &tlv(&[(6, &[2]), (2, &salt), (3, &b_public)])).await;
            let request = untlv(&conn.read_message().await.unwrap().body).unwrap();
            let a_bytes = field(&request, 3).unwrap();
            let a = BigUint::from_bytes_be(a_bytes);
            let n =
                BigUint::parse_bytes(include_str!("srp3072.txt").trim().as_bytes(), 16).unwrap();
            let g = BigUint::from(5u8);
            let x = BigUint::from_bytes_be(&hash(&[&salt, &hash(&[b"Pair-Setup:3939"])]));
            let v = g.modpow(&x, &n);
            let b = BigUint::from_bytes_be(&[0x22; 32]);
            let bpub = BigUint::from_bytes_be(&b_public);
            let u = BigUint::from_bytes_be(&hash(&[&pad(&a), &pad(&bpub)]));
            let shared = ((a.clone() * v.modpow(&u, &n)) % &n).modpow(&b, &n);
            let key = hash(&[&shared.to_bytes_be()]);
            let xor: Vec<u8> = hash(&[&n.to_bytes_be()])
                .iter()
                .zip(hash(&[&g.to_bytes_be()]))
                .map(|(a, b)| a ^ b)
                .collect();
            let proof = hash(&[
                &BigUint::from_bytes_be(&xor).to_bytes_be(),
                &BigUint::from_bytes_be(&hash(&[b"Pair-Setup"])).to_bytes_be(),
                &salt,
                a_bytes,
                &b_public,
                &key,
            ]);
            assert_eq!(field(&request, 4).unwrap(), proof);
            let server_proof = hash(&[a_bytes, &proof, &key]);
            reply(&mut conn, &tlv(&[(6, &[4]), (4, &server_proof)])).await;
            let request = untlv(&conn.read_message().await.unwrap().body).unwrap();
            let encrypt_key =
                crypto::hkdf(&key, "Pair-Setup-Encrypt-Salt", "Pair-Setup-Encrypt-Info");
            let plaintext = crypto::decrypt(
                &encrypt_key,
                &crypto::nonce(b"PS-Msg05"),
                field(&request, 5).unwrap(),
                &[],
            )
            .unwrap();
            let client = untlv(&plaintext).unwrap();
            let client_key: [u8; 32] = field(&client, 3).unwrap().try_into().unwrap();
            let mut info = crypto::hkdf(
                &key,
                "Pair-Setup-Controller-Sign-Salt",
                "Pair-Setup-Controller-Sign-Info",
            )
            .to_vec();
            info.extend(field(&client, 1).unwrap());
            info.extend(client_key);
            VerifyingKey::from_bytes(&client_key)
                .unwrap()
                .verify(
                    &info,
                    &Signature::from_slice(field(&client, 10).unwrap()).unwrap(),
                )
                .unwrap();
            let signing = SigningKey::from_bytes(&[0x44; 32]);
            let public = signing.verifying_key().to_bytes();
            let id = b"RustMockTV";
            let mut info = crypto::hkdf(
                &key,
                "Pair-Setup-Accessory-Sign-Salt",
                "Pair-Setup-Accessory-Sign-Info",
            )
            .to_vec();
            info.extend(id);
            info.extend(public);
            let mut signature = signing.sign(&info).to_bytes();
            if tamper_signature {
                signature[0] ^= 1;
            }
            let body = tlv(&[(1, id), (3, &public), (10, &signature)]);
            let cipher =
                crypto::encrypt(&encrypt_key, &crypto::nonce(b"PS-Msg06"), &body, &[]).unwrap();
            reply(&mut conn, &tlv(&[(6, &[6]), (5, &cipher)])).await;
        });
        let pair = Pairing::begin("127.0.0.1", address.port()).await.unwrap();
        let result = pair.finish("3939").await;
        server.await.unwrap();
        result
    }
    #[tokio::test]
    async fn pin_pairing_validates_both_srp_proof_and_receiver_signature() {
        let c = roundtrip(false).await.unwrap();
        assert_eq!(c.receiver_id, b"RustMockTV");
        assert_eq!(
            Credentials::parse(&c.encode()).unwrap().client_id,
            c.client_id
        );
    }
    #[tokio::test]
    async fn pin_pairing_rejects_tampered_receiver_signature() {
        assert!(roundtrip(true).await.is_err());
    }
}
