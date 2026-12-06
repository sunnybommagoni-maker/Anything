use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::timeout;
use url::Url;

#[derive(Debug, Clone, Default)]
pub struct UpnpResult {
    pub external_ip: Option<String>,
    pub mapped_ports: Vec<u16>,
    pub cgnat_detected: bool,
    pub gateway_found: bool,
}

/// Attempts non-blocking UPnP-IGD port mapping for direct P2P WAN and Browser Portal reachability.
/// Safely returns partial/empty status on routers without UPnP or carrier CGNAT within ~2 seconds.
pub async fn try_map_upnp_ports(ports: &[(u16, &str)]) -> UpnpResult {
    let mut out = UpnpResult::default();
    let Some((location, local_ip)) = discover_igd_location().await else {
        return out;
    };
    out.gateway_found = true;

    let Some((control_url, service_type)) = fetch_wan_control_url(&location).await else {
        return out;
    };

    if let Some(ext_ip) = soap_get_external_ip(&control_url, &service_type).await {
        if is_routable_public_ipv4(&ext_ip) {
            out.external_ip = Some(ext_ip);
        } else {
            out.cgnat_detected = true;
        }
    }

    for &(port, desc) in ports {
        if port == 0 {
            continue;
        }
        if soap_add_port_mapping(&control_url, &service_type, &local_ip, port, desc).await {
            out.mapped_ports.push(port);
        }
    }
    out
}

fn is_routable_public_ipv4(ip_str: &str) -> bool {
    let Ok(IpAddr::V4(v4)) = ip_str.trim().parse::<IpAddr>() else {
        return false;
    };
    let o = v4.octets();
    let is_cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
    !v4.is_private()
        && !v4.is_loopback()
        && !v4.is_link_local()
        && !v4.is_unspecified()
        && !is_cgnat
}

async fn discover_igd_location() -> Option<(Url, String)> {
    let ssdp_addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900));
    let query = concat!(
        "M-SEARCH * HTTP/1.1\r\n",
        "HOST: 239.255.255.250:1900\r\n",
        "MAN: \"ssdp:discover\"\r\n",
        "MX: 1\r\n",
        "ST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n"
    );

    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let _ = sock.send_to(query.as_bytes(), ssdp_addr).await;

    let mut buf = [0u8; 2048];
    let deadline = tokio::time::Instant::now() + Duration::from_millis(1100);
    while tokio::time::Instant::now() < deadline {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        let Ok(Ok((n, _src))) = timeout(left, sock.recv_from(&mut buf)).await else {
            break;
        };
        let text = String::from_utf8_lossy(&buf[..n]);
        for line in text.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("location") {
                    if let Ok(url) = Url::parse(v.trim()) {
                        let local_ip = local_ip_towards(&url).await.unwrap_or_else(|| "0.0.0.0".into());
                        return Some((url, local_ip));
                    }
                }
            }
        }
    }
    None
}

async fn local_ip_towards(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    let port = url.port_or_known_default().unwrap_or(80);
    let sock = timeout(Duration::from_millis(800), TcpStream::connect((host, port)))
        .await
        .ok()?
        .ok()?;
    Some(sock.local_addr().ok()?.ip().to_string())
}

async fn http_exchange(url: &Url, request: &str) -> Option<String> {
    let host = url.host_str()?;
    let port = url.port_or_known_default().unwrap_or(80);
    let mut stream = timeout(Duration::from_millis(1200), TcpStream::connect((host, port)))
        .await
        .ok()?
        .ok()?;
    timeout(Duration::from_millis(1000), stream.write_all(request.as_bytes()))
        .await
        .ok()?
        .ok()?;
    let mut body = Vec::with_capacity(8192);
    let mut buf = [0u8; 2048];
    let deadline = tokio::time::Instant::now() + Duration::from_millis(1500);
    while tokio::time::Instant::now() < deadline {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match timeout(left, stream.read(&mut buf)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => {
                body.extend_from_slice(&buf[..n]);
                if body.len() > 128 * 1024 {
                    break;
                }
            }
            _ => break,
        }
    }
    Some(String::from_utf8_lossy(&body).into_owned())
}

async fn fetch_wan_control_url(location: &Url) -> Option<(Url, String)> {
    let host_hdr = match location.port() {
        Some(p) => format!("{}:{p}", location.host_str()?),
        None => location.host_str()?.to_string(),
    };
    let path = if location.query().is_some() {
        format!("{}?{}", location.path(), location.query().unwrap_or(""))
    } else {
        location.path().to_string()
    };
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nConnection: close\r\n\r\n");
    let xml = http_exchange(location, &req).await?;

    for target_svc in [
        "urn:schemas-upnp-org:service:WANIPConnection:1",
        "urn:schemas-upnp-org:service:WANIPConnection:2",
        "urn:schemas-upnp-org:service:WANPPPConnection:1",
    ] {
        if let Some(svc_pos) = xml.find(target_svc) {
            let tail = &xml[svc_pos..];
            let block_end = tail.find("</service>").unwrap_or(tail.len());
            let svc_block = &tail[..block_end];
            if let Some(ctrl_path) = extract_xml_tag(svc_block, "controlURL") {
                if let Ok(full_ctrl) = location.join(ctrl_path.trim()) {
                    return Some((full_ctrl, target_svc.to_string()));
                }
            }
        }
    }
    None
}

async fn soap_get_external_ip(control_url: &Url, service_type: &str) -> Option<String> {
    let body = format!(
        "<?xml version=\"1.0\"?>\
        <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
        <s:Body><u:GetExternalIPAddress xmlns:u=\"{service_type}\"/></s:Body></s:Envelope>"
    );
    let resp = send_soap(control_url, service_type, "GetExternalIPAddress", &body).await?;
    extract_xml_tag(&resp, "NewExternalIPAddress").map(|s| s.trim().to_string())
}

async fn soap_add_port_mapping(
    control_url: &Url,
    service_type: &str,
    local_ip: &str,
    port: u16,
    description: &str,
) -> bool {
    let body = format!(
        "<?xml version=\"1.0\"?>\
        <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
        <s:Body><u:AddPortMapping xmlns:u=\"{service_type}\">\
        <NewRemoteHost></NewRemoteHost>\
        <NewExternalPort>{port}</NewExternalPort>\
        <NewProtocol>TCP</NewProtocol>\
        <NewInternalPort>{port}</NewInternalPort>\
        <NewInternalClient>{local_ip}</NewInternalClient>\
        <NewEnabled>1</NewEnabled>\
        <NewPortMappingDescription>{description}</NewPortMappingDescription>\
        <NewLeaseDuration>3600</NewLeaseDuration>\
        </u:AddPortMapping></s:Body></s:Envelope>"
    );
    let Some(resp) = send_soap(control_url, service_type, "AddPortMapping", &body).await else {
        return false;
    };
    resp.contains("200 OK") || resp.contains("AddPortMappingResponse")
}

async fn send_soap(
    control_url: &Url,
    service_type: &str,
    action: &str,
    soap_xml: &str,
) -> Option<String> {
    let host_hdr = match control_url.port() {
        Some(p) => format!("{}:{p}", control_url.host_str()?),
        None => control_url.host_str()?.to_string(),
    };
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {host_hdr}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nContent-Length: {}\r\nSOAPACTION: \"{service_type}#{action}\"\r\nConnection: close\r\n\r\n{}",
        control_url.path(),
        soap_xml.len(),
        soap_xml
    );
    http_exchange(control_url, &req).await
}

fn extract_xml_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    Some(&rest[..end])
}
