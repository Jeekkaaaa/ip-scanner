//! Каналы регистраторов: спросить список, разложить плитки, привязать
//! найденные камеры к регистратору на карте.

use super::*;

impl Ctl {
    /// Плитки без кадров: устройства и каналы регистраторов. Канал, камеру
    /// которого нашёл скан, не дублируем: у неё своя плитка.
    pub(super) fn cam_tiles(&self) -> Vec<CamTile> {
        let st = self.st.borrow();
        let chans = self.cams.chans.borrow();
        let mut cams: Vec<&Host> = st.hosts.values().filter(|h| is_cam(h)).collect();
        cams.sort_by_key(|h| h.ip);
        let mut out = Vec::new();
        for h in cams {
            let tile = |ch: u16, name: &str, kind: &str| CamTile {
                id: Key { ip: h.ip, ch }.id().into(),
                ip: h.ip.to_string().into(),
                channel: i32::from(ch),
                name: name.into(),
                kind: kind.into(),
                ..CamTile::default()
            };
            if let Some(Chans::Got(list)) = chans.get(&h.ip)
                && !list.is_empty()
            {
                for c in list {
                    let found =
                        c.ip.is_some_and(|ip| ip != h.ip && st.hosts.get(&ip).is_some_and(is_cam));
                    if !found {
                        out.push(tile(c.no, c.name.as_deref().unwrap_or(""), "camera"));
                    }
                }
                continue;
            }
            out.push(tile(0, h.display_name().unwrap_or(""), h.kind.key()));
        }
        out
    }

    /// Камерам, которые пишет регистратор, — `via`: на карте они под ним.
    pub(super) fn apply_links(&self) {
        let links: Vec<(Ipv4Addr, Ipv4Addr)> = self
            .cams
            .chans
            .borrow()
            .iter()
            .filter_map(|(rec, c)| match c {
                Chans::Got(list) => Some((*rec, list)),
                _ => None,
            })
            .flat_map(|(rec, list)| list.iter().filter_map(move |c| Some((c.ip?, rec))))
            .filter(|(cam, rec)| cam != rec)
            .collect();
        if links.is_empty() {
            return;
        }
        let mut changed = false;
        {
            let mut st = self.st.borrow_mut();
            for (cam, rec) in links {
                if let Some(h) = st.hosts.get_mut(&cam)
                    && is_cam(h)
                {
                    let info = h.camera.get_or_insert_with(CamInfo::default);
                    if info.via != Some(rec) {
                        info.via = Some(rec);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.map_dirty.set(true);
            self.map_at.set(None);
            self.maybe_relayout();
        }
    }

    /// Регистраторы, у которых ещё не спрашивали каналы.
    pub(super) fn ask_channels(&self) {
        let need: Vec<Ipv4Addr> = {
            let st = self.st.borrow();
            let chans = self.cams.chans.borrow();
            st.hosts
                .values()
                .filter(|h| is_cam(h) && is_recorder(h) && !chans.contains_key(&h.ip))
                .map(|h| h.ip)
                .collect()
        };
        for ip in need {
            self.cams.chans.borrow_mut().insert(ip, Chans::Asking);
            if self.is_demo() {
                let list = self.demo_channels(ip);
                self.put_channels(ip, Ok(list));
                continue;
            }
            let info = self.cam_info(ip);
            let creds = self.creds_for(ip, &info);
            let (tx, sem) = (self.cams.tx.clone(), self.cams.sem.clone());
            self.rt.spawn(async move {
                let _permit = sem.acquire().await;
                let got = recorder::channels(ip, &info, &creds).await;
                let _ = tx.send(Msg::Channels { ip, got });
            });
        }
    }

    pub(super) fn put_channels(&self, ip: Ipv4Addr, got: Result<Vec<Channel>, SnapError>) {
        let state = match got {
            Ok(list) => Chans::Got(list),
            Err(e) => {
                if matches!(e, SnapError::Auth | SnapError::Plain) {
                    self.cams.denied.borrow_mut().insert(ip, e);
                }
                Chans::Failed
            }
        };
        self.cams.chans.borrow_mut().insert(ip, state);
        self.sync_cams();
    }

    /// Демо: четыре канала, первый пишет первую камеру той же сети.
    fn demo_channels(&self, ip: Ipv4Addr) -> Vec<Channel> {
        let st = self.st.borrow();
        let net = st.hosts.get(&ip).map(|h| h.network_id.clone());
        let first = st
            .hosts
            .values()
            .filter(|h| is_cam(h) && !is_recorder(h) && Some(&h.network_id) == net.as_ref())
            .map(|h| h.ip)
            .min();
        (1..=4)
            .map(|no| Channel {
                no,
                name: None,
                ip: if no == 1 { first } else { None },
                profile: None,
            })
            .collect()
    }
}
