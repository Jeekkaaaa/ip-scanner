//! SNMP v2c: обход таблицы (GetBulk) по UDP 161. Только чтение, только то,
//! что нужно карте. BER-кодек свой, небольшой: тянуть ради этого библиотеку
//! не стоит, а разбор чужих ответов здесь же проверяется на границы.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use scanner_core::snmp::SnmpValue;
use tokio::net::UdpSocket;

const TIMEOUT: Duration = Duration::from_millis(1200);
const MAX_REPETITIONS: u8 = 25;
/// Строк в одной таблице больше не читаем: у больших коммутаторов FDB огромная.
const MAX_ROWS: usize = 20_000;

// ---------- Кодирование ----------

fn len(out: &mut Vec<u8>, n: usize) {
    if n < 0x80 {
        out.push(n as u8);
    } else {
        let bytes: Vec<u8> = n
            .to_be_bytes()
            .into_iter()
            .skip_while(|b| *b == 0)
            .collect();
        out.push(0x80 | bytes.len() as u8);
        out.extend(bytes);
    }
}

fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    len(&mut out, body.len());
    out.extend_from_slice(body);
    out
}

fn int(v: i64) -> Vec<u8> {
    let mut b = v.to_be_bytes().to_vec();
    while b.len() > 1 && ((b[0] == 0 && b[1] & 0x80 == 0) || (b[0] == 0xff && b[1] & 0x80 != 0)) {
        b.remove(0);
    }
    tlv(0x02, &b)
}

fn oid(parts: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    if parts.len() >= 2 {
        b.push((parts[0] * 40 + parts[1]) as u8);
    }
    for &p in parts.iter().skip(2) {
        let mut chunk = vec![(p & 0x7f) as u8];
        let mut v = p >> 7;
        while v > 0 {
            chunk.push(0x80 | (v & 0x7f) as u8);
            v >>= 7;
        }
        chunk.reverse();
        b.extend(chunk);
    }
    tlv(0x06, &b)
}

/// GetBulkRequest: один varbind с OID, с которого продолжить.
pub fn bulk_request(id: i32, community: &str, from: &[u32]) -> Vec<u8> {
    let varbind = tlv(0x30, &[oid(from), vec![0x05, 0x00]].concat());
    let varbinds = tlv(0x30, &varbind);
    let pdu = tlv(
        0xA5,
        &[
            int(id.into()),
            int(0),
            int(MAX_REPETITIONS.into()),
            varbinds,
        ]
        .concat(),
    );
    tlv(
        0x30,
        &[int(1), tlv(0x04, community.as_bytes()), pdu].concat(),
    )
}

// ---------- Разбор ----------

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(b: &'a [u8]) -> Self {
        Self { b, pos: 0 }
    }

    fn done(&self) -> bool {
        self.pos >= self.b.len()
    }

    /// Следующий элемент: тег и тело.
    fn next(&mut self) -> Option<(u8, &'a [u8])> {
        let tag = *self.b.get(self.pos)?;
        let first = *self.b.get(self.pos + 1)? as usize;
        let mut p = self.pos + 2;
        let n = if first & 0x80 == 0 {
            first
        } else {
            let k = first & 0x7f;
            if k == 0 || k > 4 {
                return None;
            }
            let mut n = 0usize;
            for _ in 0..k {
                n = (n << 8) | *self.b.get(p)? as usize;
                p += 1;
            }
            n
        };
        let body = self.b.get(p..p.checked_add(n)?)?;
        self.pos = p + n;
        Some((tag, body))
    }
}

fn parse_int(b: &[u8]) -> Option<i64> {
    if b.is_empty() || b.len() > 8 {
        return None;
    }
    let mut v: i64 = if b[0] & 0x80 != 0 { -1 } else { 0 };
    for x in b {
        v = (v << 8) | *x as i64;
    }
    Some(v)
}

fn parse_uint(b: &[u8]) -> Option<i64> {
    if b.len() > 9 {
        return None;
    }
    Some(b.iter().fold(0i64, |v, x| (v << 8) | *x as i64))
}

fn parse_oid(b: &[u8]) -> Option<Vec<u32>> {
    let first = *b.first()?;
    let mut out = vec![
        u32::from(first / 40).min(2),
        u32::from(first) - 40 * u32::from(first / 40).min(2),
    ];
    let mut v: u32 = 0;
    for x in &b[1..] {
        v = v.checked_mul(128)? | u32::from(x & 0x7f);
        if x & 0x80 == 0 {
            out.push(v);
            v = 0;
        }
    }
    Some(out)
}

fn value(tag: u8, body: &[u8]) -> SnmpValue {
    match tag {
        0x02 => parse_int(body).map_or(SnmpValue::Other, SnmpValue::Int),
        0x04 => SnmpValue::Bytes(body.to_vec()),
        0x06 => parse_oid(body).map_or(SnmpValue::Other, SnmpValue::Oid),
        0x40 if body.len() == 4 => SnmpValue::Ip(Ipv4Addr::new(body[0], body[1], body[2], body[3])),
        0x41..=0x43 | 0x46 => parse_uint(body).map_or(SnmpValue::Other, SnmpValue::Int),
        0x80..=0x82 => SnmpValue::End,
        _ => SnmpValue::Other,
    }
}

/// Ответ: id запроса, код ошибки и пары OID — значение.
/// Строки ответа: OID и значение.
pub type Rows = Vec<(Vec<u32>, SnmpValue)>;

pub fn parse_response(msg: &[u8]) -> Option<(i32, i64, Rows)> {
    let mut top = Reader::new(msg);
    let (0x30, body) = top.next()? else {
        return None;
    };
    let mut r = Reader::new(body);
    let _version = r.next()?;
    let _community = r.next()?;
    let (0xA2, pdu) = r.next()? else { return None };
    let mut p = Reader::new(pdu);
    let (_, id) = p.next()?;
    let (_, status) = p.next()?;
    let _index = p.next()?;
    let (0x30, list) = p.next()? else { return None };
    let id = parse_int(id)? as i32;
    let status = parse_int(status)?;
    let mut out = Vec::new();
    let mut vl = Reader::new(list);
    while !vl.done() {
        let (0x30, vb) = vl.next()? else { return None };
        let mut v = Reader::new(vb);
        let (0x06, o) = v.next()? else { return None };
        let (tag, val) = v.next()?;
        out.push((parse_oid(o)?, value(tag, val)));
    }
    Some((id, status, out))
}

// ---------- Обход ----------

/// Все строки поддерева `root`. `None` — устройство не ответило (нет SNMP или
/// не та community); пустой список — ответило, но такой таблицы нет.
pub async fn walk(
    ip: Ipv4Addr,
    community: &str,
    root: &[u32],
) -> Option<Vec<(Vec<u32>, SnmpValue)>> {
    walk_at(SocketAddrV4::new(ip, 161), community, root).await
}

async fn walk_at(
    to: SocketAddrV4,
    community: &str,
    root: &[u32],
) -> Option<Vec<(Vec<u32>, SnmpValue)>> {
    let ip = *to.ip();
    let bind = if ip.is_loopback() {
        "127.0.0.1:0"
    } else {
        "0.0.0.0:0"
    };
    let sock = UdpSocket::bind(bind).await.ok()?;
    let mut out = Vec::new();
    let mut from = root.to_vec();
    let mut id: i32 = (u32::from(ip) as i32 & 0x7fff_0000) | 1;
    let mut answered = false;
    loop {
        id = id.wrapping_add(1) & 0x7fff_ffff;
        let req = bulk_request(id, community, &from);
        let mut got = None;
        for _ in 0..2 {
            sock.send_to(&req, to).await.ok()?;
            let mut buf = vec![0u8; 65_535];
            let Ok(Ok((n, src))) = tokio::time::timeout(TIMEOUT, sock.recv_from(&mut buf)).await
            else {
                continue;
            };
            if src != std::net::SocketAddr::V4(to) {
                continue;
            }
            if let Some((rid, status, rows)) = parse_response(&buf[..n])
                && rid == id
            {
                got = Some((status, rows));
                break;
            }
        }
        let (status, rows) = match got {
            Some(g) => g,
            None if answered => return Some(out),
            None => return None,
        };
        answered = true;
        if status != 0 || rows.is_empty() {
            return Some(out);
        }
        let mut last = None;
        for (o, v) in rows {
            if !o.starts_with(root) || matches!(v, SnmpValue::End) {
                return Some(out);
            }
            last = Some(o.clone());
            out.push((o, v));
        }
        match last {
            // Устройство вернуло тот же OID — дальше не пойдём, иначе кольцо.
            Some(l) if l > from => from = l,
            _ => return Some(out),
        }
        if out.len() >= MAX_ROWS {
            return Some(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oid_round_trip() {
        let parts = [1, 3, 6, 1, 2, 1, 17, 7, 1, 2, 2, 1, 2, 4095, 300000];
        let enc = oid(&parts);
        assert_eq!(parse_oid(&enc[2..]).unwrap(), parts.to_vec());
    }

    #[test]
    fn request_layout() {
        let r = bulk_request(7, "public", &[1, 3, 6, 1, 2, 1, 1]);
        assert_eq!(r[0], 0x30);
        assert!(r.windows(6).any(|w| w == b"public"));
        // Тег PDU GetBulk.
        assert!(r.contains(&0xA5));
    }

    #[test]
    fn parses_response_and_rejects_garbage() {
        // Ответ: id 7, без ошибки, две строки: Counter и OCTET STRING.
        let vb1 = tlv(
            0x30,
            &[
                oid(&[1, 3, 6, 1, 2, 1, 2, 2, 1, 2, 1]),
                tlv(0x04, b"ge-0/0/1"),
            ]
            .concat(),
        );
        let vb2 = tlv(
            0x30,
            &[
                oid(&[1, 3, 6, 1, 2, 1, 17, 4, 3, 1, 2, 0, 17, 50, 1, 2, 3]),
                tlv(0x02, &[5]),
            ]
            .concat(),
        );
        let pdu = tlv(
            0xA2,
            &[int(7), int(0), int(0), tlv(0x30, &[vb1, vb2].concat())].concat(),
        );
        let msg = tlv(0x30, &[int(1), tlv(0x04, b"public"), pdu].concat());
        let (id, status, rows) = parse_response(&msg).unwrap();
        assert_eq!((id, status, rows.len()), (7, 0, 2));
        assert_eq!(rows[0].1, SnmpValue::Bytes(b"ge-0/0/1".to_vec()));
        assert_eq!(rows[1].1, SnmpValue::Int(5));

        // Обрезанный ответ и длина за пределами буфера — None, без паники.
        for cut in 0..msg.len() {
            let _ = parse_response(&msg[..cut]);
        }
        assert!(parse_response(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff]).is_none());
    }

    /// Поддельный агент: отдаёт таблицу порциями по `MAX_REPETITIONS`, как настоящий.
    async fn agent(table: Vec<(Vec<u32>, Vec<u8>)>) -> SocketAddrV4 {
        let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = match sock.local_addr().unwrap() {
            std::net::SocketAddr::V4(a) => a,
            _ => unreachable!(),
        };
        tokio::spawn(async move {
            let mut buf = vec![0u8; 4096];
            loop {
                let Ok((n, from)) = sock.recv_from(&mut buf).await else {
                    return;
                };
                // Запрос: SEQUENCE { version, community, GetBulk { id, 0, max, varbinds } }.
                let mut top = Reader::new(&buf[..n]);
                let (_, body) = top.next().unwrap();
                let mut r = Reader::new(body);
                r.next();
                r.next();
                let (_, pdu) = r.next().unwrap();
                let mut p = Reader::new(pdu);
                let (_, id) = p.next().unwrap();
                p.next();
                p.next();
                let (_, vbs) = p.next().unwrap();
                let (_, vb) = Reader::new(vbs).next().unwrap();
                let (_, o) = Reader::new(vb).next().unwrap();
                let start = parse_oid(o).unwrap();
                let rows: Vec<Vec<u8>> = table
                    .iter()
                    .filter(|(k, _)| *k > start)
                    .take(MAX_REPETITIONS as usize)
                    .map(|(k, v)| tlv(0x30, &[oid(k), v.clone()].concat()))
                    .collect();
                let rows = if rows.is_empty() {
                    vec![tlv(0x30, &[oid(&start), vec![0x82, 0]].concat())]
                } else {
                    rows
                };
                let id = parse_int(id).unwrap();
                let resp = tlv(
                    0xA2,
                    &[int(id), int(0), int(0), tlv(0x30, &rows.concat())].concat(),
                );
                let msg = tlv(0x30, &[int(1), tlv(0x04, b"public"), resp].concat());
                let _ = sock.send_to(&msg, from).await;
            }
        });
        addr
    }

    #[tokio::test]
    async fn walks_long_table_in_pages() {
        let root = [1, 3, 6, 1, 2, 1, 17, 4, 3, 1, 2];
        let mut table: Vec<(Vec<u32>, Vec<u8>)> = (0..60u32)
            .map(|i| {
                (
                    [&root[..], &[0, 17, 34, 0, 0, i]].concat(),
                    int(i64::from(i % 8 + 1)),
                )
            })
            .collect();
        // Строка из соседней таблицы: на ней обход должен остановиться.
        table.push((vec![1, 3, 6, 1, 2, 1, 17, 4, 3, 1, 3, 0], int(3)));
        table.sort();
        let addr = agent(table).await;
        let rows = walk_at(addr, "public", &root).await.unwrap();
        assert_eq!(rows.len(), 60);
        assert_eq!(rows[59].1, SnmpValue::Int(59 % 8 + 1));
        assert!(rows.iter().all(|(o, _)| o.starts_with(&root)));
    }

    #[tokio::test]
    async fn silent_host_is_none() {
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = match sock.local_addr().unwrap() {
            std::net::SocketAddr::V4(a) => a,
            _ => unreachable!(),
        };
        assert!(walk_at(addr, "public", &[1, 3, 6]).await.is_none());
    }

    #[test]
    fn negative_and_big_ints() {
        assert_eq!(parse_int(&int(-2)[2..]), Some(-2));
        assert_eq!(parse_int(&int(300)[2..]), Some(300));
        assert_eq!(parse_uint(&[0xff, 0xff, 0xff, 0xff]), Some(4_294_967_295));
    }
}
