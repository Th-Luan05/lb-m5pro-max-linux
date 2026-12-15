use hidapi::{HidApi, HidDevice};
use std::ffi::CString;
use std::sync::Mutex;

pub const VENDOR_ID_COMPX: u16 = 0x3151;
pub const PID_M5PRO_MAX_DONGLE: u16 = 0x4026; // 16422 -> id: 2285
pub const PID_M5PRO_MAX_WIRED: u16 = 0x402D; // 16429 -> id: -2147485933

pub const ID_M5PRO_MAX_DONGLE: i32 = 2285;
pub const ID_M5PRO_MAX_WIRED: i32 = 0x8000_08ED_u32 as i32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub id: i32,
    pub is24: bool,
    pub is_online: bool,
    pub battery: u32,
}

pub struct HidManager {
    api: Mutex<HidApi>,
}

impl HidManager {
    pub fn new() -> Result<Self, String> {
        let api = HidApi::new().map_err(|e| format!("HidApi init error: {e}"))?;
        Ok(Self {
            api: Mutex::new(api),
        })
    }

    /// Enumerate supported Lingbao M5PRO MAX HID vendor interfaces.
    pub fn scan_devices(&self) -> Vec<DiscoveredDevice> {
        let mut api = match self.api.lock() {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };
        if api.refresh_devices().is_err() {
            return Vec::new();
        }

        let mut found = Vec::new();
        for info in api.device_list() {
            if info.vendor_id() != VENDOR_ID_COMPX {
                continue;
            }
            let pid = info.product_id();
            if pid != PID_M5PRO_MAX_DONGLE && pid != PID_M5PRO_MAX_WIRED {
                continue;
            }

            let is_vendor_iface = (info.usage_page() == 0xFFFF && info.usage() == 0x02)
                || info.interface_number() == 2;
            if !is_vendor_iface {
                continue;
            }

            let path = info.path().to_string_lossy().into_owned();
            let (id, is24) = match pid {
                PID_M5PRO_MAX_DONGLE => (ID_M5PRO_MAX_DONGLE, true),
                PID_M5PRO_MAX_WIRED => (ID_M5PRO_MAX_WIRED, false),
                _ => continue,
            };

            let (is_online, battery) = Self::probe_status(&api, info.path(), is24);

            found.push(DiscoveredDevice {
                path,
                vid: info.vendor_id(),
                pid,
                id,
                is24,
                is_online,
                battery,
            });
        }
        found
    }

    fn probe_status(api: &HidApi, path: &std::ffi::CStr, is24: bool) -> (bool, u32) {
        let dev = match api.open_path(path) {
            Ok(d) => d,
            Err(_) => return (false, 0),
        };
        if !is24 {
            return (true, 100);
        }
        // Query battery via FEA_CMD_GET_BATTERY (0x83)
        let mut req = [0u8; 65];
        req[1] = 0x83;
        if dev.send_feature_report(&req).is_err() {
            return (true, 100);
        }
        let mut resp = [0u8; 65];
        match dev.get_feature_report(&mut resp) {
            Ok(n) if n >= 5 => {
                let payload = if n == 65 { &resp[1..65] } else { &resp[..n] };
                if payload[0] == 0x83 {
                    let bat = (payload[1] as u32).min(100);
                    return (true, bat);
                }
                (true, 100)
            }
            _ => (true, 100),
        }
    }

    fn open_by_path(api: &HidApi, device_path: &str) -> Result<HidDevice, String> {
        let cpath = CString::new(device_path)
            .map_err(|e| format!("invalid device path: {e}"))?;
        api.open_path(&cpath)
            .map_err(|e| format!("failed to open HID device {device_path}: {e}"))
    }

    /// Apply checksum mode (`0 = BIT7`, `1 = BIT8`, `2 = NONE`) to a 64-byte payload.
    fn apply_checksum(payload: &mut [u8; 64], checksum_type: i32) {
        match checksum_type {
            0 => {
                // BIT7: byte 7 = (0xFF - sum(bytes 0..7)) & 0xFF
                let sum: u8 = payload[..7].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
                payload[7] = 0xFFu8.wrapping_sub(sum);
            }
            1 => {
                // BIT8: byte 8 = (0xFF - sum(bytes 0..8)) & 0xFF
                let sum: u8 = payload[..8].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
                payload[8] = 0xFFu8.wrapping_sub(sum);
            }
            _ => {}
        }
    }

    pub fn send_feature(
        &self,
        device_path: &str,
        msg: &[u8],
        checksum_type: i32,
    ) -> Result<(), String> {
        let api = self.api.lock().map_err(|e| format!("hid lock error: {e}"))?;
        let dev = Self::open_by_path(&api, device_path)?;

        let mut payload = [0u8; 64];
        let copy_len = msg.len().min(64);
        payload[..copy_len].copy_from_slice(&msg[..copy_len]);
        Self::apply_checksum(&mut payload, checksum_type);

        let mut report = [0u8; 65];
        report[0] = 0x00; // Report ID 0
        report[1..65].copy_from_slice(&payload);

        dev.send_feature_report(&report)
            .map_err(|e| format!("send_feature_report error: {e}"))
    }

    pub fn read_feature(&self, device_path: &str) -> Result<Vec<u8>, String> {
        let api = self.api.lock().map_err(|e| format!("hid lock error: {e}"))?;
        let dev = Self::open_by_path(&api, device_path)?;

        let mut report = [0u8; 65];
        report[0] = 0x00;
        let n = dev
            .get_feature_report(&mut report)
            .map_err(|e| format!("get_feature_report error: {e}"))?;

        if n == 65 {
            Ok(report[1..65].to_vec())
        } else {
            Ok(report[..n.min(64)].to_vec())
        }
    }
}
