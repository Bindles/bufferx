//! LAN discovery and basic diagnostics for the Network view.
//!
//! Discovery is passive first (the OS neighbor table), then one explicit
//! subnet scan sends a tiny UDP datagram to each local /24 address so the OS
//! performs ARP resolution. Phones and other devices answer ARP even when they
//! do not run Bufferx. No port scan and no credentials are used.

use crate::files;
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Default)]
pub struct Device {
    pub ip: String,
    pub mac: String,
    pub vendor: String,
    pub kind: String,
    pub kind_label: String,
    pub state: String,
    pub is_gateway: bool,
    pub is_local: bool,
    #[serde(default)]
    pub bufferx_panel: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pc_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pc_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct LocalNet {
    pub hostname: String,
    pub local_ip: String,
    pub prefix: u8,
    pub subnet: String,
    pub gateway: String,
    pub interface: String,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct ProbeResult {
    pub ip: String,
    pub reachable: bool,
    pub latency_ms: Option<u32>,
    pub ttl: Option<u32>,
    pub hostname: String,
    pub error: String,
}

#[cfg(windows)]
fn cmd(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

#[cfg(not(windows))]
fn cmd(program: &str) -> Command {
    Command::new(program)
}

fn run_output(program: &str, args: &[&str]) -> Option<String> {
    let out = cmd(program).args(args).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn ipv4_octets(s: &str) -> Option<[u8; 4]> {
    let ip: Ipv4Addr = s.trim().parse().ok()?;
    Some(ip.octets())
}

fn usable_host(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if o[0] == 0 || o[0] >= 224 || o[3] == 0 || o[3] == 255 {
        return false;
    }
    if o == [255, 255, 255, 255] {
        return false;
    }
    true
}

fn mask_to_prefix(mask: &str) -> Option<u8> {
    let o = ipv4_octets(mask)?;
    let bits = u32::from_be_bytes(o);
    let ones = bits.leading_ones();
    // A valid mask is contiguous ones followed by zeros.
    let expect = if ones == 32 { u32::MAX } else { !0u32 << (32 - ones) };
    if bits == expect && ones >= 8 {
        Some(ones as u8)
    } else {
        None
    }
}

fn subnet_label(ip: &str, prefix: u8) -> String {
    let Some(o) = ipv4_octets(ip) else {
        return String::new();
    };
    let bits = u32::from_be_bytes(o);
    let mask = if prefix == 0 { 0 } else { !0u32 << (32 - prefix) };
    let net = Ipv4Addr::from((bits & mask).to_be_bytes());
    format!("{}/{}", net, prefix)
}

fn shorten_iface(iface: &str) -> String {
    iface
        .strip_prefix("Wireless LAN adapter ")
        .or_else(|| iface.strip_prefix("Ethernet adapter "))
        .unwrap_or(iface)
        .to_string()
}

fn parse_windows_ipconfig(text: &str) -> Option<(String, u8, String, String)> {
    let mut blocks: Vec<(String, u8, String, String)> = Vec::new();
    let mut iface = String::new();
    let mut ip = String::new();
    let mut prefix: u8 = 0;
    let mut gateway = String::new();
    let flush = |blocks: &mut Vec<(String, u8, String, String)>,
                 iface: &str,
                 ip: &mut String,
                 prefix: &mut u8,
                 gateway: &mut String| {
        if !ip.is_empty() {
            blocks.push((
                ip.clone(),
                if *prefix == 0 { 24 } else { *prefix },
                gateway.clone(),
                shorten_iface(iface),
            ));
            ip.clear();
            *prefix = 0;
        }
        gateway.clear();
    };
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.is_empty() {
            continue;
        }
        let trimmed = line.trim();
        if !raw.starts_with(' ') && trimmed.ends_with(':') {
            flush(&mut blocks, &iface, &mut ip, &mut prefix, &mut gateway);
            iface = trimmed.trim_end_matches(':').to_string();
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_lowercase();
            let val = v.trim();
            if key.contains("ipv4 address") && !val.is_empty() && !val.starts_with("169.254.") {
                if let Some(clean) = val.split('(').next() {
                    if ip.is_empty() {
                        ip = clean.trim().to_string();
                    }
                }
            } else if key.contains("subnet mask") && !val.is_empty() {
                if let Some(p) = mask_to_prefix(val) {
                    if prefix == 0 {
                        prefix = p;
                    }
                }
            } else if key.contains("default gateway") && !val.is_empty() && gateway.is_empty() {
                if let Some(gw) = val.split_whitespace().next() {
                    if gw.parse::<Ipv4Addr>().is_ok() {
                        gateway = gw.to_string();
                    }
                }
            }
        }
    }
    flush(&mut blocks, &iface, &mut ip, &mut prefix, &mut gateway);
    // Use the default-route address when possible; on PCs with VPN, Hyper-V or
    // WSL adapters the first block is not always the real LAN.
    if let Some(prefer) = udp_local_ip() {
        if let Some(b) = blocks.iter().find(|b| b.0 == prefer) {
            return Some(b.clone());
        }
    }
    blocks.into_iter().next()
}

#[cfg(not(windows))]
fn parse_linux_addr(text: &str) -> Option<(String, u8, String)> {
    let mut iface = String::new();
    let mut ip = String::new();
    let mut prefix = 24u8;
    for line in text.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() < 4 {
            continue;
        }
        // Example: 2: wlan0    inet 192.168.1.5/24 brd ...
        if let Some(pos) = toks.iter().position(|t| *t == "inet") {
            if pos >= 2 && pos + 1 < toks.len() {
                if let Some((a, p)) = toks[pos + 1].split_once('/') {
                    if a.parse::<Ipv4Addr>().is_ok() && !a.starts_with("127.") {
                        ip = a.to_string();
                        prefix = p.parse().unwrap_or(24);
                        iface = toks[1].trim_end_matches(':').to_string();
                        break;
                    }
                }
            }
        }
        if line.contains(" wlan") || line.contains(" eth") {
            iface = toks[1].trim_end_matches(':').to_string();
        }
    }
    if ip.is_empty() {
        None
    } else {
        Some((ip, prefix, iface))
    }
}

fn udp_local_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    let _ = s.connect("8.8.8.8:80");
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() => Some(ip.to_string()),
        _ => None,
    }
}

/// Local IPv4 address, prefix, subnet, gateway and interface name.
pub fn local_net() -> LocalNet {
    let mut out = LocalNet {
        hostname: files::host_name(),
        ..Default::default()
    };
    #[cfg(windows)]
    {
        if let Some(text) = run_output("ipconfig", &[]) {
            if let Some((ip, prefix, gateway, iface)) = parse_windows_ipconfig(&text) {
                out.local_ip = ip;
                out.prefix = prefix;
                out.gateway = gateway;
                out.interface = iface;
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(text) = run_output("ip", &["-4", "-o", "addr", "show", "scope", "global"]) {
            if let Some((ip, prefix, iface)) = parse_linux_addr(&text) {
                out.local_ip = ip;
                out.prefix = prefix;
                out.interface = iface;
            }
        }
        if let Some(text) = run_output("ip", &["-4", "route", "show", "default"]) {
            for line in text.lines() {
                let toks: Vec<&str> = line.split_whitespace().collect();
                if let Some(pos) = toks.iter().position(|t| *t == "via") {
                    if pos + 1 < toks.len() {
                        out.gateway = toks[pos + 1].to_string();
                        break;
                    }
                }
            }
        }
    }
    if out.local_ip.is_empty() {
        if let Some(ip) = udp_local_ip() {
            out.local_ip = ip;
            out.prefix = 24;
        }
    }
    if out.prefix == 0 {
        out.prefix = 24;
    }
    out.subnet = subnet_label(&out.local_ip, out.prefix);
    out
}

fn is_locally_administered(mac: &str) -> bool {
    let first: String = mac.chars().take(2).collect();
    u8::from_str_radix(&first, 16)
        .map(|b| b & 0x02 != 0)
        .unwrap_or(false)
}

fn normalize_mac(raw: &str) -> Option<String> {
    let hex: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() < 12 {
        return None;
    }
    let hex = hex[..12].to_uppercase();
    let mut out = String::new();
    for (i, c) in hex.chars().enumerate() {
        if i > 0 && i % 2 == 0 {
            out.push(':');
        }
        out.push(c);
    }
    Some(out)
}

/// Best-effort vendor and device kind from the MAC prefix.
pub fn guess_vendor(mac: &str) -> (&'static str, &'static str, &'static str) {
    let hex: String = mac.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let p = hex.to_uppercase();
    if p.len() < 6 {
        return ("Unknown device", "unknown", "Device");
    }
    let prefix = &p[..6];
    const TABLE: &[(&str, &str, &str)] = &[
        // Phones, tablets and watches
        ("F01898", "Apple", "phone"),
        ("A4C361", "Apple", "phone"),
        ("F45C89", "Apple", "phone"),
        ("3C22FB", "Apple", "phone"),
        ("8C8590", "Apple", "phone"),
        ("787B8A", "Apple", "phone"),
        ("2CF05D", "Apple", "phone"),
        ("DCA904", "Apple", "phone"),
        ("109ADD", "Apple", "phone"),
        ("147DDA", "Apple", "phone"),
        ("70480F", "Apple", "phone"),
        ("88665A", "Apple", "phone"),
        ("8C7712", "Samsung", "phone"),
        ("E8508B", "Samsung", "phone"),
        ("5C0A5B", "Samsung", "phone"),
        ("38AA3C", "Samsung", "phone"),
        ("94350A", "Samsung", "phone"),
        ("D022BE", "Samsung", "phone"),
        ("203B69", "Samsung", "phone"),
        ("A07591", "Samsung", "phone"),
        ("78BDBC", "Samsung", "phone"),
        ("8425DB", "Samsung", "phone"),
        ("64CC2E", "Xiaomi", "phone"),
        ("508F4C", "Xiaomi", "phone"),
        ("8CBEBE", "Xiaomi", "phone"),
        ("7811DC", "Xiaomi", "phone"),
        ("34CE00", "Xiaomi", "phone"),
        ("286C07", "Xiaomi", "phone"),
        ("546009", "Google", "phone"),
        ("3C286D", "Google", "phone"),
        ("A47733", "Google", "phone"),
        ("F4F5D8", "Google", "phone"),
        ("C0EEFB", "OnePlus", "phone"),
        ("94652D", "OnePlus", "phone"),
        ("64A2F9", "OnePlus", "phone"),
        ("2C5BB8", "Oppo", "phone"),
        ("3CCD57", "Oppo", "phone"),
        ("980D2E", "Oppo", "phone"),
        ("3CBDD8", "Vivo", "phone"),
        ("90F1AA", "Vivo", "phone"),
        ("00E0FC", "Huawei", "phone"),
        ("0C96BF", "Huawei", "phone"),
        ("24DF6A", "Huawei", "phone"),
        ("4846FB", "Huawei", "phone"),
        ("2050E7", "Motorola", "phone"),
        ("C0EE40", "Motorola", "phone"),
        ("F8CFC5", "Motorola", "phone"),
        // Computers and servers
        ("B827EB", "Raspberry Pi", "computer"),
        ("3CD92B", "HP", "computer"),
        ("9457A5", "HP", "computer"),
        ("001E0B", "HP", "computer"),
        ("288023", "HP", "computer"),
        ("001422", "Dell", "computer"),
        ("180373", "Dell", "computer"),
        ("B083FE", "Dell", "computer"),
        ("F8B156", "Dell", "computer"),
        ("0012FE", "Lenovo", "computer"),
        ("54E1AD", "Lenovo", "computer"),
        ("70723C", "Lenovo", "computer"),
        ("001BFC", "Asus", "computer"),
        ("2C56DC", "Asus", "computer"),
        ("74D02B", "Asus", "computer"),
        ("001B21", "Intel", "computer"),
        ("3C97AE", "Intel", "computer"),
        ("7C7A91", "Intel", "computer"),
        // Routers, mesh nodes and network gear
        ("50C7BF", "TP-Link", "router"),
        ("98DAC4", "TP-Link", "router"),
        ("AC84C6", "TP-Link", "router"),
        ("14CC20", "TP-Link", "router"),
        ("6032B1", "TP-Link", "router"),
        ("204E7F", "Netgear", "router"),
        ("A040A0", "Netgear", "router"),
        ("C03F0E", "Netgear", "router"),
        ("245A4C", "Ubiquiti", "router"),
        ("788A20", "Ubiquiti", "router"),
        ("F492BF", "Ubiquiti", "router"),
        ("74ACB9", "Ubiquiti", "router"),
        ("001AA1", "Cisco", "router"),
        ("000C41", "Cisco", "router"),
        ("001DD5", "Arris", "router"),
        ("749EA5", "Arris", "router"),
        ("F09FC2", "Eero", "router"),
        ("445D5E", "Eero", "router"),
        ("344B50", "ZTE", "router"),
        ("9C2EA1", "ZTE", "router"),
    ];
    for (oui, vendor, kind) in TABLE {
        if prefix.starts_with(oui) {
            let label = match *kind {
                "phone" => "Phone or tablet",
                "computer" => "Computer",
                "router" => "Router",
                "printer" => "Printer",
                "tv" => "TV",
                _ => "Device",
            };
            return (vendor, kind, label);
        }
    }
    ("Unknown device", "unknown", "Device")
}

fn device_from(ip: &str, mac: &str, state: &str, local: &LocalNet) -> Option<Device> {
    let addr: Ipv4Addr = ip.parse().ok()?;
    if !usable_host(addr) {
        return None;
    }
    let norm = normalize_mac(mac)?;
    // Skip multicast and broadcast MACs.
    if norm.starts_with("01:00:5E") || norm.starts_with("33:33") || norm == "FF:FF:FF:FF:FF:FF" {
        return None;
    }
    let (vendor, kind, kind_label) = if is_locally_administered(&norm) {
        ("Private address", "private", "Phone, tablet or laptop (guess)")
    } else {
        guess_vendor(&norm)
    };
    Some(Device {
        ip: ip.to_string(),
        mac: norm,
        vendor: vendor.to_string(),
        kind: kind.to_string(),
        kind_label: kind_label.to_string(),
        state: state.to_string(),
        is_gateway: !local.gateway.is_empty() && local.gateway == ip,
        is_local: !local.local_ip.is_empty() && local.local_ip == ip,
        bufferx_panel: false,
        pc_id: None,
        pc_name: None,
    })
}

fn parse_windows_arp(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() < 3 {
            continue;
        }
        if toks[0].parse::<Ipv4Addr>().is_err() {
            continue;
        }
        let mac_ok = toks[1].contains('-') || toks[1].contains(':');
        if !mac_ok {
            continue;
        }
        out.push((toks[0].to_string(), toks[1].to_string(), toks[2].to_lowercase()));
    }
    out
}

/// Keep only entries from the `Interface: <local_ip>` section so entries from
/// VPN, Hyper-V, Docker or WSL adapters do not leak into the LAN view.
fn parse_windows_arp_for(text: &str, local_ip: &str) -> Vec<(String, String, String)> {
    if local_ip.is_empty() || !text.contains("Interface:") {
        return parse_windows_arp(text);
    }
    let mut out = Vec::new();
    let mut keep = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Interface:") {
            keep = rest.split_whitespace().next().unwrap_or("") == local_ip;
            continue;
        }
        if !keep {
            continue;
        }
        let toks: Vec<&str> = trimmed.split_whitespace().collect();
        if toks.len() < 3 || toks[0].parse::<Ipv4Addr>().is_err() {
            continue;
        }
        if toks[1].contains('-') || toks[1].contains(':') {
            out.push((toks[0].to_string(), toks[1].to_string(), toks[2].to_lowercase()));
        }
    }
    out
}

#[cfg(not(windows))]
fn parse_linux_arp_n(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() < 4 || toks[0].parse::<Ipv4Addr>().is_err() {
            continue;
        }
        if let Some(mac) = toks
            .iter()
            .skip(1)
            .find(|t| t.contains(':') && t.chars().filter(|c| c.is_ascii_hexdigit()).count() >= 12)
        {
            out.push((toks[0].to_string(), mac.to_string(), "arp".to_string()));
        }
    }
    out
}

#[cfg(not(windows))]
fn parse_linux_neigh(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.is_empty() || toks[0].parse::<Ipv4Addr>().is_err() {
            continue;
        }
        let mut mac = String::new();
        let mut state = String::new();
        for (i, t) in toks.iter().enumerate() {
            if *t == "lladdr" && i + 1 < toks.len() {
                mac = toks[i + 1].to_string();
            }
        }
        if let Some(last) = toks.last() {
            state = last.to_lowercase();
        }
        if !mac.is_empty() {
            out.push((toks[0].to_string(), mac, state));
        }
    }
    out
}

/// Read the OS neighbor table (no active traffic).
pub fn arp_devices(local: &LocalNet) -> Vec<Device> {
    #[cfg(windows)]
    let rows = run_output("arp", &["-a"])
        .map(|t| parse_windows_arp_for(&t, &local.local_ip))
        .unwrap_or_default();
    #[cfg(not(windows))]
    let rows = {
        let mut r = run_output("ip", &["neigh", "show"])
            .map(|t| parse_linux_neigh(&t))
            .unwrap_or_default();
        if r.is_empty() {
            r = run_output("arp", &["-n"])
                .map(|t| parse_linux_arp_n(&t))
                .unwrap_or_default();
        }
        r
    };
    let mut out: Vec<Device> = Vec::new();
    for (ip, mac, state) in rows {
        if state.contains("fail") || state.contains("incomplete") {
            continue;
        }
        if let Some(d) = device_from(&ip, &mac, &state, local) {
            if !out.iter().any(|x| x.ip == d.ip) {
                out.push(d);
            }
        }
    }
    sort_devices(&mut out);
    out
}

pub fn sort_devices(devices: &mut [Device]) {
    devices.sort_by_key(|d| {
        ipv4_octets(&d.ip)
            .map(u32::from_be_bytes)
            .unwrap_or(u32::MAX)
    });
}

/// Hosts to probe in the local subnet. A /24 yields 1..=254 (including .254).
fn scan_hosts(local_ip: &str, prefix: u8) -> Vec<Ipv4Addr> {
    let Some(o) = ipv4_octets(local_ip) else {
        return Vec::new();
    };
    let prefix = if !(24..=30).contains(&prefix) { 24 } else { prefix };
    let mask = !0u32 << (32 - prefix);
    let net = u32::from_be_bytes(o) & mask;
    let count = 1u32 << (32 - prefix);
    let mut out = Vec::new();
    for h in 1..count - 1 {
        let ip = Ipv4Addr::from((net + h).to_be_bytes());
        if ip.octets() != o {
            out.push(ip);
        }
    }
    out
}

/// Ask a Bufferx panel or agent hello endpoint for its name. No token is sent.
fn probe_panel(ip: &str, ports: &[u16]) -> Option<String> {
    let addr: Ipv4Addr = ip.parse().ok()?;
    for port in ports {
        let sock = SocketAddr::new(IpAddr::V4(addr), *port);
        let mut s = match TcpStream::connect_timeout(&sock, Duration::from_millis(150)) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let _ = s.set_read_timeout(Some(Duration::from_millis(450)));
        let _ = s.set_write_timeout(Some(Duration::from_millis(300)));
        let req = format!(
            "GET /hello HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\n\r\n",
            ip, port
        );
        if s.write_all(req.as_bytes()).is_err() {
            continue;
        }
        let mut buf = Vec::new();
        let mut tmp = [0u8; 1024];
        loop {
            match s.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.len() > 8192 {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&buf);
        if !text.starts_with("HTTP/1.1 200") && !text.starts_with("HTTP/1.0 200") {
            continue;
        }
        let Some(body) = text.split("\r\n\r\n").nth(1) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(body.trim()) else {
            continue;
        };
        if v.get("app").and_then(|x| x.as_str()) == Some("bufferx") {
            let host = v
                .get("hostname")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            return Some(if host.is_empty() { "Bufferx PC".into() } else { host });
        }
    }
    None
}

/// Label devices that answer as another Bufferx PC. Only the fixed Bufferx
/// ports are checked, and no credentials are sent.
const PANEL_PORTS: [u16; 2] = [8787, 8788];

fn probe_panels(devices: &mut [Device], extra_port: Option<u16>, local_ip: &str) {
    let mut ports = PANEL_PORTS.to_vec();
    if let Some(p) = extra_port {
        if !ports.contains(&p) {
            ports.push(p);
        }
    }
    let mut work: Vec<(usize, String)> = Vec::new();
    for (i, d) in devices.iter().enumerate() {
        if d.is_local || d.ip == local_ip || d.ip.parse::<Ipv4Addr>().is_err() {
            continue;
        }
        if work.len() >= 40 {
            break;
        }
        work.push((i, d.ip.clone()));
    }
    let mut handles = Vec::new();
    for (idx, ip) in work {
        let ports = ports.clone();
        handles.push(thread::spawn(move || (idx, probe_panel(&ip, &ports))));
    }
    for h in handles {
        if let Ok((idx, Some(name))) = h.join() {
            if let Some(d) = devices.get_mut(idx) {
                d.bufferx_panel = true;
                d.kind = "computer".into();
                d.kind_label = "Bufferx PC · panel".into();
                d.vendor = "Bufferx".into();
                if d.pc_name.is_none() {
                    d.pc_name = Some(name);
                }
            }
        }
    }
}

/// Scan the local /24 (or smaller if the prefix is narrower) and return the
/// neighbor table afterwards. UDP port 9 is used only to trigger ARP.
pub fn scan_lan() -> (LocalNet, Vec<Device>, u64) {
    scan_lan_ports(None)
}

/// Same as `scan_lan`, also probing one extra Bufferx panel port.
pub fn scan_lan_ports(extra_port: Option<u16>) -> (LocalNet, Vec<Device>, u64) {
    let start = Instant::now();
    let local = local_net();
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        for ip in scan_hosts(&local.local_ip, local.prefix) {
            let _ = sock.send_to(b"fbx", (ip, 9));
        }
    }
    thread::sleep(Duration::from_millis(850));
    let mut devices = arp_devices(&local);
    probe_panels(&mut devices, extra_port, &local.local_ip);
    (local, devices, start.elapsed().as_millis() as u64)
}

/// Snapshot without an active sweep: local info plus current neighbor table.
pub fn passive_snapshot() -> (LocalNet, Vec<Device>) {
    let local = local_net();
    let devices = arp_devices(&local);
    (local, devices)
}

fn parse_ping_time(text: &str) -> Option<u32> {
    let lower = text.to_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 4 < bytes.len() {
        if &lower[i..i + 4] == "time" {
            let mut j = i + 4;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'=' || bytes[j] == b'<' || bytes[j] == b':') {
                j += 1;
            }
            let start = j;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
                j += 1;
            }
            if j > start {
                if let Ok(v) = lower[start..j].trim_end_matches('.').parse::<f64>() {
                    return Some(v.max(0.0).round() as u32);
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_ttl(text: &str) -> Option<u32> {
    let lower = text.to_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if &lower[i..i + 3] == "ttl" {
            let mut j = i + 3;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'=') {
                j += 1;
            }
            let start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > start {
                if let Ok(v) = lower[start..j].parse::<u32>() {
                    return Some(v);
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_ping_host(text: &str, ip: &str) -> String {
    for line in text.lines() {
        let l = line.trim();
        let lower = l.to_lowercase();
        if lower.starts_with("pinging ") {
            // Windows: Pinging name [1.2.3.4] with 32 bytes of data:
            let rest = l[8..].trim();
            if let Some((name, _)) = rest.split_once(" [") {
                let name = name.trim();
                if !name.is_empty() && name != ip && name.parse::<Ipv4Addr>().is_err() {
                    return name.to_string();
                }
            }
        }
        // Linux: "64 bytes from name (1.2.3.4): ..." or "From name (1.2.3.4) ..."
        if let Some(pos) = lower.find("from ") {
            let rest = &l[pos + 5..];
            if let Some((name, _)) = rest.split_once(" (") {
                let name = name.trim();
                if !name.is_empty() && name != ip && !name.contains(':') {
                    return name.to_string();
                }
            }
        }
    }
    String::new()
}

/// Ping a device once and return latency, TTL and hostname when available.
pub fn probe(ip: &str) -> ProbeResult {
    let ip = ip.trim().to_string();
    let mut out = ProbeResult {
        ip: ip.clone(),
        ..Default::default()
    };
    let addr: Ipv4Addr = match ip.parse() {
        Ok(a) => a,
        Err(_) => {
            out.error = "That is not an IPv4 address.".into();
            return out;
        }
    };
    if !usable_host(addr) && !addr.is_loopback() {
        out.error = "That address is not a host on the local network.".into();
        return out;
    }
    #[cfg(windows)]
    let (program, args) = ("ping", vec!["-a", "-n", "1", "-w", "900", &out.ip]);
    #[cfg(not(windows))]
    let (program, args) = ("ping", vec!["-c", "1", "-W", "1", &out.ip]);
    let res = cmd(program).args(&args).output();
    match res {
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout).to_string();
            let stderr = String::from_utf8_lossy(&o.stderr).trim().to_string();
            out.latency_ms = parse_ping_time(&stdout);
            out.ttl = parse_ttl(&stdout);
            out.hostname = parse_ping_host(&stdout, &out.ip);
            out.reachable = o.status.success() && (out.latency_ms.is_some() || out.ttl.is_some());
            if !out.reachable && out.error.is_empty() {
                out.error = if stderr.is_empty() {
                    "No reply. The device may be off, asleep, or on another network.".into()
                } else {
                    format!("No reply: {}", stderr.lines().next().unwrap_or("").trim())
                };
            }
        }
        Err(e) => {
            out.error = format!("Cannot run ping: {}", e);
        }
    }
    out
}

pub fn now() -> u64 {
    now_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_and_mac_normalize() {
        assert_eq!(normalize_mac("a4-c3-61-11-22-33").unwrap(), "A4:C3:61:11:22:33");
        let (vendor, kind, _) = guess_vendor("A4:C3:61:11:22:33");
        assert_eq!(vendor, "Apple");
        assert_eq!(kind, "phone");
        let (vendor, kind, _) = guess_vendor("50:C7:BF:00:00:01");
        assert_eq!(vendor, "TP-Link");
        assert_eq!(kind, "router");
        let (vendor, kind, _) = guess_vendor("00:11:22:33:44:55");
        assert_eq!(vendor, "Unknown device");
        assert_eq!(kind, "unknown");
    }

    #[test]
    fn masks_and_labels() {
        assert_eq!(mask_to_prefix("255.255.255.0"), Some(24));
        assert_eq!(mask_to_prefix("255.255.0.0"), Some(16));
        assert_eq!(mask_to_prefix("255.0.255.0"), None);
        assert_eq!(subnet_label("10.0.0.168", 24), "10.0.0.0/24");
        assert_eq!(subnet_label("192.168.1.44", 24), "192.168.1.0/24");
    }

    #[test]
    fn parses_arp_and_ping_output() {
        let rows = parse_windows_arp("  10.0.0.1     f8-5e-42-bd-49-68     dynamic\n  224.0.0.22   01-00-5e-00-00-16     static\n");
        assert_eq!(rows.len(), 2);
        let local = LocalNet { local_ip: "10.0.0.168".into(), gateway: "10.0.0.1".into(), prefix: 24, ..Default::default() };
        let devices = arp_devices_from_rows(rows, &local);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].ip, "10.0.0.1");
        assert!(devices[0].is_gateway);
        let win = "Pinging router [10.0.0.1] with 32 bytes of data:\r\nReply from 10.0.0.1: bytes=32 time<1ms TTL=64\r\n";
        assert_eq!(parse_ping_time(win), Some(1));
        assert_eq!(parse_ttl(win), Some(64));
        assert_eq!(parse_ping_host(win, "10.0.0.1"), "router");
        let linux = "PING 10.0.0.5 (10.0.0.5) 56(84) bytes of data.\n64 bytes from nas (10.0.0.5): icmp_seq=1 ttl=64 time=12.4 ms";
        assert_eq!(parse_ping_time(linux), Some(12));
        assert_eq!(parse_ttl(linux), Some(64));
        assert_eq!(parse_ping_host(linux, "10.0.0.5"), "nas");
        let win_ip = "Pinging 10.0.0.1 with 32 bytes of data:\r\nReply from 10.0.0.1: bytes=32 time=4ms TTL=64\r\n";
        assert_eq!(parse_ping_host(win_ip, "10.0.0.1"), "");
    }

    #[test]
    fn private_mac_and_scan_bounds() {
        // 7A has the locally administered bit set: phones often use such MACs.
        let local = LocalNet::default();
        let d = device_from("10.0.0.149", "7A:68:80:DC:1E:17", "dynamic", &local).unwrap();
        assert_eq!(d.kind, "private");
        assert_eq!(d.vendor, "Private address");
        assert!(d.kind_label.contains("Phone, tablet or laptop"));
        let global = device_from("10.0.0.150", "A4:C3:61:11:22:33", "dynamic", &local).unwrap();
        assert_eq!(global.kind, "phone");
        assert_eq!(global.vendor, "Apple");

        let hosts = scan_hosts("10.0.0.168", 24);
        assert_eq!(hosts.len(), 253); // .1-.254, without this PC
        assert!(hosts.contains(&"10.0.0.1".parse().unwrap()));
        assert!(hosts.contains(&"10.0.0.254".parse().unwrap()));
        assert!(!hosts.contains(&"10.0.0.168".parse().unwrap()));
        let small = scan_hosts("192.168.1.1", 25);
        assert_eq!(small.len(), 125); // .1-.126, without this PC
        assert_eq!(small[0].to_string(), "192.168.1.2");
        assert_eq!(small[small.len() - 1].to_string(), "192.168.1.126");
    }

    #[test]
    fn arp_section_filter_keeps_only_lan_interface() {
        let text = "\nInterface: 10.0.0.168 --- 0x8\n  Internet Address      Physical Address      Type\n  10.0.0.1              f8-5e-42-bd-49-68     dynamic\n  10.0.0.9              00-11-22-33-44-55     dynamic\n\nInterface: 172.20.0.1 --- 0x12\n  Internet Address      Physical Address      Type\n  172.20.0.5            aa-bb-cc-dd-ee-ff     dynamic\n";
        let rows = parse_windows_arp_for(text, "10.0.0.168");
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| !r.0.starts_with("172.20.")));
    }

    #[test]
    fn hello_probe_reads_bufferx_panel_name() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf);
                let body = "{\"app\":\"bufferx\",\"hostname\":\"HUB3060\"}";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        assert_eq!(probe_panel("127.0.0.1", &[port]).as_deref(), Some("HUB3060"));
        h.join().unwrap();
    }

    fn arp_devices_from_rows(rows: Vec<(String, String, String)>, local: &LocalNet) -> Vec<Device> {
        let mut out = Vec::new();
        for (ip, mac, state) in rows {
            if let Some(d) = device_from(&ip, &mac, &state, local) {
                out.push(d);
            }
        }
        out
    }
}
