//! Оркестратор скана: живые адреса → подробности → тип устройства.
//!
//! Два этапа с разными лимитами одновременности: проверка «жив ли адрес»
//! дешёвая и долго ждёт таймаутов, поэтому её пускаем широко; подробности
//! (порты, имена) открывают много сокетов, их держим уже.

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;

use crate::camera::{self, CamInfo};
use crate::classify::classify;
use crate::listen::{self, Heard};
use crate::mac::Mac;
use crate::model::{Host, NetworkInfo};
use crate::oui;
use crate::pace::{Pace, Rng};
use crate::ports;
use crate::probe::Probes;

/// Как проверять порты. Защита на устройствах (Defender, антивирусы, IDS)
/// считает сканом портов пачку подключений к разным портам за долю секунды.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortMode {
    /// По одному порту с паузой, у восьми устройств сразу. Защита на устройстве
    /// видит только подключения к себе, поэтому важна пауза, а не число устройств.
    #[default]
    Quiet,
    /// Все порты разом у многих устройств: быстро, но защита может заметить.
    Fast,
    /// Без портов: только адреса, MAC, имена. Для чужих сетей.
    Off,
    /// «Без следов»: без портов, адреса вперемешку по одному с паузой 100–300 мс,
    /// в своей сети — только ARP (и сначала то, что уже есть в таблице соседей),
    /// имена — только через DNS-сервер сети. Дольше (/24 — около минуты), находит меньше.
    Stealth,
}

impl PortMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "quiet" => Some(Self::Quiet),
            "fast" => Some(Self::Fast),
            "off" => Some(Self::Off),
            "stealth" => Some(Self::Stealth),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub ports: Vec<u16>,
    pub alive_concurrency: usize,
    pub detail_concurrency: usize,
    /// Пауза между подключениями к портам одного устройства; ноль — все разом.
    pub port_gap: Duration,
    /// Режим «Без следов»: расписание запросов и тихие имена.
    pub pace: Option<Pace>,
}

/// Пауза тихого режима: 24 порта растягиваются примерно на 3,6 с.
pub const QUIET_PORT_GAP: Duration = Duration::from_millis(150);

impl ScanOptions {
    /// Добавить свои порты к стандартному списку (в режиме «без портов» — нет).
    pub fn with_extra_ports(mut self, extra: &[u16]) -> Self {
        if !self.ports.is_empty() {
            for p in extra {
                if !self.ports.contains(p) {
                    self.ports.push(*p);
                }
            }
        }
        self
    }

    pub fn new(mode: PortMode) -> Self {
        // alive_concurrency — сколько адресов ждут ответа одновременно. В тихом
        // режиме не вся подсеть разом: пачка ICMP на /24 — правило «ICMP sweep» у IDS.
        let (ports, alive_concurrency, detail_concurrency, port_gap, pace) = match mode {
            PortMode::Quiet => (ports::default_ports(), 64, 8, QUIET_PORT_GAP, None),
            PortMode::Fast => (ports::default_ports(), 256, 48, Duration::ZERO, None),
            PortMode::Off => (vec![], 256, 16, Duration::ZERO, None),
            PortMode::Stealth => (vec![], 32, 4, Duration::ZERO, Some(Pace::STEALTH)),
        };
        Self {
            ports,
            alive_concurrency,
            detail_concurrency,
            port_gap,
            pace,
        }
    }

    /// Сколько примерно займёт скан `targets` адресов; `None` — быстро, не о чем говорить.
    pub fn estimate(&self, targets: usize) -> Option<Duration> {
        self.pace
            .map(|p| p.estimate(targets) + listen::QUIET + listen::AFTER_ASK)
    }
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self::new(PortMode::default())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScanEvent {
    Started {
        total: usize,
    },
    /// Проверено адресов на «жив ли».
    Progress {
        done: usize,
        total: usize,
    },
    /// Новое устройство или новые сведения о нём (заменяет прежнюю запись по IP).
    Host(Box<Host>),
    Finished {
        found: usize,
        elapsed_ms: u64,
        cancelled: bool,
    },
}

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

struct Ctx<P> {
    probes: Arc<P>,
    opts: ScanOptions,
    tx: mpsc::UnboundedSender<ScanEvent>,
    cancel: CancelToken,
    neighbors: HashMap<Ipv4Addr, Mac>,
    /// «Без следов»: кто сам объявился по mDNS и SSDP.
    heard: HashMap<Ipv4Addr, Heard>,
    gateways: HashSet<Ipv4Addr>,
    dns: HashSet<Ipv4Addr>,
    alive_sem: Semaphore,
    /// Ответы на поиск ONVIF: запускается в начале скана, подробности ждут его.
    onvif: tokio::sync::OnceCell<HashMap<Ipv4Addr, CamInfo>>,
    pacer: Option<tokio::sync::Mutex<Pacer>>,
    detail_sem: Semaphore,
    done: AtomicUsize,
    found: AtomicUsize,
    total: usize,
}

pub async fn scan<P: Probes>(
    probes: Arc<P>,
    nets: Vec<NetworkInfo>,
    opts: ScanOptions,
    tx: mpsc::UnboundedSender<ScanEvent>,
    cancel: CancelToken,
) {
    let started = Instant::now();

    let own: HashSet<Ipv4Addr> = nets
        .iter()
        .filter(|n| !n.is_routed())
        .map(|n| n.addr)
        .collect();
    let mut seen = HashSet::new();
    let mut targets = Vec::new();
    for net in &nets {
        let net = Arc::new(net.clone());
        for ip in net.scan_targets() {
            if !own.contains(&ip) && seen.insert(ip) {
                targets.push((ip, net.clone()));
            }
        }
    }
    let total = targets.len();
    let _ = tx.send(ScanEvent::Started { total });

    let neighbors: HashMap<_, _> = probes.neighbors().await.into_iter().collect();
    // «Без следов»: сначала слушаем, кто объявится сам, — только в своих сетях.
    let heard: HashMap<Ipv4Addr, Heard> = if opts.pace.is_some() {
        listen::collect(&probes.listen().await)
            .into_iter()
            .filter(|(ip, _)| seen.contains(ip))
            .collect()
    } else {
        HashMap::new()
    };
    // «Без следов»: адреса вперемешку; запросы идут через очередь с паузой
    // (честная очередь — в том же порядке, в каком задачи встали в неё).
    let pacer = opts.pace.map(|p| {
        let mut rng = Rng::new(p.seed);
        rng.shuffle(&mut targets);
        tokio::sync::Mutex::new(Pacer {
            pace: p,
            rng,
            next: None,
        })
    });
    let ctx = Arc::new(Ctx {
        alive_sem: Semaphore::new(opts.alive_concurrency.max(1)),
        onvif: tokio::sync::OnceCell::new(),
        pacer,
        detail_sem: Semaphore::new(opts.detail_concurrency.max(1)),
        probes,
        opts,
        tx,
        cancel,
        neighbors,
        heard,
        gateways: nets.iter().filter_map(|n| n.gateway).collect(),
        dns: nets.iter().flat_map(|n| n.dns.iter().copied()).collect(),
        done: AtomicUsize::new(0),
        found: AtomicUsize::new(0),
        total,
    });

    let mut tasks = JoinSet::new();
    {
        // Поиск камер идёт вместе с проверкой адресов, а не после неё.
        let ctx = ctx.clone();
        tasks.spawn(async move {
            onvif(&ctx).await;
        });
    }
    for net in nets.iter().filter(|n| !n.is_routed()) {
        let ctx = ctx.clone();
        let net = net.clone();
        tasks.spawn(async move { this_pc(ctx, net).await });
    }
    for (ip, net) in targets {
        let ctx = ctx.clone();
        tasks.spawn(async move { probe_one(ctx, ip, net).await });
    }
    while tasks.join_next().await.is_some() {}

    let _ = ctx.tx.send(ScanEvent::Finished {
        found: ctx.found.load(Ordering::Relaxed),
        elapsed_ms: started.elapsed().as_millis() as u64,
        cancelled: ctx.cancel.is_cancelled(),
    });
}

async fn this_pc<P: Probes>(ctx: Arc<Ctx<P>>, net: NetworkInfo) {
    let mut host = Host::new(net.addr, net.id.clone());
    host.is_self = true;
    host.mac = net.mac;
    host.rtt_ms = Some(0.0);
    fill_vendor(&mut host);
    ctx.found.fetch_add(1, Ordering::Relaxed);
    send(&ctx, &host);
    details(&ctx, host).await;
}

/// Очередь запросов «Без следов»: следующий — не раньше паузы после предыдущего.
struct Pacer {
    pace: Pace,
    rng: Rng,
    next: Option<tokio::time::Instant>,
}

impl Pacer {
    async fn wait(&mut self) {
        if let Some(at) = self.next {
            tokio::time::sleep_until(at).await;
        }
        let span = self
            .pace
            .gap_max
            .saturating_sub(self.pace.gap_min)
            .as_millis() as u64;
        let gap = self.pace.gap_min + Duration::from_millis(self.rng.below(span + 1));
        self.next = Some(tokio::time::Instant::now() + gap);
    }
}

async fn probe_one<P: Probes>(ctx: Arc<Ctx<P>>, ip: Ipv4Addr, net: Arc<NetworkInfo>) {
    let stealth = ctx.opts.pace.is_some();
    let known = ctx.neighbors.get(&ip).copied().filter(|_| !net.is_routed());
    if let Some(p) = &ctx.pacer
        && known.is_none()
    {
        p.lock().await.wait().await;
    }
    let alive = {
        let Ok(_permit) = ctx.alive_sem.acquire().await else {
            return;
        };
        if ctx.cancel.is_cancelled() {
            return;
        }
        let (ping, mac) = if stealth && known.is_some() {
            // Уже в таблице соседей: ничего не отправляем.
            (None, known)
        } else if stealth && net.is_routed() {
            (ctx.probes.ping(ip).await, None)
        } else if stealth {
            // Своя сеть: только ARP — обычный служебный трафик.
            (None, ctx.probes.resolve_mac(ip, &net).await)
        } else {
            tokio::join!(ctx.probes.ping(ip), ctx.probes.resolve_mac(ip, &net))
        };
        let done = ctx.done.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = ctx.tx.send(ScanEvent::Progress {
            done,
            total: ctx.total,
        });
        (ping.is_some() || mac.is_some() || ctx.heard.contains_key(&ip)).then_some((ping, mac))
    };
    let Some((ping, mac)) = alive else { return };

    let mut host = Host::new(ip, net.id.clone());
    host.mac = mac.or_else(|| ctx.neighbors.get(&ip).copied());
    host.rtt_ms = ping.map(|p| p.rtt_ms);
    host.ttl = ping.and_then(|p| p.ttl);
    host.is_gateway = ctx.gateways.contains(&ip);
    host.is_dns = ctx.dns.contains(&ip);
    fill_vendor(&mut host);
    host.kind = classify(&host);
    ctx.found.fetch_add(1, Ordering::Relaxed);
    send(&ctx, &host);

    details(&ctx, host).await;
}

async fn details<P: Probes>(ctx: &Ctx<P>, mut host: Host) {
    let Ok(_permit) = ctx.detail_sem.acquire().await else {
        return;
    };
    if ctx.cancel.is_cancelled() {
        return;
    }
    let ip = host.ip;
    let p = &ctx.probes;
    if ctx.opts.pace.is_some() {
        // «Без следов»: к самому устройству ничего — имя только у DNS-сервера сети.
        let heard = ctx.heard.get(&ip).cloned().unwrap_or_default();
        host.hostname = p.dns_name(ip).await.or(heard.name);
        host.upnp = heard.upnp;
        host.kind = classify(&host);
        host.complete = true;
        send(ctx, &host);
        return;
    }
    let (name, netbios, open) = tokio::join!(p.reverse_dns(ip), p.netbios_name(ip), async {
        if ctx.opts.ports.is_empty() {
            vec![]
        } else {
            p.open_ports(ip, &ctx.opts.ports, ctx.opts.port_gap).await
        }
    });
    host.hostname = name;
    host.netbios = netbios;
    host.ports = open;

    let http_ports: Vec<u16> = host
        .ports
        .iter()
        .copied()
        .filter(|x| ports::PLAIN_HTTP.contains(x))
        .collect();
    let http = async {
        let mut out = Vec::new();
        for port in http_ports {
            out.push(p.http_info(ip, port).await);
        }
        out
    };
    let ssh = async {
        if host.has_port(22) {
            p.ssh_banner(ip).await
        } else {
            None
        }
    };
    let (http, ssh) = tokio::join!(http, ssh);
    host.http = http.into_iter().flatten().collect();
    host.ssh_banner = ssh;
    host.camera = camera_info(ctx, &host).await;
    host.kind = classify(&host);
    host.complete = true;
    send(ctx, &host);
}

/// Ответы на поиск ONVIF; первый вызов запускает поиск, остальные ждут его.
/// В «Без следов» поиска нет: это запрос всей сети.
async fn onvif<P: Probes>(ctx: &Ctx<P>) -> &HashMap<Ipv4Addr, CamInfo> {
    ctx.onvif
        .get_or_init(|| async {
            if ctx.opts.pace.is_some() || ctx.cancel.is_cancelled() {
                return HashMap::new();
            }
            camera::collect(&ctx.probes.onvif_discover().await)
        })
        .await
}

/// Камера: ответ на поиск ONVIF и RTSP OPTIONS, если открыт 554.
async fn camera_info<P: Probes>(ctx: &Ctx<P>, host: &Host) -> Option<CamInfo> {
    let mut info = onvif(ctx).await.get(&host.ip).cloned();
    if host.has_port(554)
        && let Some(r) = ctx.probes.rtsp_options(host.ip).await
        && let Some(rtsp) = camera::parse_rtsp(&r)
    {
        match &mut info {
            Some(i) => i.merge(rtsp),
            None => info = Some(rtsp),
        }
    }
    if let Some(i) = &mut info
        && i.brand.is_none()
    {
        // Марка по производителю MAC или веб-странице, если устройство о себе молчит.
        let web: Vec<&str> = host
            .http
            .iter()
            .flat_map(|h| [h.title.as_deref(), h.server.as_deref()])
            .flatten()
            .collect();
        let text = format!("{} {}", host.vendor.as_deref().unwrap_or(""), web.join(" "));
        i.brand = camera::brand(&text).map(str::to_owned);
    }
    info
}

fn fill_vendor(host: &mut Host) {
    host.vendor = host.mac.as_ref().and_then(oui::vendor).map(str::to_owned);
}

fn send<P>(ctx: &Ctx<P>, host: &Host) {
    let _ = ctx.tx.send(ScanEvent::Host(Box::new(host.clone())));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DeviceKind, HttpInfo, PingReply};

    struct Fake;

    impl Probes for Fake {
        async fn neighbors(&self) -> Vec<(Ipv4Addr, Mac)> {
            vec![]
        }
        async fn ping(&self, ip: Ipv4Addr) -> Option<PingReply> {
            (ip.octets()[3] == 1).then_some(PingReply {
                rtt_ms: 1.0,
                ttl: Some(64),
            })
        }
        async fn resolve_mac(&self, ip: Ipv4Addr, _: &NetworkInfo) -> Option<Mac> {
            // .7 не отвечает на ping, но отвечает на ARP.
            matches!(ip.octets()[3], 1 | 7).then_some(Mac([0x00, 0x11, 0x32, 0, 0, ip.octets()[3]]))
        }
        async fn reverse_dns(&self, ip: Ipv4Addr) -> Option<String> {
            (ip.octets()[3] == 1).then(|| "gw.lan".into())
        }
        async fn netbios_name(&self, _: Ipv4Addr) -> Option<String> {
            None
        }
        async fn open_ports(&self, ip: Ipv4Addr, _: &[u16], _: Duration) -> Vec<u16> {
            if ip.octets()[3] == 7 {
                vec![5000]
            } else {
                vec![]
            }
        }
        async fn http_info(&self, _: Ipv4Addr, port: u16) -> Option<HttpInfo> {
            Some(HttpInfo {
                port,
                title: Some("Synology DiskStation".into()),
                server: None,
            })
        }
        async fn ssh_banner(&self, _: Ipv4Addr) -> Option<String> {
            None
        }
        async fn onvif_discover(&self) -> Vec<(Ipv4Addr, String)> {
            let xml = "<d:ProbeMatch><d:Scopes>onvif://www.onvif.org/hardware/DS-7608NI-K2</d:Scopes></d:ProbeMatch>";
            vec![(Ipv4Addr::new(192, 168, 0, 7), xml.into())]
        }
    }

    /// Пишет каждое обращение к сети: что, к кому, когда.
    #[derive(Default)]
    struct Recorder(std::sync::Mutex<Vec<(&'static str, Ipv4Addr, Instant)>>);

    impl Recorder {
        fn log(&self, what: &'static str, ip: Ipv4Addr) {
            self.0.lock().unwrap().push((what, ip, Instant::now()));
        }
    }

    impl Probes for Recorder {
        async fn neighbors(&self) -> Vec<(Ipv4Addr, Mac)> {
            vec![(Ipv4Addr::new(10, 0, 0, 2), Mac([0, 0x11, 0x32, 0, 0, 2]))]
        }
        async fn ping(&self, ip: Ipv4Addr) -> Option<PingReply> {
            self.log("ping", ip);
            None
        }
        async fn resolve_mac(&self, ip: Ipv4Addr, _: &NetworkInfo) -> Option<Mac> {
            self.log("arp", ip);
            (ip.octets()[3] == 9).then_some(Mac([0, 0x11, 0x32, 0, 0, 9]))
        }
        async fn reverse_dns(&self, ip: Ipv4Addr) -> Option<String> {
            self.log("mdns", ip);
            None
        }
        async fn dns_name(&self, _: Ipv4Addr) -> Option<String> {
            None
        }
        async fn listen(&self) -> Vec<(Ipv4Addr, crate::listen::Packet)> {
            // .20 объявился по SSDP, на ARP не отвечает; .99 — не из этой сети.
            let notify = "NOTIFY * HTTP/1.1\r\nSERVER: Linux UPnP/1.0 Sonos/80.1\r\n\r\n";
            vec![
                (
                    Ipv4Addr::new(10, 0, 0, 20),
                    crate::listen::Packet::Ssdp(notify.into()),
                ),
                (
                    Ipv4Addr::new(10, 9, 9, 99),
                    crate::listen::Packet::Ssdp(notify.into()),
                ),
            ]
        }
        async fn netbios_name(&self, ip: Ipv4Addr) -> Option<String> {
            self.log("netbios", ip);
            None
        }
        async fn open_ports(&self, ip: Ipv4Addr, _: &[u16], _: Duration) -> Vec<u16> {
            self.log("tcp", ip);
            vec![]
        }
        async fn http_info(&self, ip: Ipv4Addr, _: u16) -> Option<HttpInfo> {
            self.log("tcp", ip);
            None
        }
        async fn ssh_banner(&self, ip: Ipv4Addr) -> Option<String> {
            self.log("tcp", ip);
            None
        }
    }

    #[tokio::test]
    async fn stealth_sends_only_spaced_arp_in_own_net() {
        let net = NetworkInfo {
            id: "eth0".into(),
            name: "eth0".into(),
            addr: Ipv4Addr::new(10, 0, 0, 1),
            prefix: 27,
            mac: None,
            gateway: None,
            gateway_mac: None,
            dns: vec![],
            is_default: true,
            if_index: 1,
        };
        let gap = Duration::from_millis(15);
        let mut opts = ScanOptions::new(PortMode::Stealth);
        opts.pace = Some(Pace {
            gap_min: gap,
            gap_max: gap * 2,
            seed: 3,
        });
        let rec = Arc::new(Recorder::default());
        let (tx, mut rx) = mpsc::unbounded_channel();
        scan(rec.clone(), vec![net], opts, tx, CancelToken::default()).await;
        let log = rec.0.lock().unwrap().clone();

        // Ни ping в своей сети, ни портов, ни NetBIOS и mDNS к устройствам.
        assert!(log.iter().all(|(w, _, _)| *w == "arp"), "{log:?}");
        // .2 уже в таблице соседей — его не спрашиваем, но находим.
        assert!(
            !log.iter()
                .any(|(_, ip, _)| *ip == Ipv4Addr::new(10, 0, 0, 2))
        );
        let mut found = HashSet::new();
        let mut upnp = None;
        while let Ok(ev) = rx.try_recv() {
            if let ScanEvent::Host(h) = ev {
                found.insert(h.ip);
                if h.ip == Ipv4Addr::new(10, 0, 0, 20) && h.complete {
                    upnp = h.upnp.clone();
                }
            }
        }
        assert!(found.contains(&Ipv4Addr::new(10, 0, 0, 2)));
        // Услышан по SSDP — найден без ответа на ARP, с тем, что сказал о себе.
        assert!(found.contains(&Ipv4Addr::new(10, 0, 0, 20)));
        assert!(upnp.is_some_and(|u| u.contains("Sonos")));
        assert!(!found.contains(&Ipv4Addr::new(10, 9, 9, 99)));
        assert!(found.contains(&Ipv4Addr::new(10, 0, 0, 9)));
        // Все остальные адреса — по одному запросу, вперемешку и с паузой.
        assert_eq!(
            log.len(),
            28,
            "30 адресов /27 без себя (.1) и без известного .2"
        );
        let order: Vec<u8> = log.iter().map(|(_, ip, _)| ip.octets()[3]).collect();
        let mut sorted = order.clone();
        sorted.sort();
        assert_ne!(order, sorted, "порядок перемешан");
        for w in log.windows(2) {
            let d = w[1].2 - w[0].2;
            assert!(d + Duration::from_millis(3) >= gap, "пауза {d:?}");
        }
    }

    #[test]
    fn modes_differ_in_pace_and_ports() {
        let quiet = ScanOptions::new(PortMode::Quiet);
        let fast = ScanOptions::new(PortMode::Fast);
        let off = ScanOptions::new(PortMode::Off);
        assert!(quiet.port_gap > Duration::ZERO && quiet.detail_concurrency <= 8);
        assert_eq!(fast.port_gap, Duration::ZERO);
        assert!(off.ports.is_empty());
        assert_eq!(ScanOptions::default().port_gap, quiet.port_gap);
        assert_eq!(PortMode::parse("off"), Some(PortMode::Off));
        let st = ScanOptions::new(PortMode::Stealth);
        assert!(st.ports.is_empty() && st.pace.is_some());
        assert!(
            quiet.alive_concurrency < fast.alive_concurrency,
            "тихо — не вся подсеть разом"
        );
        assert!(st.estimate(254).is_some() && quiet.estimate(254).is_none());
        assert_eq!(PortMode::parse("stealth"), Some(PortMode::Stealth));
    }

    #[tokio::test]
    async fn finds_hosts_and_classifies() {
        let net = NetworkInfo {
            id: "eth0".into(),
            name: "eth0".into(),
            addr: Ipv4Addr::new(192, 168, 0, 10),
            prefix: 24,
            mac: None,
            gateway: Some(Ipv4Addr::new(192, 168, 0, 1)),
            gateway_mac: None,
            dns: vec![],
            is_default: true,
            if_index: 1,
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        scan(
            Arc::new(Fake),
            vec![net],
            ScanOptions::default(),
            tx,
            CancelToken::default(),
        )
        .await;

        let mut last: HashMap<Ipv4Addr, Host> = HashMap::new();
        let mut finished = None;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                ScanEvent::Host(h) => {
                    last.insert(h.ip, *h);
                }
                ScanEvent::Finished { found, .. } => finished = Some(found),
                _ => {}
            }
        }
        assert_eq!(finished, Some(3));
        let gw = &last[&Ipv4Addr::new(192, 168, 0, 1)];
        assert!(gw.is_gateway && gw.complete);
        assert_eq!(gw.kind, DeviceKind::Router);
        assert_eq!(gw.vendor.as_deref(), Some("Synology"));
        // .7 ответил на поиск ONVIF как регистратор — это важнее веб-страницы.
        let rec = &last[&Ipv4Addr::new(192, 168, 0, 7)];
        assert_eq!(rec.kind, DeviceKind::Recorder);
        assert_eq!(rec.display_name(), Some("Synology DiskStation"));
        assert_eq!(
            last[&Ipv4Addr::new(192, 168, 0, 10)].kind,
            DeviceKind::ThisPc
        );
    }
}
