#[cfg(not(target_os = "ios"))]
use hbb_common::whoami;
use hbb_common::{
    allow_err,
    anyhow::bail,
    config::{self, Config, LocalConfig, RENDEZVOUS_PORT},
    log,
    protobuf::Message as _,
    rendezvous_proto::*,
    tokio::{
        self,
        sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender},
    },
    ResultType,
};

use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket},
    time::Instant,
};

use base::shop;

type Message = RendezvousMessage;

#[cfg(not(target_os = "ios"))]
pub(super) fn start_listening() -> ResultType<()> {
    let addr = SocketAddr::from(([0, 0, 0, 0], get_broadcast_port()));
    let socket = std::net::UdpSocket::bind(addr)?;
    socket.set_read_timeout(Some(std::time::Duration::from_millis(1000)))?;
    log::info!("lan discovery listener started");
    loop {
        let mut buf = [0; 2048];
        if let Ok((len, addr)) = socket.recv_from(&mut buf) {
            if let Ok(msg_in) = Message::parse_from_bytes(&buf[0..len]) {
                match msg_in.union {
                    Some(rendezvous_message::Union::PeerDiscovery(p)) => {
                        if p.cmd == "ping"
                            && config::option2bool(
                                "enable-lan-discovery",
                                &Config::get_option("enable-lan-discovery"),
                            )
                        {
                            let id = Config::get_id();
                            if p.id == id {
                                continue;
                            }
                            if let Some(self_addr) = get_ipaddr_by_peer(&addr) {
                                let mut msg_out = Message::new();
                                let mut hostname = crate::whoami_hostname();
                                // The default hostname is "localhost" which is a bit confusing
                                if hostname == "localhost" {
                                    hostname = "unknown".to_owned();
                                }
                                let peer = PeerDiscovery {
                                    cmd: "pong".to_owned(),
                                    mac: get_mac(&self_addr),
                                    id,
                                    hostname,
                                    username: crate::platform::get_active_username(),
                                    platform: whoami::platform().to_string(),
                                    misc: shop_discovery_misc(),
                                    ..Default::default()
                                };
                                msg_out.set_peer_discovery(peer);
                                socket.send_to(&msg_out.write_to_bytes()?, addr).ok();
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

#[tokio::main(flavor = "current_thread")]
pub async fn discover() -> ResultType<()> {
    let sockets = send_query()?;
    let rx = spawn_wait_responses(sockets);
    handle_received_peers(rx).await?;

    log::info!("discover ping done");
    Ok(())
}

pub fn send_wol(id: String) {
    let interfaces = default_net::get_interfaces();
    for peer in &config::LanPeers::load().peers {
        if peer.id == id {
            for (_, mac) in peer.ip_mac.iter() {
                if let Ok(mac_addr) = mac.parse() {
                    for interface in &interfaces {
                        for ipv4 in &interface.ipv4 {
                            // remove below mask check to avoid unexpected bug
                            // if (u32::from(ipv4.addr) & u32::from(ipv4.netmask)) == (u32::from(peer_ip) & u32::from(ipv4.netmask))
                            log::info!("Send wol to {mac_addr} of {}", ipv4.addr);
                            allow_err!(wol::send_wol(mac_addr, None, Some(IpAddr::V4(ipv4.addr))));
                        }
                    }
                }
            }
            break;
        }
    }
}

#[inline]
fn get_broadcast_port() -> u16 {
    (RENDEZVOUS_PORT + 3) as _
}

fn get_mac(_ip: &IpAddr) -> String {
    #[cfg(not(target_os = "ios"))]
    if let Ok(mac) = get_mac_by_ip(_ip) {
        mac.to_string()
    } else {
        "".to_owned()
    }
    #[cfg(target_os = "ios")]
    "".to_owned()
}

#[cfg(not(target_os = "ios"))]
fn get_mac_by_ip(ip: &IpAddr) -> ResultType<String> {
    for interface in default_net::get_interfaces() {
        match ip {
            IpAddr::V4(local_ipv4) => {
                if interface.ipv4.iter().any(|x| x.addr == *local_ipv4) {
                    if let Some(mac_addr) = interface.mac_addr {
                        return Ok(mac_addr.address());
                    }
                }
            }
            IpAddr::V6(local_ipv6) => {
                if interface.ipv6.iter().any(|x| x.addr == *local_ipv6) {
                    if let Some(mac_addr) = interface.mac_addr {
                        return Ok(mac_addr.address());
                    }
                }
            }
        }
    }
    bail!("No interface found for ip: {:?}", ip);
}

// Mainly from https://github.com/shellrow/default-net/blob/cf7ca24e7e6e8e566ed32346c9cfddab3f47e2d6/src/interface/shared.rs#L4
fn get_ipaddr_by_peer<A: ToSocketAddrs>(peer: A) -> Option<IpAddr> {
    let socket = match UdpSocket::bind("0.0.0.0:0") {
        Ok(s) => s,
        Err(_) => return None,
    };

    match socket.connect(peer) {
        Ok(()) => (),
        Err(_) => return None,
    };

    match socket.local_addr() {
        Ok(addr) => return Some(addr.ip()),
        Err(_) => return None,
    };
}

fn create_broadcast_sockets() -> Vec<UdpSocket> {
    let mut ipv4s = Vec::new();
    // TODO: maybe we should use a better way to get ipv4 addresses.
    // But currently, it's ok to use `[Ipv4Addr::UNSPECIFIED]` for discovery.
    // `default_net::get_interfaces()` causes undefined symbols error when `flutter build` on iOS simulator x86_64
    #[cfg(not(any(target_os = "ios")))]
    for interface in default_net::get_interfaces() {
        for ipv4 in &interface.ipv4 {
            ipv4s.push(ipv4.addr.clone());
        }
    }
    ipv4s.push(Ipv4Addr::UNSPECIFIED); // for robustness
    let mut sockets = Vec::new();
    for v4_addr in ipv4s {
        // removing v4_addr.is_private() check, https://github.com/rustdesk/rustdesk/issues/4663
        if let Ok(s) = UdpSocket::bind(SocketAddr::from((v4_addr, 0))) {
            if s.set_broadcast(true).is_ok() {
                sockets.push(s);
            }
        }
    }
    sockets
}

fn send_query() -> ResultType<Vec<UdpSocket>> {
    let sockets = create_broadcast_sockets();
    if sockets.is_empty() {
        bail!("Found no bindable ipv4 addresses");
    }

    let mut msg_out = Message::new();
    // We may not be able to get the mac address on mobile platforms.
    // So we need to use the id to avoid discovering ourselves.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let id = crate::ui_interface::get_id();
    // `crate::ui_interface::get_id()` will cause error:
    // `get_id()` uses async code with `current_thread`, which is not allowed in this context.
    //
    // No need to get id for desktop platforms.
    // We can use the mac address to identify the device.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let id = "".to_owned();
    let peer = PeerDiscovery {
        cmd: "ping".to_owned(),
        id,
        ..Default::default()
    };
    msg_out.set_peer_discovery(peer);
    let out = msg_out.write_to_bytes()?;
    let maddr = SocketAddr::from(([255, 255, 255, 255], get_broadcast_port()));
    for socket in &sockets {
        allow_err!(socket.send_to(&out, maddr));
    }
    log::info!("discover ping sent");
    Ok(sockets)
}

fn wait_response(
    socket: UdpSocket,
    timeout: Option<std::time::Duration>,
    tx: UnboundedSender<(config::DiscoveryPeer, Vec<String>)>,
) -> ResultType<()> {
    let mut last_recv_time = Instant::now();

    let local_addr = socket.local_addr();
    let try_get_ip_by_peer = match local_addr.as_ref() {
        Err(..) => true,
        Ok(addr) => addr.ip().is_unspecified(),
    };
    let mut mac: Option<String> = None;

    socket.set_read_timeout(timeout)?;
    loop {
        let mut buf = [0; 2048];
        if let Ok((len, addr)) = socket.recv_from(&mut buf) {
            if let Ok(msg_in) = Message::parse_from_bytes(&buf[0..len]) {
                match msg_in.union {
                    Some(rendezvous_message::Union::PeerDiscovery(p)) => {
                        last_recv_time = Instant::now();
                        if p.cmd == "pong" {
                            if !crate::common::is_valid_untrusted_peer_id(&p.id) {
                                log::warn!(
                                    "Ignoring LAN discovery response from {} with invalid peer id",
                                    addr
                                );
                                continue;
                            }

                            let local_mac = if try_get_ip_by_peer {
                                if let Some(self_addr) = get_ipaddr_by_peer(&addr) {
                                    get_mac(&self_addr)
                                } else {
                                    "".to_owned()
                                }
                            } else {
                                match mac.as_ref() {
                                    Some(m) => m.clone(),
                                    None => {
                                        let m = if let Ok(local_addr) = local_addr {
                                            get_mac(&local_addr.ip())
                                        } else {
                                            "".to_owned()
                                        };
                                        mac = Some(m.clone());
                                        m
                                    }
                                }
                            };

                            if local_mac.is_empty() && p.mac.is_empty() || local_mac != p.mac {
                                allow_err!(tx.send((
                                    config::DiscoveryPeer {
                                        id: p.id.clone(),
                                        ip_mac: HashMap::from([(
                                            addr.ip().to_string(),
                                            p.mac.clone(),
                                        )]),
                                        username: p.username.clone(),
                                        hostname: p.hostname.clone(),
                                        platform: p.platform.clone(),
                                        online: true,
                                    },
                                    shop::decode_discovery_misc(&p.misc),
                                )));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if last_recv_time.elapsed().as_millis() > 3_000 {
            break;
        }
    }
    Ok(())
}

fn spawn_wait_responses(
    sockets: Vec<UdpSocket>,
) -> UnboundedReceiver<(config::DiscoveryPeer, Vec<String>)> {
    let (tx, rx) = unbounded_channel::<_>();
    for socket in sockets {
        let tx_clone = tx.clone();
        std::thread::spawn(move || {
            allow_err!(wait_response(
                socket,
                Some(std::time::Duration::from_millis(10)),
                tx_clone
            ));
        });
    }
    rx
}

async fn handle_received_peers(
    mut rx: UnboundedReceiver<(config::DiscoveryPeer, Vec<String>)>,
) -> ResultType<()> {
    let mut peers = config::LanPeers::load().peers;
    // Only a shop server (it holds the secret key) pins stations.
    let my_shop_tag = if Config::get_option(shop::OPTION_SHOP_SECRET_KEY).is_empty() {
        String::new()
    } else {
        shop::shop_tag(&Config::get_option(shop::OPTION_SHOP_PUBLIC_KEY))
    };
    let mut shop_ids = Vec::new();
    peers.iter_mut().for_each(|peer| {
        peer.online = false;
    });

    let mut response_set = HashSet::new();
    let mut last_write_time: Option<Instant> = None;
    loop {
        tokio::select! {
            data = rx.recv() => match data {
                Some((mut peer, shop_tags)) => {
                    if shop::same_shop(&my_shop_tag, &shop_tags) && !shop_ids.contains(&peer.id) {
                        shop_ids.push(peer.id.clone());
                    }
                    let in_response_set = !response_set.insert(peer.id.clone());
                    if let Some(pos) = peers.iter().position(|x| x.is_same_peer(&peer) ) {
                        let peer1 = peers.remove(pos);
                        if in_response_set {
                            peer.ip_mac.extend(peer1.ip_mac);
                            peer.online = true;
                        }
                    }
                    peers.insert(0, peer);
                    if last_write_time.map(|t| t.elapsed().as_millis() > 300).unwrap_or(true)  {
                        config::LanPeers::store(&peers);
                        #[cfg(feature = "flutter")]
                        crate::flutter_ffi::main_load_lan_peers();
                        last_write_time = Some(Instant::now());
                    }
                }
                None => {
                    break
                }
            }
        }
    }

    config::LanPeers::store(&peers);
    #[cfg(feature = "flutter")]
    crate::flutter_ffi::main_load_lan_peers();
    pin_shop_stations(&shop_ids);
    Ok(())
}

#[cfg(not(target_os = "ios"))]
/// What a station puts in its discovery answer: the tags of the PCs allowed to
/// open it, derived from the shop public keys it was given. A timer PC
/// advertises nothing.
fn shop_discovery_misc() -> String {
    if !Config::get_option(shop::OPTION_SHOP_SECRET_KEY).is_empty() {
        return String::new();
    }
    shop::encode_discovery_misc(&shop::station_tags(&Config::get_option(
        shop::OPTION_SHOP_PUBLIC_KEY,
    )))
}

/// Remembers newly found stations of this shop. They are listed in their own
/// "LAN" section on the home page, kept out of Favorites and the history.
fn pin_shop_stations(found: &[String]) {
    if found.is_empty() {
        return;
    }
    let mut known = shop::parse_peer_list(&LocalConfig::get_option(shop::OPTION_SHOP_PEERS));
    let mut changed = false;
    for id in found {
        if !known.contains(id) {
            known.push(id.clone());
            changed = true;
            log::info!("Found shop station {} on the LAN", id);
        }
    }
    if changed {
        LocalConfig::set_option(shop::OPTION_SHOP_PEERS.to_owned(), known.join(","));
        // Redraw the home page: Shop PCs, and Recent without them.
        #[cfg(feature = "flutter")]
        {
            crate::flutter_ffi::main_load_lan_peers();
            crate::flutter_ffi::main_load_recent_peers();
        }
    }
}

/// Local option: IDs of LAN PCs the owner said not to add to the shop, so
/// they aren't asked about again.
const OPTION_SHOP_DECLINED: &str = "timedesk-shop-declined";

/// The shop public key, for a timer PC to hand to a PC it adds to the shop.
/// Empty on any machine that isn't a shop timer PC.
pub fn shop_public_key() -> String {
    if Config::get_option(shop::OPTION_SHOP_SECRET_KEY).is_empty() {
        return String::new();
    }
    Config::get_option(shop::OPTION_SHOP_PUBLIC_KEY)
}

/// True when this timer PC should offer to add `peer_id` to its shop: it's a
/// Timedesk PC found on the LAN that isn't in the shop yet and that the owner
/// hasn't already said no to.
pub fn shop_pair_candidate(peer_id: &str) -> bool {
    if shop_public_key().is_empty() {
        return false;
    }
    let id = peer_id.to_owned();
    if shop::parse_peer_list(&LocalConfig::get_option(shop::OPTION_SHOP_PEERS)).contains(&id)
        || shop::parse_peer_list(&LocalConfig::get_option(OPTION_SHOP_DECLINED)).contains(&id)
    {
        return false;
    }
    config::LanPeers::load()
        .peers
        .iter()
        .any(|p| p.id == peer_id)
}

/// Remembers that the owner doesn't want `peer_id` in the shop.
pub fn decline_shop_pair(peer_id: &str) {
    let mut declined = shop::parse_peer_list(&LocalConfig::get_option(OPTION_SHOP_DECLINED));
    if !declined.iter().any(|x| x == peer_id) {
        declined.push(peer_id.to_owned());
        LocalConfig::set_option(OPTION_SHOP_DECLINED.to_owned(), declined.join(","));
    }
}

/// Records `peer_id` as a shop PC after it agreed to join the shop.
pub fn add_shop_peer(peer_id: &str) {
    pin_shop_stations(&[peer_id.to_owned()]);
}

/// IDs of this shop's stations found on the LAN; empty on any machine that
/// doesn't hold the shop secret key.
pub fn shop_peer_ids() -> Vec<String> {
    if Config::get_option(shop::OPTION_SHOP_SECRET_KEY).is_empty() {
        return Vec::new();
    }
    shop::parse_peer_list(&LocalConfig::get_option(shop::OPTION_SHOP_PEERS))
}

/// The signed login this shop server sends to `peer_id` for one connection,
/// when `peer_id` is one of the shop's stations found on the LAN. `None`
/// otherwise, including on every machine that doesn't hold the secret key.
pub fn shop_login_for(peer_id: &str, salt: &str, challenge: &str) -> Option<Vec<u8>> {
    let secret_key = Config::get_option(shop::OPTION_SHOP_SECRET_KEY);
    if secret_key.is_empty() {
        return None;
    }
    let known = shop::parse_peer_list(&LocalConfig::get_option(shop::OPTION_SHOP_PEERS));
    if !known.iter().any(|x| x == peer_id) {
        return None;
    }
    shop::sign_login(&secret_key, peer_id, salt, challenge)
}

/// Remembers the identity key of shop station `peer_id`, verified through
/// the Timedesk server, so later connections can go straight over the LAN.
/// Does nothing unless this is a shop server and `peer_id` one of its stations.
pub fn remember_shop_station_key(peer_id: &str, pk: &[u8]) {
    if Config::get_option(shop::OPTION_SHOP_SECRET_KEY).is_empty() {
        return;
    }
    let known = shop::parse_peer_list(&LocalConfig::get_option(shop::OPTION_SHOP_PEERS));
    if !known.iter().any(|x| x == peer_id) {
        return;
    }
    let Some(pk_hex) = shop::identity_key_hex(pk) else {
        return;
    };
    let mut keys =
        shop::parse_station_keys(&LocalConfig::get_option(shop::OPTION_SHOP_STATION_KEYS));
    if keys.get(peer_id) == Some(&pk_hex) {
        return;
    }
    log::info!("Remembered identity key of shop station {}", peer_id);
    keys.insert(peer_id.to_owned(), pk_hex);
    LocalConfig::set_option(
        shop::OPTION_SHOP_STATION_KEYS.to_owned(),
        shop::encode_station_keys(&keys),
    );
}

/// Where to reach shop station `peer_id` directly: a LAN address it answered
/// discovery from, and its remembered identity key. `None` unless this is a
/// shop server that has reached the station through the Timedesk server once.
pub fn shop_direct_target(peer_id: &str) -> Option<(String, [u8; 32])> {
    if Config::get_option(shop::OPTION_SHOP_SECRET_KEY).is_empty() {
        return None;
    }
    let known = shop::parse_peer_list(&LocalConfig::get_option(shop::OPTION_SHOP_PEERS));
    if !known.iter().any(|x| x == peer_id) {
        return None;
    }
    let keys = shop::parse_station_keys(&LocalConfig::get_option(shop::OPTION_SHOP_STATION_KEYS));
    let pk = shop::identity_key_bytes(keys.get(peer_id)?)?;
    let ip = config::LanPeers::load()
        .peers
        .into_iter()
        .find(|p| p.id == peer_id)?
        .ip_mac
        .into_keys()
        .find(|ip| shop::is_lan_ip_str(ip))?;
    Some((ip, pk))
}

/// On a shop server, scans the LAN shortly after start and then every few
/// minutes so new stations get pinned without opening the Discovered tab.
/// Does nothing on machines without the shop secret key. Safe to call more
/// than once.
pub fn start_shop_discovery() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| {
            // Give the UI time to sync options from the service first.
            std::thread::sleep(std::time::Duration::from_secs(5));
            loop {
                if !Config::get_option(shop::OPTION_SHOP_SECRET_KEY).is_empty() {
                    allow_err!(discover());
                }
                std::thread::sleep(std::time::Duration::from_secs(5 * 60));
            }
        });
    });
}
