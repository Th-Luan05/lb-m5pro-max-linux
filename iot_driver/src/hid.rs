use hidapi::{HidApi, HidDevice};
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const VENDOR_ID_COMPX: u16 = 0x3151;
pub const PID_M5PRO_MAX_WIRED: u16 = 0x4026; // 16422 -> Device id: 2285
pub const PID_M5PRO_MAX_DOCK: u16 = 0x402D; // 16429 -> DangleCommon mouse_id: 2147485933
pub const PID_M5PRO_MAX_BLE: u16 = 0x402C; // 16428 -> Bluetooth (Report ID 0x06 Output/Input)

/// All 13 Compx (0x3151) Bluetooth PIDs recognized by the official driver's Eh() check.
pub const BLE_PIDS_COMPX: &[u16] = &[
    0x4012, 0x4013, 0x401C, 0x401D, 0x401F, 0x4020, 0x4023, 0x4024, 0x4028, 0x402C, 0x4037,
    0x5004, 0x5027,
];

pub const ID_M5PRO_MAX_WIRED: i32 = 2285;
pub const MOUSE_ID_M5PRO_MAX_DOCK: u32 = 2_147_485_933; // 0x80000000 + 2285 -> JS checks -mouseId == -2147485933

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub is_dongle_common: bool,
    pub dev_id: i32,
    pub mouse_id: u32,
    pub is_online: bool,
    pub battery: u32,
}

struct HidState {
    api: HidApi,
    ble_paths: HashSet<String>,
    open_devs: HashMap<String, HidDevice>,
}

pub struct HidManager {
    state: Mutex<HidState>,
}

impl HidManager {
    pub fn new() -> Result<Self, String> {
        let api = HidApi::new().map_err(|e| format!("HidApi init error: {e}"))?;
        Ok(Self {
            state: Mutex::new(HidState {
                api,
                ble_paths: HashSet::new(),
                open_devs: HashMap::new(),
            }),
        })
    }

    /// Enumerate supported Lingbao M5PRO MAX HID interfaces (wired, 2.4GHz dock, Bluetooth).
    pub fn scan_devices(&self) -> Vec<DiscoveredDevice> {
        let mut st = match self.state.lock() {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };
        if st.api.refresh_devices().is_err() {
            return Vec::new();
        }

        let mut found = Vec::new();
        let mut seen_paths = HashSet::new();
        let mut new_ble_paths = HashSet::new();
        let mut active_paths = HashSet::new();

        for info in st.api.device_list() {
            if info.vendor_id() != VENDOR_ID_COMPX {
                continue;
            }
            let pid = info.product_id();
            let path = info.path().to_string_lossy().into_owned();
            if !seen_paths.insert(path.clone()) {
                continue;
            }

            let is_m5pro = info
                .product_string()
                .map(|s| s.to_ascii_uppercase().contains("M5PRO"))
                .unwrap_or(false);

            if (BLE_PIDS_COMPX.contains(&pid) && (is_m5pro || pid == PID_M5PRO_MAX_BLE))
                || (info.interface_number() == -1 && is_m5pro)
            {
                new_ble_paths.insert(path.clone());
                active_paths.insert(path.clone());
                let is_online = st.open_devs.contains_key(&path)
                    || st.api.open_path(info.path()).is_ok();
                found.push(DiscoveredDevice {
                    path,
                    vid: info.vendor_id(),
                    pid,
                    is_dongle_common: false,
                    dev_id: ID_M5PRO_MAX_WIRED,
                    mouse_id: 0,
                    is_online,
                    battery: 100,
                });
                continue;
            }

            if pid != PID_M5PRO_MAX_WIRED && pid != PID_M5PRO_MAX_DOCK {
                continue;
            }

            let is_vendor_iface = (info.usage_page() == 0xFFFF && info.usage() == 0x02)
                || info.interface_number() == 2;
            if !is_vendor_iface {
                continue;
            }

            active_paths.insert(path.clone());
            let is_dongle_common = pid == PID_M5PRO_MAX_DOCK;
            let (is_online, battery) =
                Self::probe_status(&st.api, info.path(), &path, is_dongle_common, &st.open_devs);

            found.push(DiscoveredDevice {
                path,
                vid: info.vendor_id(),
                pid,
                is_dongle_common,
                dev_id: ID_M5PRO_MAX_WIRED,
                mouse_id: MOUSE_ID_M5PRO_MAX_DOCK,
                is_online,
                battery,
            });
        }

        // Drop cached handles for disconnected devices so stale fds are cleaned up immediately.
        st.open_devs.retain(|p, _| active_paths.contains(p));
        st.ble_paths = new_ble_paths;
        found
    }

    fn probe_status(
        api: &HidApi,
        cpath: &std::ffi::CStr,
        path_str: &str,
        is_dongle_common: bool,
        open_devs: &HashMap<String, HidDevice>,
    ) -> (bool, u32) {
        let owned_dev;
        let dev = if let Some(cached) = open_devs.get(path_str) {
            cached
        } else {
            match api.open_path(cpath) {
                Ok(d) => {
                    owned_dev = d;
                    &owned_dev
                }
                Err(_) => return (false, 0),
            }
        };
        if !is_dongle_common {
            return (true, 100);
        }

        // 2.4GHz dock status query (0xF7): payload[2] = battery (0..100), payload[3] = online (0/1).
        let mut req = [0u8; 65];
        req[1] = 0xF7;
        if dev.send_feature_report(&req).is_err() {
            return (false, 0);
        }
        std::thread::sleep(Duration::from_millis(20));

        let mut resp = [0u8; 65];
        match dev.get_feature_report(&mut resp) {
            Ok(n) if n >= 5 => {
                let payload = if n == 65 { &resp[1..65] } else { &resp[..n] };
                let bat = (payload[2] as u32).min(100);
                let online = payload[3] != 0;
                (online, bat)
            }
            _ => (true, 100),
        }
    }

    fn get_or_open_dev<'a>(st: &'a mut HidState, device_path: &str) -> Result<&'a HidDevice, String> {
        if !st.open_devs.contains_key(device_path) {
            let cpath = CString::new(device_path)
                .map_err(|e| format!("invalid device path: {e}"))?;
            let dev = st
                .api
                .open_path(&cpath)
                .map_err(|e| format!("failed to open HID device {device_path}: {e}"))?;
            st.open_devs.insert(device_path.to_string(), dev);
        }
        st.open_devs
            .get(device_path)
            .ok_or_else(|| "device cache error".to_string())
    }

    /// Apply checksum mode (`0 = BIT7`, `1 = BIT8`, `2 = NONE`) to a 64-byte payload.
    fn apply_checksum(payload: &mut [u8; 64], checksum_type: i32) {
        match checksum_type {
            0 => {
                let sum: u8 = payload[..7].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
                payload[7] = 0xFFu8.wrapping_sub(sum);
            }
            1 => {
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
        let mut st = self.state.lock().map_err(|e| format!("hid lock error: {e}"))?;
        let is_ble = st.ble_paths.contains(device_path);
        let dev = Self::get_or_open_dev(&mut st, device_path)?;

        let mut payload = [0u8; 64];
        let copy_len = msg.len().min(64);
        payload[..copy_len].copy_from_slice(&msg[..copy_len]);
        Self::apply_checksum(&mut payload, checksum_type);

        let res = if is_ble {
            // Drain stale movement/input reports on the persistent fd before sending.
            let mut drain = [0u8; 66];
            for _ in 0..64 {
                match dev.read_timeout(&mut drain, 0) {
                    Ok(n) if n > 0 => continue,
                    _ => break,
                }
            }
            // BLE Report ID 0x06 has 65-byte report count (1 byte Report ID + 65 bytes data = 66 bytes).
            let mut report = [0u8; 66];
            report[0] = 0x06;
            report[1..65].copy_from_slice(&payload);
            dev.write(&report)
                .map(|_| ())
                .map_err(|e| format!("ble write error: {e}"))
        } else {
            let mut report = [0u8; 65];
            report[0] = 0x00;
            report[1..65].copy_from_slice(&payload);
            dev.send_feature_report(&report)
                .map_err(|e| format!("send_feature_report error: {e}"))
        };

        if res.is_err() {
            st.open_devs.remove(device_path);
        }
        res
    }

    pub fn read_feature(&self, device_path: &str) -> Result<Vec<u8>, String> {
        let mut st = self.state.lock().map_err(|e| format!("hid lock error: {e}"))?;
        let is_ble = st.ble_paths.contains(device_path);
        let dev = Self::get_or_open_dev(&mut st, device_path)?;

        let res = if is_ble {
            let mut report = [0u8; 66];
            let deadline = Instant::now() + Duration::from_millis(700);
            let mut found = Err("ble read timeout".to_string());
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                let timeout_ms = remaining.as_millis().min(200) as i32;
                match dev.read_timeout(&mut report, timeout_ms) {
                    Ok(n) if n > 0 && report[0] == 0x06 && n >= 65 => {
                        found = Ok(report[1..65].to_vec());
                        break;
                    }
                    Ok(_) => continue,
                    Err(e) => {
                        found = Err(format!("ble read error: {e}"));
                        break;
                    }
                }
            }
            found
        } else {
            let mut report = [0u8; 65];
            report[0] = 0x00;
            match dev.get_feature_report(&mut report) {
                Ok(n) if n == 65 => Ok(report[1..65].to_vec()),
                Ok(n) => Ok(report[..n.min(64)].to_vec()),
                Err(e) => Err(format!("get_feature_report error: {e}")),
            }
        };

        if res.is_err() {
            st.open_devs.remove(device_path);
        }
        res
    }
}
