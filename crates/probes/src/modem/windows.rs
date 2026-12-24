//! Mobile Broadband: COM `IMbnInterface` и WinRT `MobileBroadbandModem`.
//! Прав администратора не нужно. Вызовы блокирующие и зависят от драйвера
//! модема, поэтому каждый источник — в своём потоке и со своим сроком: завис
//! один — остаётся ответ другого.

use std::time::Duration;

use scanner_core::lte::Info;
use scanner_core::lte::mbn::{self, Cell, Raw};
use windows::Networking::NetworkOperators::{MobileBroadbandModem, MobileBroadbandNetwork};
use windows::Win32::NetworkManagement::MobileBroadband::{
    IMbnConnectionProfileManager, IMbnInterface, IMbnInterfaceManager, IMbnRegistration,
    MBN_ACTIVATION_STATE, MBN_REGISTER_STATE_HOME, MBN_REGISTER_STATE_PARTNER,
    MBN_REGISTER_STATE_ROAMING, MbnConnectionProfileManager, MbnInterfaceManager,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, SAFEARRAY,
};
use windows::Win32::System::Ole::{
    SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::core::{BSTR, IUnknown, Interface, PCWSTR};

const TIMEOUT: Duration = Duration::from_secs(5);

/// LTE-модем этого компьютера; `None` — модема нет или он молчит.
pub async fn local() -> Option<Info> {
    let (com, winrt) = tokio::join!(ask(from_com), ask(from_winrt));
    mbn::merge(com, winrt)
}

async fn ask(f: fn() -> Option<Raw>) -> Option<Info> {
    let run = tokio::task::spawn_blocking(move || {
        let _com = Com::init()?;
        f()
    });
    let raw = tokio::time::timeout(TIMEOUT, run).await.ok()?.ok()??;
    mbn::info(raw)
}

/// COM в этом потоке, пока жив объект. Интерфейсы должны уйти раньше него.
struct Com;

impl Com {
    fn init() -> Option<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .is_ok()
            .then_some(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Модем в сети оператора, а если такого нет — первый.
fn from_com() -> Option<Raw> {
    unsafe {
        let mgr: IMbnInterfaceManager =
            CoCreateInstance(&MbnInterfaceManager, None, CLSCTX_ALL).ok()?;
        let all = interfaces(mgr.GetInterfaces().ok()?);
        let modem = all.iter().find(|i| registered(i)).or(all.first())?;
        let mut raw = Raw {
            subscriber: modem
                .GetSubscriberInformation()
                .and_then(|s| s.SubscriberID())
                .ok()
                .map(|s| s.to_string()),
            apn: apn(modem),
            ..Raw::default()
        };
        if registered(modem)
            && let Ok(r) = modem.cast::<IMbnRegistration>()
        {
            raw.operator = r.GetProviderName().ok().map(|s| s.to_string());
            raw.provider_id = r.GetProviderID().ok().map(|s| s.to_string());
            raw.data_class = r.GetCurrentDataClass().unwrap_or(0);
        }
        Some(raw)
    }
}

fn registered(i: &IMbnInterface) -> bool {
    let state = i
        .cast::<IMbnRegistration>()
        .and_then(|r| unsafe { r.GetRegisterState() });
    state.is_ok_and(|s| {
        [
            MBN_REGISTER_STATE_HOME,
            MBN_REGISTER_STATE_ROAMING,
            MBN_REGISTER_STATE_PARTNER,
        ]
        .contains(&s)
    })
}

/// Модемы из массива COM; сам массив освобождаем.
///
/// # Safety
/// `array` — из `GetInterfaces`: одномерный, элементы — интерфейсы COM.
unsafe fn interfaces(array: *mut SAFEARRAY) -> Vec<IMbnInterface> {
    let mut out = Vec::new();
    if array.is_null() {
        return out;
    }
    unsafe {
        if let (Ok(lo), Ok(hi)) = (SafeArrayGetLBound(array, 1), SafeArrayGetUBound(array, 1)) {
            for i in lo..=hi {
                // Элемент приходит со своей ссылкой, её отпустит `IUnknown`.
                let mut item: Option<IUnknown> = None;
                if SafeArrayGetElement(array, &i, (&raw mut item).cast()).is_ok()
                    && let Some(m) = item.and_then(|u| u.cast().ok())
                {
                    out.push(m);
                }
            }
        }
        let _ = SafeArrayDestroy(array);
    }
    out
}

/// APN профиля, по которому модем подключён сейчас.
fn apn(modem: &IMbnInterface) -> Option<String> {
    unsafe {
        let (mut state, mut name) = (MBN_ACTIVATION_STATE::default(), BSTR::new());
        modem
            .GetConnection()
            .ok()?
            .GetConnectionState(&mut state, &mut name)
            .ok()?;
        if name.is_empty() {
            return None;
        }
        let mgr: IMbnConnectionProfileManager =
            CoCreateInstance(&MbnConnectionProfileManager, None, CLSCTX_ALL).ok()?;
        let xml = mgr
            .GetConnectionProfile(modem, PCWSTR(name.as_ptr()))
            .and_then(|p| p.GetProfileXmlData())
            .ok()?;
        mbn::profile_apn(&xml.to_string())
    }
}

/// Основной модем через WinRT: у него есть сота и RSRP.
fn from_winrt() -> Option<Raw> {
    let modem = MobileBroadbandModem::GetDefault().ok()?;
    let subscriber = modem.DeviceInformation().and_then(|d| d.SubscriberId());
    let mut raw = Raw {
        subscriber: subscriber.ok().map(|s| s.to_string()),
        ..Raw::default()
    };
    if let Ok(net) = modem.CurrentNetwork() {
        raw.operator = net.RegisteredProviderName().ok().map(|s| s.to_string());
        raw.provider_id = net.RegisteredProviderId().ok().map(|s| s.to_string());
        raw.data_class = net.RegisteredDataClass().map_or(0, |c| c.0);
        raw.apn = net.AccessPointName().ok().map(|s| s.to_string());
        raw.cell = cell(&net);
    }
    Some(raw)
}

/// Обслуживающая сота: LTE (у 5G NSA она якорная), иначе 5G.
fn cell(net: &MobileBroadbandNetwork) -> Option<Cell> {
    let cells = net.GetCellsInfoAsync().ok()?.join().ok()?;
    if let Ok(c) = cells.ServingCellsLte().and_then(|v| v.GetAt(0)) {
        return Some(Cell {
            id: c.CellId().and_then(|v| v.Value()).ok().map(i64::from),
            pci: c.PhysicalCellId().and_then(|v| v.Value()).ok(),
            rsrp: c
                .ReferenceSignalReceivedPowerInDBm()
                .and_then(|v| v.Value())
                .ok(),
            rsrq: c
                .ReferenceSignalReceivedQualityInDBm()
                .and_then(|v| v.Value())
                .ok(),
            sinr: None,
        });
    }
    let c = cells.ServingCellsNR().ok()?.GetAt(0).ok()?;
    Some(Cell {
        id: c.CellId().and_then(|v| v.Value()).ok(),
        pci: c.PhysicalCellId().and_then(|v| v.Value()).ok(),
        rsrp: c
            .ReferenceSignalReceivedPowerInDBm()
            .and_then(|v| v.Value())
            .ok(),
        rsrq: c
            .ReferenceSignalReceivedQualityInDBm()
            .and_then(|v| v.Value())
            .ok(),
        sinr: c.SignalToNoiseRatioInDB().and_then(|v| v.Value()).ok(),
    })
}
