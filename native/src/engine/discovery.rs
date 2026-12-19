use super::transport::Transport;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde::{Deserialize, Serialize};
use std::{
    net::Ipv4Addr,
    time::{Duration, Instant},
};
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Device {
    pub name: String,
    pub address: String,
    pub port: u16,
    pub id: String,
}
pub async fn scan(host: Option<&str>) -> Result<Vec<Device>, String> {
    browse(host, None).await
}

pub async fn refresh(device: &Device) -> Option<Device> {
    browse(None, Some(device.id.clone()))
        .await
        .ok()?
        .into_iter()
        .find(|d| d.id == device.id)
}

async fn browse(host: Option<&str>, target: Option<String>) -> Result<Vec<Device>, String> {
    let host = host
        .map(|s| {
            s.parse::<Ipv4Addr>()
                .map_err(|_| crate::tr!("올바른 IPv4 주소를 입력하세요."))
        })
        .transpose()?;
    let found = tokio::task::spawn_blocking(move || {
        let daemon =
            ServiceDaemon::new().map_err(|_| crate::tr!("장치 검색을 시작하지 못했습니다."))?;
        let events = daemon
            .browse("_airplay._tcp.local.")
            .map_err(|_| crate::tr!("AirPlay 검색을 시작하지 못했습니다."))?;
        let end = Instant::now()
            + if target.is_some() {
                Duration::from_millis(1500)
            } else {
                Duration::from_secs(5)
            };
        let mut devices: Vec<Device> = Vec::new();
        'search: while Instant::now() < end {
            if let Ok(ServiceEvent::ServiceResolved(info)) =
                events.recv_timeout(Duration::from_millis(100))
            {
                let mut addresses: Vec<_> = info.get_addresses_v4().into_iter().collect();
                addresses.sort();
                for address in addresses {
                    if host.is_some_and(|h| h != address) {
                        continue;
                    }
                    let id = info
                        .get_property_val_str("deviceid")
                        .unwrap_or(info.get_fullname())
                        .to_string();
                    if target.as_ref().is_some_and(|wanted| wanted != &id)
                        || devices.iter().any(|d| d.id == id)
                    {
                        continue;
                    }
                    devices.push(Device {
                        name: info
                            .get_fullname()
                            .trim_end_matches("._airplay._tcp.local.")
                            .to_string(),
                        address: address.to_string(),
                        port: info.get_port(),
                        id,
                    });
                    if target.is_some() {
                        break 'search;
                    }
                }
            }
        }
        let _ = daemon.stop_browse("_airplay._tcp.local.");
        let _ = daemon.shutdown();
        devices.sort_by(|a, b| a.name.cmp(&b.name));
        Ok::<_, String>(devices)
    })
    .await
    .map_err(|_| crate::tr!("장치 검색 작업 실패"))??;
    if !found.is_empty() || host.is_none() {
        return Ok(found);
    }
    let address = host.unwrap().to_string();
    let mut conn = Transport::connect(&address, 7000).await?;
    let response = conn
        .exchange(
            "GET",
            "/info",
            &[],
            "application/x-apple-binary-plist",
            true,
        )
        .await?;
    let info = plist::Value::from_reader(std::io::Cursor::new(response.body))
        .map_err(|_| crate::tr!("AirPlay 장치 정보를 확인할 수 없습니다."))?;
    let dict = info
        .as_dictionary()
        .ok_or(crate::tr!("AirPlay 장치 응답 형식 오류"))?;
    let id = dict
        .get("deviceID")
        .and_then(plist::Value::as_string)
        .ok_or(crate::tr!("AirPlay 장치가 아닙니다."))?
        .to_string();
    let name = dict
        .get("name")
        .and_then(plist::Value::as_string)
        .unwrap_or(&address)
        .to_string();
    Ok(vec![Device {
        name,
        address,
        port: 7000,
        id,
    }])
}
