//! Действия с устройством и выгрузки: открыть, скопировать, CSV, картинка карты.

use super::*;

impl Ctl {
    pub(super) fn action(&self, kind: &str) {
        let Some(host) = self.st.borrow().selected_host().cloned() else {
            return;
        };
        let ip = host.ip;
        let result = match kind {
            "ssh" => {
                let user = self
                    .ui()
                    .map(|u| u.get_ssh_user().to_string())
                    .unwrap_or_else(|| "root".into());
                self.remember_user(&user);
                let jump = self.jump_for(&host).map(|j| j.ip);
                scanner_actions::ssh_via(ip, &user, 22, jump)
                    .map(|_| ("ssh", format!("{user}@{ip}")))
            }
            "web" => match host.web_url() {
                Some(url) => scanner_actions::web(&url).map(|_| ("web", url)),
                None => return,
            },
            "rdp" => scanner_actions::rdp(ip).map(|_| ("rdp", ip.to_string())),
            "smb" => scanner_actions::shares(ip).map(|_| ("smb", ip.to_string())),
            "wol" => match host.mac {
                Some(mac) => {
                    let bcast = self
                        .broadcast_for(&host.network_id)
                        .unwrap_or(Ipv4Addr::BROADCAST);
                    scanner_actions::wake(&mac, bcast).map(|_| ("wol", mac.to_string()))
                }
                None => return,
            },
            "copy-ip" => {
                self.copy(&ip.to_string());
                return;
            }
            _ => return,
        };
        match result {
            Ok((key, arg)) => self.toast(key, &arg, false),
            Err(e) => self.toast("error", &e.to_string(), true),
        }
    }

    pub(super) fn broadcast_for(&self, net_id: &str) -> Option<Ipv4Addr> {
        let st = self.st.borrow();
        let n = st.nets.iter().find(|n| n.id == net_id)?;
        let host_bits = 32 - u32::from(n.prefix);
        let mask = if host_bits >= 32 {
            u32::MAX
        } else {
            (1u32 << host_bits) - 1
        };
        Some(Ipv4Addr::from(u32::from(n.network()) | mask))
    }

    /// Файл сохранён: сообщение не уходит само, с кнопками «Показать в папке»
    /// и «Копировать путь».
    pub(super) fn toast_file(&self, key: &str, path: &std::path::Path) {
        let p = path.display().to_string();
        self.toast(key, &p, false);
        self.toast_timer.stop();
        if let Some(ui) = self.ui() {
            ui.set_toast_file(p.into());
        }
    }

    pub(super) fn show_folder(&self, path: &str) {
        if let Err(e) = scanner_actions::folder(std::path::Path::new(path)) {
            self.toast("error", &e.to_string(), true);
        }
    }

    pub(super) fn copy(&self, text: &str) {
        let mut slot = self.clipboard.borrow_mut();
        if slot.is_none() {
            *slot = arboard::Clipboard::new().ok();
        }
        // Clipboard держим живым: на Linux содержимое пропадает вместе с ним.
        match slot.as_mut().map(|c| c.set_text(text.to_string())) {
            Some(Ok(())) => self.toast("copied", text, false),
            Some(Err(e)) => self.toast("error", &e.to_string(), true),
            None => self.toast("error", "буфер обмена недоступен", true),
        }
    }

    pub(super) fn remember_user(&self, user: &str) {
        let mut s = self.settings.borrow_mut();
        if s.ssh_user.as_deref() != Some(user) && scanner_actions::valid_user(user) {
            s.ssh_user = Some(user.to_string());
            s.save();
        }
    }

    pub(super) fn export_csv(&self) {
        let (r, part) = {
            let st = self.st.borrow();
            let hosts: Vec<&Host> = st.view.iter().filter_map(|ip| st.hosts.get(ip)).collect();
            // Фильтр или группа: в файл ушли только видимые строки — сказать об этом.
            let part = hosts.len() < st.hosts.len();
            (crate::map_export::save_csv(&hosts, &st.nets), part)
        };
        let key = if part { "saved-csv-part" } else { "saved-csv" };
        match r {
            Ok(path) => self.toast_file(key, &path),
            Err(e) => self.toast("error", &e, true),
        }
    }

    /// Файл импорта Zabbix по найденному — в «Документы».
    pub(super) fn export_zabbix(&self, version: &str) {
        use scanner_core::zabbix;
        let Some(version) = zabbix::Version::parse(version) else {
            return;
        };
        let r = {
            let st = self.st.borrow();
            let hosts: Vec<Host> = st.hosts.values().cloned().collect();
            let opts = zabbix::Options {
                version,
                style: self.settings.borrow().map_style,
                ..zabbix::Options::default()
            };
            let plan = zabbix::plan(&st.nets, &hosts, &self.settings.borrow().wiring, &opts);
            crate::map_export::save_text(
                &format!("zabbix-{}", version.key()),
                "yaml",
                &zabbix::yaml(&plan, version),
            )
        };
        match r {
            Ok(path) => self.toast_file("saved-zabbix", &path),
            Err(e) => self.toast("error", &e, true),
        }
    }

    pub(super) fn export_map(&self) {
        if self.map_dirty.get() {
            self.relayout();
        }
        let Some(ui) = self.ui() else { return };
        let dark = ui.global::<Theme>().get_dark();
        let frames: Vec<crate::MapFrame> = ui.get_map_frames().iter().collect();
        let lines: Vec<String> = ui.get_map_lines().iter().map(|l| l.to_string()).collect();
        let r = crate::map_export::save(
            &ui.get_map_nodes(),
            &ui.get_map_edges(),
            &crate::map_export::Under {
                frames: &frames,
                lines: &lines,
            },
            ui.get_map_width(),
            ui.get_map_height(),
            dark,
        );
        match r {
            Ok(path) => self.toast_file("saved", &path),
            Err(e) => self.toast("error", &e, true),
        }
    }
}
