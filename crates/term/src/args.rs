//! Разбор командной строки. Флагов немного, поэтому без библиотеки.

use scanner_core::PortMode;
use scanner_core::query::SortKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Таблица текстом — для глаз и для grep.
    Table,
    /// JSON — для скриптов.
    Json,
    /// CSV для Excel.
    Csv,
    /// Схема рамками текстом.
    Scheme,
    /// Полноэкранный интерфейс.
    Tui,
    /// Файл импорта Zabbix (YAML) для этой версии.
    Zabbix(scanner_core::zabbix::Version),
}

#[derive(Clone, Debug)]
pub struct Args {
    pub mode: Mode,
    pub demo: Option<usize>,
    pub filter: String,
    pub sort: SortKey,
    pub asc: bool,
    /// Какие сети сканировать: имя интерфейса или адрес; пусто — все.
    pub nets: Vec<String>,
    pub user: String,
    pub color: bool,
    pub ports: PortMode,
    /// Свои порты сверх стандартного списка.
    pub extra_ports: Vec<u16>,
    /// Community для SNMP: опросить коммутаторы после скана.
    pub snmp: Option<String>,
    /// API Proxmox: адрес и отпечаток сертификата; токен — из IPSCAN_PVE_TOKEN.
    pub proxmox: Option<String>,
    pub proxmox_pin: Option<[u8; 32]>,
    /// API Portainer: адрес и отпечаток; ключ — из IPSCAN_PORTAINER_KEY.
    pub portainer: Option<String>,
    pub portainer_pin: Option<[u8; 32]>,
    /// Отправить в Zabbix через API (токен — ZABBIX_TOKEN); без `yes` — только предпросмотр.
    pub zabbix_api: Option<String>,
    pub yes: bool,
}

pub const HELP: &str = "\
ipscan — обзор сети в терминале

  ipscan                 полноэкранный режим (таблица и дерево сети)
  ipscan --cli           скан и таблица текстом
  ipscan --json          скан и JSON для скриптов
  ipscan --csv           скан и CSV для Excel (разделитель «;»)
  ipscan --scheme        скан и схема сети рамками (ширина — терминала или 120)
  ipscan --zabbix 7.0    скан и файл импорта Zabbix (6.0–8.0): узлы, группы, шаблоны, карта
                         ipscan --zabbix 7.0 > zabbix.yaml; секретов в файле нет

  -n, --net ИМЯ          только эта сеть: имя интерфейса, адрес или подсеть (можно несколько);
                         подсеть не на интерфейсе (за роутером, VPN) — диапазоном: -n 10.10.0.0/24
  -f, --filter ТЕКСТ     как поиск в окне: IP, имя, производитель, тип, порт
  -s, --sort КЛЮЧ        ip, name, vendor, mac, kind, ports, rtt, port, vlan
  -r, --reverse          обратный порядок
По умолчанию порты проверяются тихо: по одному с паузой, у восьми устройств
сразу. Так скан не похож на атаку для Defender и других защит.

  -u, --user ИМЯ         пользователь SSH в полноэкранном режиме (по умолчанию root)
      --fast             порты быстро, все разом (защита на устройствах может принять за атаку)
      --no-ports         без проверки портов: только адреса, MAC и имена
      --stealth          «без следов»: сначала 6 с слушает mDNS и SSDP (один общий запрос),
                         потом без портов, адреса по одному с паузой 100–300 мс
                         вперемешку, в своей сети только ARP; /24 — около минуты
  -p, --ports СПИСОК     проверить ещё эти порты: -p 3000,9000
      --snmp COMMUNITY   после скана спросить коммутаторы по SNMP v2c, кто за каким портом
                         (только чтение; чтобы не светить в истории — IPSCAN_SNMP_COMMUNITY)
      --proxmox АДРЕС    после скана взять имена ВМ и контейнеров из API Proxmox (по MAC):
                         --proxmox https://192.168.1.20:8006, токен — в IPSCAN_PVE_TOKEN
                         (пользователь@realm!имя=секрет, хватает роли PVEAuditor)
      --proxmox-fingerprint SHA256
                         отпечаток самоподписанного сертификата узла (покажет первая попытка)
      --portainer АДРЕС  после скана взять сети и контейнеры Docker из API Portainer:
                         --portainer https://192.168.1.30:9443, ключ — в IPSCAN_PORTAINER_KEY
                         (My account → Access tokens; только чтение)
      --portainer-fingerprint SHA256
                         отпечаток самоподписанного сертификата Portainer
      --zabbix-api АДРЕС после скана сравнить с Zabbix через API (токен — в ZABBIX_TOKEN):
                         что добавлю, обновлю, не трону; с --yes — отправить и создать
                         дашборд с картой. Чужие узлы (без тега source: ip-scanner) не трогаются
      --no-color         без цвета (так же действует NO_COLOR)
      --demo N           N выдуманных устройств вместо скана
  -V, --version          версия
      --update           проверить выпуск на GitHub и, если новее, поставить его вместо этого
                         файла (подпись проекта и SHA-256 сверяются); сам ipscan не проверяет
  -h, --help             эта справка
";

pub enum Parsed {
    Run(Box<Args>),
    Help,
    Version,
    Update,
}

pub fn parse(mut it: impl Iterator<Item = String>, stdout_tty: bool) -> Result<Parsed, String> {
    let mut a = Args {
        mode: if stdout_tty { Mode::Tui } else { Mode::Table },
        demo: None,
        filter: String::new(),
        sort: SortKey::Ip,
        asc: true,
        nets: vec![],
        user: "root".into(),
        color: stdout_tty && std::env::var_os("NO_COLOR").is_none(),
        ports: PortMode::Quiet,
        extra_ports: vec![],
        snmp: std::env::var("IPSCAN_SNMP_COMMUNITY")
            .ok()
            .filter(|c| !c.is_empty()),
        proxmox: None,
        proxmox_pin: None,
        portainer: None,
        portainer_pin: None,
        zabbix_api: None,
        yes: false,
    };
    while let Some(flag) = it.next() {
        let mut value = |name: &str| it.next().ok_or(format!("после {name} нужно значение"));
        match flag.as_str() {
            "--cli" => a.mode = Mode::Table,
            "--json" => a.mode = Mode::Json,
            "--csv" => a.mode = Mode::Csv,
            "--scheme" => a.mode = Mode::Scheme,
            "--tui" => a.mode = Mode::Tui,
            "--zabbix" => {
                let v = value(&flag)?;
                let ver = scanner_core::zabbix::Version::parse(&v).ok_or(format!(
                    "--zabbix: версия 6.0, 6.2, 6.4, 7.0, 7.2, 7.4 или 8.0, а не {v}"
                ))?;
                a.mode = Mode::Zabbix(ver);
            }
            "-n" | "--net" => a.nets.push(value(&flag)?),
            "-f" | "--filter" => a.filter = value(&flag)?,
            "-s" | "--sort" => {
                let v = value(&flag)?;
                let key = SortKey::parse(&v);
                if key.key() != v {
                    return Err(format!("неизвестный ключ сортировки: {v}"));
                }
                a.sort = key;
            }
            "-r" | "--reverse" => a.asc = false,
            "-u" | "--user" => {
                let v = value(&flag)?;
                if !scanner_actions::valid_user(&v) {
                    return Err("имя пользователя: латиница, цифры, точка, дефис".into());
                }
                a.user = v;
            }
            "--fast" => a.ports = PortMode::Fast,
            "--snmp" => {
                let v = value(&flag)?;
                if v.is_empty() || v.len() > 64 {
                    return Err("--snmp: community от 1 до 64 знаков".into());
                }
                a.snmp = Some(v);
            }
            "-p" | "--ports" => {
                let v = value(&flag)?;
                a.extra_ports = scanner_core::ports::parse_list(&v)?;
            }
            "--no-ports" => a.ports = PortMode::Off,
            "--stealth" => a.ports = PortMode::Stealth,
            "--proxmox" => a.proxmox = Some(value(&flag)?),
            "--proxmox-fingerprint" => {
                let v = value(&flag)?;
                a.proxmox_pin = Some(scanner_probes::https::parse_fingerprint(&v)?);
            }
            "--portainer" => a.portainer = Some(value(&flag)?),
            "--portainer-fingerprint" => {
                let v = value(&flag)?;
                a.portainer_pin = Some(scanner_probes::https::parse_fingerprint(&v)?);
            }
            "--zabbix-api" => a.zabbix_api = Some(value(&flag)?),
            "--yes" => a.yes = true,
            "--no-color" => a.color = false,
            "--demo" => {
                let v = value(&flag)?;
                a.demo = Some(v.parse().map_err(|_| format!("--demo: не число: {v}"))?);
            }
            "-h" | "--help" => return Ok(Parsed::Help),
            "-V" | "--version" => return Ok(Parsed::Version),
            "--update" => return Ok(Parsed::Update),
            other => return Err(format!("неизвестный флаг: {other}\n\n{HELP}")),
        }
    }
    Ok(Parsed::Run(Box::new(a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str], tty: bool) -> Result<Args, String> {
        match parse(args.iter().map(|s| s.to_string()), tty)? {
            Parsed::Run(a) => Ok(*a),
            Parsed::Help => Err("help".into()),
            Parsed::Version => Err("version".into()),
            Parsed::Update => Err("update".into()),
        }
    }

    #[test]
    fn portainer_address_and_pin() {
        let fp = ["AB"; 32].join(":");
        let a = run(
            &[
                "--cli",
                "--portainer",
                "https://10.0.0.5:9443",
                "--portainer-fingerprint",
                &fp,
            ],
            true,
        )
        .unwrap();
        assert_eq!(a.portainer.as_deref(), Some("https://10.0.0.5:9443"));
        assert_eq!(a.portainer_pin, Some([0xab; 32]));
        assert!(run(&["--portainer-fingerprint", "zz"], true).is_err());
    }

    #[test]
    fn version_and_update() {
        assert_eq!(run(&["-V"], true).err().as_deref(), Some("version"));
        assert_eq!(run(&["--update"], false).err().as_deref(), Some("update"));
    }

    #[test]
    fn mode_depends_on_terminal() {
        assert_eq!(run(&[], true).unwrap().mode, Mode::Tui);
        assert_eq!(run(&[], false).unwrap().mode, Mode::Table);
        assert_eq!(run(&["--json"], true).unwrap().mode, Mode::Json);
    }

    #[test]
    fn flags_are_checked() {
        let a = run(&["--cli", "-s", "rtt", "-r", "-n", "eth0"], true).unwrap();
        assert_eq!(a.sort, SortKey::Rtt);
        assert!(!a.asc);
        assert_eq!(a.nets, vec!["eth0"]);
        assert!(run(&["-s", "speed"], true).is_err());
        assert!(run(&["-u", "root;rm"], true).is_err());
        assert!(run(&["--net"], true).is_err());
    }

    #[test]
    fn ports_are_quiet_by_default() {
        assert_eq!(run(&[], true).unwrap().ports, PortMode::Quiet);
        assert_eq!(run(&["--fast"], true).unwrap().ports, PortMode::Fast);
        assert_eq!(run(&["--no-ports"], true).unwrap().ports, PortMode::Off);
        assert_eq!(run(&["--stealth"], true).unwrap().ports, PortMode::Stealth);
        assert!(matches!(
            run(&["--zabbix", "7.0"], true).unwrap().mode,
            Mode::Zabbix(_)
        ));
        assert!(run(&["--zabbix", "5.0"], true).is_err());
    }
}
