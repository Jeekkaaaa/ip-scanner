//! «Как попасть» в карточке: путь, промежуточный узел, команды, туннель.

use super::*;
use crate::{Reach, ReachCmd, ReachStep};
use scanner_core::access;
use scanner_core::topology::host_key;

pub(super) fn wire(ui: &AppWindow, ctl: &Rc<Ctl>) {
    let r = ui.global::<Reach>();
    macro_rules! on {
        ($setter:ident, |$c:ident $(, $arg:ident)*| $body:expr) => {{
            let w = Rc::downgrade(ctl);
            r.$setter(move |$($arg),*| {
                if let Some($c) = w.upgrade() {
                    $body
                }
            });
        }};
    }
    on!(on_show, |c, open| c.show_reach(open));
    on!(on_set_jump, |c, i| c.set_jump(i as usize));
    on!(on_copy, |c, text| c.copy(&text));
    on!(on_tunnel, |c| c.open_tunnel());
    on!(on_open_url, |c, url| match scanner_actions::web(&url) {
        Ok(()) => c.toast("web", &url, false),
        Err(e) => c.toast("error", &e.to_string(), true),
    });
}

impl Ctl {
    pub(super) fn show_reach(&self, open: bool) {
        if let Some(ui) = self.ui() {
            ui.global::<Reach>().set_open(open);
        }
        self.refresh_reach();
    }

    /// Промежуточный узел выбранного устройства, если задан и ещё найден.
    pub(super) fn jump_for(&self, h: &Host) -> Option<Host> {
        let key = self.settings.borrow().jumps.get(&host_key(h)).cloned()?;
        let st = self.st.borrow();
        st.hosts
            .values()
            .find(|j| host_key(j) == key && j.ip != h.ip)
            .cloned()
    }

    fn set_jump(&self, i: usize) {
        let Some(h) = self.st.borrow().selected_host().cloned() else {
            return;
        };
        let jump = i
            .checked_sub(1)
            .and_then(|k| self.jump_items.borrow().get(k).copied())
            .and_then(|ip| self.st.borrow().hosts.get(&ip).map(host_key));
        {
            let mut s = self.settings.borrow_mut();
            match jump {
                Some(j) => s.jumps.insert(host_key(&h), j),
                None => s.jumps.remove(&host_key(&h)),
            };
            s.save();
        }
        self.refresh_reach();
    }

    /// Пересчитать путь и команды; закрытый «Как попасть» снимает путь с карты.
    pub(super) fn refresh_reach(&self) {
        let Some(ui) = self.ui() else { return };
        let r = ui.global::<Reach>();
        let host = self.st.borrow().selected_host().cloned();
        let Some(h) = host.filter(|_| r.get_open()) else {
            r.set_open(false);
            if self.st.borrow_mut().path.take().is_some() {
                self.path_changed();
            }
            return;
        };
        let jump = self.jump_for(&h);
        let user = ui.get_ssh_user().to_string();
        let user = if scanner_actions::valid_user(&user) {
            user
        } else {
            "root".into()
        };
        let (steps, items) = {
            let st = self.st.borrow();
            let settings = self.settings.borrow();
            let steps = access::path(&st.nets, &st.hosts, &settings.wiring, &h, jump.as_ref());
            (steps, access::candidates(&st.hosts, &h))
        };
        let label = |ip: &Ipv4Addr| {
            let st = self.st.borrow();
            match st.hosts.get(ip).and_then(|x| x.display_name()) {
                Some(n) => format!("{n} · {ip}"),
                None => ip.to_string(),
            }
        };
        let mut options: Vec<SharedString> = vec![crate::i18n::t("Напрямую").into()];
        options.extend(items.iter().map(|ip| label(ip).into()));
        let index = jump
            .as_ref()
            .and_then(|j| items.iter().position(|ip| *ip == j.ip))
            .map_or(0, |p| p + 1);

        let rows: Vec<ReachStep> = steps
            .iter()
            .map(|s| ReachStep {
                kind: s.kind.key().into(),
                name: s.name.clone().into(),
                ip: s.ip.map(|a| a.to_string()).unwrap_or_default().into(),
                port: s.port.clone().unwrap_or_default().into(),
            })
            .collect();
        let cmds: Vec<ReachCmd> = access::commands(&h, &user, jump.as_ref())
            .into_iter()
            .map(|c| ReachCmd {
                kind: c.kind.key().into(),
                text: c.text.into(),
                then: c.then.unwrap_or_default().into(),
            })
            .collect();
        r.set_target(
            h.display_name()
                .map_or_else(|| h.ip.to_string(), str::to_owned)
                .into(),
        );
        r.set_steps(ModelRc::new(VecModel::from(rows)));
        r.set_cmds(ModelRc::new(VecModel::from(cmds)));
        r.set_jump_options(ModelRc::new(VecModel::from(options)));
        r.set_jump_index(index as i32);
        r.set_tunnel_url(
            jump.as_ref()
                .and_then(|_| access::tunnel_url(&h))
                .unwrap_or_default()
                .into(),
        );
        *self.jump_items.borrow_mut() = items;

        let path: HashSet<Ipv4Addr> = steps.iter().filter_map(|s| s.ip).collect();
        let changed = self.st.borrow().path.as_ref() != Some(&path);
        if changed {
            self.st.borrow_mut().path = Some(path);
            self.path_changed();
        }
    }

    fn path_changed(&self) {
        self.map_refit.set(true);
        self.map_dirty.set(true);
        self.map_at.set(None);
        self.maybe_relayout();
    }

    /// Туннель к веб-интерфейсу через узел — в терминале, там же вход на узел.
    fn open_tunnel(&self) {
        let Some(h) = self.st.borrow().selected_host().cloned() else {
            return;
        };
        let (Some(j), Some((port, _))) = (self.jump_for(&h), access::web_port(&h)) else {
            return;
        };
        let user = self
            .ui()
            .map(|u| u.get_ssh_user().to_string())
            .unwrap_or_else(|| "root".into());
        let local = access::local_port(port);
        match scanner_actions::tunnel(h.ip, port, local, &user, j.ip) {
            Ok(()) => self.toast(
                "tunnel",
                &format!("localhost:{local} → {}:{port}", h.ip),
                false,
            ),
            Err(e) => self.toast("error", &e.to_string(), true),
        }
    }
}
