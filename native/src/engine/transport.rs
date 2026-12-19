//! Bounded AirPlay HTTP/RTSP and encrypted HAP records.
use super::crypto;
use std::collections::BTreeMap;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{Duration, timeout},
};
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    pub first: String,
}
pub struct Transport {
    pub stream: TcpStream,
    read_key: Option<[u8; 32]>,
    write_key: Option<[u8; 32]>,
    incoming: u64,
    outgoing: u64,
    buffer: Vec<u8>,
    pub session: u32,
    cseq: u32,
    pub clock_anchor: Option<(u64, tokio::time::Instant)>,
}
impl Transport {
    pub async fn connect(host: &str, port: u16) -> Result<Self, String> {
        let s = timeout(Duration::from_secs(5), TcpStream::connect((host, port)))
            .await
            .map_err(|_| crate::tr!("TV 연결 시간이 초과되었습니다."))?
            .map_err(|_| crate::tr!("TV에 연결할 수 없습니다."))?;
        s.set_nodelay(true).map_err(|e| e.to_string())?;
        Ok(Self::from_stream(s))
    }
    pub fn from_stream(stream: TcpStream) -> Self {
        Self {
            stream,
            read_key: None,
            write_key: None,
            incoming: 0,
            outgoing: 0,
            buffer: Vec::new(),
            session: u32::from_le_bytes(crypto::random()),
            cseq: 0,
            clock_anchor: None,
        }
    }
    pub fn enable(&mut self, write: [u8; 32], read: [u8; 32]) {
        self.write_key = Some(write);
        self.read_key = Some(read)
    }
    pub async fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let mut framed = Vec::new();
        if let Some(key) = self.write_key {
            for part in data.chunks(1024) {
                let len = (part.len() as u16).to_le_bytes();
                let cipher =
                    crypto::encrypt(&key, &crypto::counter_nonce(self.outgoing), part, &len)?;
                self.outgoing = self
                    .outgoing
                    .checked_add(1)
                    .ok_or(crate::tr!("암호화 카운터 초과"))?;
                framed.extend(len);
                framed.extend(cipher)
            }
        } else {
            framed.extend(data)
        }
        timeout(Duration::from_secs(5), self.stream.write_all(&framed))
            .await
            .map_err(|_| crate::tr!("TV 송신 시간이 초과되었습니다."))?
            .map_err(|_| crate::tr!("TV 연결이 끊겼습니다.").into())
    }
    async fn read_chunk(&mut self) -> Result<Vec<u8>, String> {
        if let Some(key) = self.read_key {
            let mut len = [0; 2];
            self.stream
                .read_exact(&mut len)
                .await
                .map_err(|_| crate::tr!("TV 연결이 끊겼습니다."))?;
            let count = u16::from_le_bytes(len) as usize;
            if count > 1024 {
                return Err(crate::tr!("HAP 레코드 크기 초과").into());
            }
            let mut cipher = vec![0; count + 16];
            self.stream
                .read_exact(&mut cipher)
                .await
                .map_err(|_| crate::tr!("TV 연결이 끊겼습니다."))?;
            let plain =
                crypto::decrypt(&key, &crypto::counter_nonce(self.incoming), &cipher, &len)?;
            self.incoming = self
                .incoming
                .checked_add(1)
                .ok_or(crate::tr!("암호화 카운터 초과"))?;
            Ok(plain)
        } else {
            let mut buf = vec![0; 8192];
            let n = self
                .stream
                .read(&mut buf)
                .await
                .map_err(|_| crate::tr!("TV 응답을 읽지 못했습니다."))?;
            if n == 0 {
                return Err(crate::tr!("TV 연결이 끊겼습니다.").into());
            }
            buf.truncate(n);
            Ok(buf)
        }
    }
    pub async fn read_message(&mut self) -> Result<Response, String> {
        loop {
            if let Some(end) = self.buffer.windows(4).position(|x| x == b"\r\n\r\n") {
                let header = std::str::from_utf8(&self.buffer[..end])
                    .map_err(|_| crate::tr!("TV 헤더 형식 오류"))?;
                let mut lines = header.split("\r\n");
                let first = lines.next().unwrap_or("").to_string();
                let status = first
                    .split_whitespace()
                    .nth(1)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let headers: BTreeMap<String, String> = lines
                    .filter_map(|l| l.split_once(':'))
                    .map(|(k, v)| (k.to_lowercase(), v.trim().to_string()))
                    .collect();
                let length = headers
                    .get("content-length")
                    .map(|v| {
                        v.parse::<usize>()
                            .map_err(|_| crate::tr!("TV 응답 길이 오류"))
                    })
                    .transpose()?
                    .unwrap_or(0);
                if length > 4 * 1024 * 1024 {
                    return Err(crate::tr!("TV 응답 크기 초과").into());
                }
                let total = end + 4 + length;
                if self.buffer.len() >= total {
                    let body = self.buffer[end + 4..total].to_vec();
                    self.buffer.drain(..total);
                    return Ok(Response {
                        status,
                        headers,
                        body,
                        first,
                    });
                }
            }
            if self.buffer.len() > 4 * 1024 * 1024 + 16384 {
                return Err(crate::tr!("TV 응답 버퍼 초과").into());
            }
            let chunk = self.read_chunk().await?;
            self.buffer.extend(chunk)
        }
    }
    pub async fn exchange(
        &mut self,
        method: &str,
        path: &str,
        body: &[u8],
        content_type: &str,
        http: bool,
    ) -> Result<Response, String> {
        let protocol = if http { "HTTP/1.1" } else { "RTSP/1.0" };
        let cseq = self.cseq;
        self.cseq += 1;
        let headers = format!(
            "{method} {path} {protocol}\r\nUser-Agent: AirPlay/550.10\r\nConnection: keep-alive\r\nX-Apple-HKP: 3\r\nCSeq: {cseq}\r\nDACP-ID: 123456789ABCDEF0\r\nActive-Remote: {}\r\nClient-Instance: 123456789ABCDEF0\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
            self.session,
            body.len()
        );
        let mut request = headers.into_bytes();
        request.extend(body);
        self.write(&request).await?;
        let resp = timeout(Duration::from_secs(8), self.read_message())
            .await
            .map_err(|_| {
                crate::tr!("TV {method} 응답 시간이 초과되었습니다.", method = method)
            })??;
        if let Some(value) = resp
            .headers
            .get("x-apple-requestreceivedtimestamp")
            .and_then(|v| v.parse::<f64>().ok())
        {
            let processing = resp
                .headers
                .get("x-apple-processingtime")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.);
            if value.is_finite() && value >= 0. {
                self.clock_anchor = Some((
                    ((value + processing) / 1000. * 4294967296.) as u64,
                    tokio::time::Instant::now(),
                ));
            }
        }
        if !(200..300).contains(&resp.status) {
            return Err(crate::tr!(
                "TV {method} 요청 실패: {}",
                resp.status,
                method = method
            ));
        }
        Ok(resp)
    }
    pub async fn plist(
        &mut self,
        method: &str,
        value: Option<&plist::Value>,
    ) -> Result<plist::Value, String> {
        let local = self.stream.local_addr().map_err(|e| e.to_string())?;
        let path = format!("rtsp://{}/{}", local.ip(), self.session);
        let mut bytes = Vec::new();
        if let Some(v) = value {
            v.to_writer_binary(&mut bytes)
                .map_err(|_| crate::tr!("plist 인코딩 실패"))?
        }
        let response = self
            .exchange(
                method,
                &path,
                &bytes,
                "application/x-apple-binary-plist",
                false,
            )
            .await?;
        if response.body.is_empty() {
            Ok(plist::Value::Dictionary(plist::Dictionary::new()))
        } else {
            plist::Value::from_reader(std::io::Cursor::new(response.body))
                .map_err(|_| crate::tr!("TV plist 응답 오류").into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    #[tokio::test]
    async fn encrypted_records_and_split_http_response() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut conn = Transport::from_stream(socket);
            conn.enable([2; 32], [1; 32]);
            let request = conn.read_message().await.unwrap();
            assert_eq!(request.body, vec![42; 2200]);
            conn.write(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n")
                .await
                .unwrap();
            conn.write(b"CSeq: 0\r\n\r\nhello").await.unwrap();
        });
        let mut client = Transport::connect("127.0.0.1", address.port())
            .await
            .unwrap();
        client.enable([1; 32], [2; 32]);
        let response = client
            .exchange(
                "POST",
                "/test",
                &vec![42; 2200],
                "application/octet-stream",
                true,
            )
            .await
            .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"hello");
        server.await.unwrap();
    }
    #[tokio::test]
    async fn oversized_http_response_is_rejected_before_body_read() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4294967295\r\n\r\n")
                .await
                .unwrap();
        });
        let mut client = Transport::connect("127.0.0.1", address.port())
            .await
            .unwrap();
        assert!(
            client
                .read_message()
                .await
                .unwrap_err()
                .contains("크기 초과")
        );
        server.await.unwrap();
    }
}
