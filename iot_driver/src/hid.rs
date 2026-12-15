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

const BLE_DPI_SET_COMMAND: u8 = 0x54;
const BLE_WRITE_DELAY_MS: u64 = 70;
const BLE_DPI_SET_EXTRA_DELAY_MS: u64 = 50;
const BLE_REPORT_ID: u8 = 0x06;
const BLE_COMMAND_ENVELOPE: u8 = 0x55;
const BLE_REPORT_SIZE: usize = 66;
const DOCK_FEATURE_READ_DELAY_MS: u64 = 20;
const DANGLE_DEV_TYPE_MOUSE: i32 = 2;
const DONGLE_SELECT_TARGET: [u8; 2] = [0xF6, 0x05];
const DONGLE_GET_STATUS: [u8; 1] = [0xF7];
const DONGLE_NOTICE_READ: [u8; 1] = [0xFC];
const DONGLE_READY_POLL_ATTEMPTS: usize = 8;
const DONGLE_READY_POLL_INTERVAL: Duration = Duration::from_millis(100);
const DONGLE_STATUS_DELAY: Duration = Duration::from_millis(10);
const DONGLE_SELECT_DELAY: Duration = Duration::from_millis(50);
const DONGLE_MOUSE_SET_OPTION0: u8 = 0x53;
const DONGLE_MOUSE_RATE_OFFSET: usize = 9;

#[derive(Clone, Copy)]
enum DongleReadyState {
    Send,
    Read,
}

fn should_relay_dangle_mouse(is_dongle_common: bool, dangle_dev_type: i32) -> bool {
    is_dongle_common && dangle_dev_type == DANGLE_DEV_TYPE_MOUSE
}

fn dongle_ready(status: &[u8], state: DongleReadyState) -> bool {
    match state {
        DongleReadyState::Send => status.get(5) == Some(&1),
        DongleReadyState::Read => status.first() == Some(&1),
    }
}

fn is_dongle_high_rate_option_update(command: &[u8]) -> bool {
    command.first() == Some(&DONGLE_MOUSE_SET_OPTION0)
        && command
            .get(DONGLE_MOUSE_RATE_OFFSET)
            .map_or(false, |rate| matches!(*rate, 0x81 | 0x82 | 0x84))
}

fn send_dongle_mouse_command<W, R, S>(
    command: &[u8],
    wait_for_reply: bool,
    mut write_feature: W,
    mut read_feature: R,
    mut sleep: S,
) -> Result<Option<Vec<u8>>, String>
where
    W: FnMut(&[u8]) -> Result<(), String>,
    R: FnMut() -> Result<Vec<u8>, String>,
    S: FnMut(Duration),
{
    write_feature(&DONGLE_SELECT_TARGET)?;
    sleep(DONGLE_SELECT_DELAY);

    let mut send_ready = false;
    for _ in 0..DONGLE_READY_POLL_ATTEMPTS {
        sleep(DONGLE_READY_POLL_INTERVAL);
        write_feature(&DONGLE_GET_STATUS)?;
        sleep(DONGLE_STATUS_DELAY);
        if dongle_ready(&read_feature()?, DongleReadyState::Send) {
            send_ready = true;
            break;
        }
    }
    if !send_ready {
        return Err("2.4 GHz receiver did not become ready to send for the mouse".to_string());
    }
    write_feature(command)?;
    if !wait_for_reply {
        return Ok(None);
    }

    let mut read_ready = false;
    for _ in 0..DONGLE_READY_POLL_ATTEMPTS {
        sleep(DONGLE_READY_POLL_INTERVAL);
        write_feature(&DONGLE_GET_STATUS)?;
        sleep(DONGLE_STATUS_DELAY);
        if dongle_ready(&read_feature()?, DongleReadyState::Read) {
            read_ready = true;
            break;
        }
    }
    if !read_ready {
        return Err("2.4 GHz receiver did not become ready to read for the mouse".to_string());
    }

    write_feature(&DONGLE_NOTICE_READ)?;
    sleep(DONGLE_STATUS_DELAY);
    read_feature().map(Some)
}

fn ble_write_delay(command: Option<u8>) -> Duration {
    let delay_ms = BLE_WRITE_DELAY_MS
        + if command == Some(BLE_DPI_SET_COMMAND) {
            BLE_DPI_SET_EXTRA_DELAY_MS
        } else {
            0
        };
    Duration::from_millis(delay_ms)
}

fn ble_output_report(payload: &[u8; 64]) -> [u8; BLE_REPORT_SIZE] {
    let mut report = [0u8; BLE_REPORT_SIZE];
    report[0] = BLE_REPORT_ID;
    report[1] = BLE_COMMAND_ENVELOPE;
    report[2..].copy_from_slice(payload);
    report
}

fn ble_input_payload(report: &[u8], bytes_read: usize) -> Option<Vec<u8>> {
    if bytes_read != BLE_REPORT_SIZE
        || report.len() < BLE_REPORT_SIZE
        || report[0] != BLE_REPORT_ID
        || report[1] != BLE_COMMAND_ENVELOPE
    {
        return None;
    }
    Some(report[2..].to_vec())
}

fn dock_feature_read_delay(is_dongle_common: bool) -> Duration {
    if is_dongle_common {
        Duration::from_millis(DOCK_FEATURE_READ_DELAY_MS)
    } else {
        Duration::ZERO
    }
}

fn feature_report_payload(report: &[u8], bytes_read: usize) -> Result<Vec<u8>, String> {
    let bytes_read = bytes_read.min(report.len());
    if bytes_read <= 1 {
        return Err("empty HID feature report".to_string());
    }
    Ok(report[1..bytes_read].to_vec())
}

fn is_ble_candidate(pid: u16, is_m5pro: bool, interface_number: i32) -> bool {
    (BLE_PIDS_COMPX.contains(&pid) && (is_m5pro || pid == PID_M5PRO_MAX_BLE))
        || (interface_number == -1 && is_m5pro)
}

fn is_vendor_control_interface(usage_page: u16, usage: u16, interface_number: i32) -> bool {
    (usage_page == 0xFFFF && usage == 0x02) || interface_number == 2
}

fn is_ble_control_interface(usage_page: u16, usage: u16, interface_number: i32) -> bool {
    is_vendor_control_interface(usage_page, usage, interface_number)
        || (usage_page == 0xFF55 && usage == 0x0202)
}

fn should_include_ble_interface(is_vendor_interface: bool, has_vendor_interface: bool) -> bool {
    is_vendor_interface || !has_vendor_interface
}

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
    dock_paths: HashSet<String>,
    open_devs: HashMap<String, HidDevice>,
    // sendMsg completes the receiver exchange; readMsg consumes its cached reply.
    pending_feature_responses: HashMap<String, Vec<u8>>,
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
                dock_paths: HashSet::new(),
                open_devs: HashMap::new(),
                pending_feature_responses: HashMap::new(),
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
        let mut new_dock_paths = HashSet::new();
        let mut active_paths = HashSet::new();
        let device_infos: Vec<_> = st.api.device_list().collect();
        let ble_vendor_pids: HashSet<_> = device_infos
            .iter()
            .filter(|info| info.vendor_id() == VENDOR_ID_COMPX)
            .filter(|info| {
                let is_m5pro = info
                    .product_string()
                    .map(|s| s.to_ascii_uppercase().contains("M5PRO"))
                    .unwrap_or(false);
                is_ble_candidate(info.product_id(), is_m5pro, info.interface_number())
                    && is_ble_control_interface(
                        info.usage_page(),
                        info.usage(),
                        info.interface_number(),
                    )
            })
            .map(|info| info.product_id())
            .collect();

        for info in st.api.device_list() {
            if info.vendor_id() != VENDOR_ID_COMPX {
                continue;
            }
            let pid = info.product_id();
            let path = info.path().to_string_lossy().into_owned();
            if seen_paths.contains(&path) {
                continue;
            }

            let is_m5pro = info
                .product_string()
                .map(|s| s.to_ascii_uppercase().contains("M5PRO"))
                .unwrap_or(false);

            let is_ble = is_ble_candidate(pid, is_m5pro, info.interface_number());
            let is_vendor_iface = is_vendor_control_interface(
                info.usage_page(),
                info.usage(),
                info.interface_number(),
            );
            let is_ble_vendor_iface = is_ble_control_interface(
                info.usage_page(),
                info.usage(),
                info.interface_number(),
            );
            if is_ble
                && should_include_ble_interface(is_ble_vendor_iface, ble_vendor_pids.contains(&pid))
            {
                seen_paths.insert(path.clone());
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
            if is_ble {
                continue;
            }

            if pid != PID_M5PRO_MAX_WIRED && pid != PID_M5PRO_MAX_DOCK {
                continue;
            }

            if !is_vendor_iface {
                continue;
            }

            seen_paths.insert(path.clone());
            active_paths.insert(path.clone());
            let is_dongle_common = pid == PID_M5PRO_MAX_DOCK;
            if is_dongle_common {
                new_dock_paths.insert(path.clone());
            }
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
        st.pending_feature_responses
            .retain(|p, _| active_paths.contains(p));
        st.ble_paths = new_ble_paths;
        st.dock_paths = new_dock_paths;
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
        dangle_dev_type: i32,
    ) -> Result<(), String> {
        let mut st = self.state.lock().map_err(|e| format!("hid lock error: {e}"))?;
        let is_ble = st.ble_paths.contains(device_path);
        let is_dongle_common = st.dock_paths.contains(device_path);
        let relay_to_mouse = should_relay_dangle_mouse(is_dongle_common, dangle_dev_type);
        st.pending_feature_responses.remove(device_path);

        let mut payload = [0u8; 64];
        let copy_len = msg.len().min(64);
        payload[..copy_len].copy_from_slice(&msg[..copy_len]);
        Self::apply_checksum(&mut payload, checksum_type);

        let mut pending_response = None;
        let res = {
            let dev = Self::get_or_open_dev(&mut st, device_path)?;
            if is_ble {
                std::thread::sleep(ble_write_delay(msg.first().copied()));
                // Drain stale movement/input reports on the persistent fd before sending.
                let mut drain = [0u8; 66];
                for _ in 0..64 {
                    match dev.read_timeout(&mut drain, 0) {
                        Ok(n) if n > 0 => continue,
                        _ => break,
                    }
                }
                // Report ID 0x06 carries a 0x55 BLE envelope and a 64-byte USB command.
                let report = ble_output_report(&payload);
                dev.write(&report)
                    .map(|_| ())
                    .map_err(|e| format!("ble write error: {e}"))
            } else if relay_to_mouse {
                let wait_for_reply = !is_dongle_high_rate_option_update(&payload);
                match send_dongle_mouse_command(
                    &payload,
                    wait_for_reply,
                    |bytes| Self::send_raw_feature_report(dev, bytes),
                    || Self::read_raw_feature_payload(dev),
                    std::thread::sleep,
                ) {
                    Ok(response) => {
                        pending_response = response;
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            } else {
                Self::send_raw_feature_report(dev, &payload)
            }
        };

        if res.is_err() {
            st.open_devs.remove(device_path);
        }
        if let Some(response) = pending_response {
            st.pending_feature_responses
                .insert(device_path.to_string(), response);
        }
        res
    }

    fn send_raw_feature_report(dev: &HidDevice, payload: &[u8]) -> Result<(), String> {
        let mut report = [0u8; 65];
        let copy_len = payload.len().min(64);
        report[1..1 + copy_len].copy_from_slice(&payload[..copy_len]);
        dev.send_feature_report(&report)
            .map_err(|e| format!("send_feature_report error: {e}"))
    }

    fn read_raw_feature_payload(dev: &HidDevice) -> Result<Vec<u8>, String> {
        let mut report = [0u8; 65];
        report[0] = 0x00;
        let n = dev
            .get_feature_report(&mut report)
            .map_err(|e| format!("get_feature_report error: {e}"))?;
        feature_report_payload(&report, n)
    }

    pub fn read_feature(&self, device_path: &str) -> Result<Vec<u8>, String> {
        let mut st = self.state.lock().map_err(|e| format!("hid lock error: {e}"))?;
        if let Some(response) = st.pending_feature_responses.remove(device_path) {
            return Ok(response);
        }
        let is_ble = st.ble_paths.contains(device_path);
        let is_dongle_common = st.dock_paths.contains(device_path);
        let dev = Self::get_or_open_dev(&mut st, device_path)?;

        let res = if is_ble {
            let mut report = [0u8; BLE_REPORT_SIZE];
            let deadline = Instant::now() + Duration::from_millis(700);
            let mut found = Err("ble read timeout".to_string());
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                let timeout_ms = remaining.as_millis().min(200) as i32;
                match dev.read_timeout(&mut report, timeout_ms) {
                    Ok(n) if n > 0 => {
                        if let Some(payload) = ble_input_payload(&report, n) {
                            found = Ok(payload);
                            break;
                        }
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
            std::thread::sleep(dock_feature_read_delay(is_dongle_common));
            Self::read_raw_feature_payload(dev)
        };

        if res.is_err() {
            st.open_devs.remove(device_path);
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ble_uses_vendor_collection_when_available() {
        assert!(should_include_ble_interface(true, true));
        assert!(!should_include_ble_interface(false, true));
    }

    #[test]
    fn ble_keeps_legacy_fallback_without_vendor_collection() {
        assert!(should_include_ble_interface(false, false));
    }

    #[test]
    fn vendor_collection_matches_usage_or_interface_number() {
        assert!(is_vendor_control_interface(0xFFFF, 0x02, -1));
        assert!(is_vendor_control_interface(0x0001, 0x02, 2));
        assert!(!is_vendor_control_interface(0x0001, 0x02, -1));
    }

    #[test]
    fn ble_vendor_collection_matches_the_windows_driver_usage_pair() {
        assert!(is_ble_control_interface(0xFF55, 0x0202, -1));
        assert!(is_ble_control_interface(0xFFFF, 0x02, -1));
        assert!(is_ble_control_interface(0x0001, 0x02, 2));
        assert!(!is_ble_control_interface(0xFF55, 0x0201, -1));
    }

    #[test]
    fn ble_candidate_detection_preserves_existing_device_rules() {
        assert!(is_ble_candidate(PID_M5PRO_MAX_BLE, false, 0));
        assert!(is_ble_candidate(0x4012, true, 0));
        assert!(is_ble_candidate(0x9999, true, -1));
        assert!(!is_ble_candidate(0x9999, false, -1));
    }

    #[test]
    fn ble_dpi_write_includes_the_extra_device_settle_delay() {
        assert_eq!(
            ble_write_delay(Some(BLE_DPI_SET_COMMAND)),
            Duration::from_millis(120)
        );
        assert_eq!(ble_write_delay(Some(0x53)), Duration::from_millis(70));
    }

    #[test]
    fn ble_report_frames_the_usb_command_with_the_required_envelope() {
        let payload = std::array::from_fn(|i| i as u8);
        let report = ble_output_report(&payload);
        assert_eq!(report.len(), BLE_REPORT_SIZE);
        assert_eq!(&report[..2], &[BLE_REPORT_ID, BLE_COMMAND_ENVELOPE]);
        assert_eq!(&report[2..], payload);
    }

    #[test]
    fn ble_input_strips_report_id_and_envelope_and_rejects_unrelated_reports() {
        let mut report = [0u8; BLE_REPORT_SIZE];
        report[0] = BLE_REPORT_ID;
        report[1] = BLE_COMMAND_ENVELOPE;
        report[2..].copy_from_slice(&std::array::from_fn::<_, 64, _>(|i| i as u8));
        assert_eq!(
            ble_input_payload(&report, BLE_REPORT_SIZE).unwrap(),
            (0..64).map(|i| i as u8).collect::<Vec<_>>()
        );

        assert!(ble_input_payload(&report, BLE_REPORT_SIZE - 1).is_none());
        report[0] = 0x01;
        assert!(ble_input_payload(&report, BLE_REPORT_SIZE).is_none());
        report[0] = BLE_REPORT_ID;
        report[1] = 0x77;
        assert!(ble_input_payload(&report, BLE_REPORT_SIZE).is_none());
    }

    #[test]
    fn dongle_feature_reads_wait_for_the_device_response() {
        assert_eq!(
            dock_feature_read_delay(true),
            Duration::from_millis(DOCK_FEATURE_READ_DELAY_MS)
        );
        assert_eq!(dock_feature_read_delay(false), Duration::ZERO);
    }

    #[test]
    fn feature_report_payload_strips_report_id_for_short_and_full_reports() {
        let report = [0x00, 0xD4, 0x02, 0x03];
        assert_eq!(feature_report_payload(&report, 4).unwrap(), [0xD4, 0x02, 0x03]);
        assert_eq!(feature_report_payload(&report, 3).unwrap(), [0xD4, 0x02]);
        assert!(feature_report_payload(&report, 1).is_err());
        assert!(feature_report_payload(&report, 0).is_err());
    }

    #[test]
    fn dock_mouse_commands_require_relay_but_direct_commands_do_not() {
        assert!(should_relay_dangle_mouse(true, DANGLE_DEV_TYPE_MOUSE));
        assert!(!should_relay_dangle_mouse(false, DANGLE_DEV_TYPE_MOUSE));
        assert!(!should_relay_dangle_mouse(true, 0));
        assert!(!should_relay_dangle_mouse(true, 1));
    }

    #[test]
    fn dongle_mouse_command_selects_polls_sends_and_reads_in_order() {
        let command = [0xD4, 0x00, 0x00];
        let mut writes = Vec::new();
        let mut reads = vec![
            vec![0, 0, 0, 0, 0, 1],
            vec![1, 0, 0, 0, 0, 1],
            vec![0xD4, 0x00, 0x00],
        ]
        .into_iter();
        let reply = send_dongle_mouse_command(
            &command,
            true,
            |bytes| {
                writes.push(bytes.to_vec());
                Ok(())
            },
            || Ok(reads.next().expect("expected dongle status or mouse reply")),
            |_| {},
        )
        .unwrap();

        assert_eq!(
            writes,
            vec![
                vec![0xF6, 0x05],
                vec![0xF7],
                command.to_vec(),
                vec![0xF7],
                vec![0xFC],
            ]
        );
        assert_eq!(reply, Some(vec![0xD4, 0x00, 0x00]));
    }

    #[test]
    fn dongle_mouse_command_fails_when_receiver_never_becomes_ready() {
        let mut status_polls = 0;
        let result = send_dongle_mouse_command(
            &[0xD4],
            true,
            |_| Ok(()),
            || {
                status_polls += 1;
                Ok(vec![0; 6])
            },
            |_| {},
        );
        assert!(result.unwrap_err().contains("ready to send"));
        assert_eq!(status_polls, DONGLE_READY_POLL_ATTEMPTS);
    }

    #[test]
    fn dock_high_rate_change_is_sent_without_waiting_for_a_reply() {
        let mut command = [0u8; 64];
        command[0] = DONGLE_MOUSE_SET_OPTION0;
        command[DONGLE_MOUSE_RATE_OFFSET] = 0x84;
        assert!(is_dongle_high_rate_option_update(&command));

        let mut writes = Vec::new();
        let result = send_dongle_mouse_command(
            &command,
            false,
            |bytes| {
                writes.push(bytes.to_vec());
                Ok(())
            },
            || Ok(vec![0, 0, 0, 0, 0, 1]),
            |_| {},
        )
        .unwrap();

        assert_eq!(result, None);
        assert_eq!(writes, vec![DONGLE_SELECT_TARGET.to_vec(), DONGLE_GET_STATUS.to_vec(), command.to_vec()]);
    }

    #[test]
    fn ordinary_dock_commands_still_wait_for_the_mouse_reply() {
        assert_eq!(
            is_dongle_high_rate_option_update(&[
                DONGLE_MOUSE_SET_OPTION0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                2
            ]),
            false
        );
        assert!(!is_dongle_high_rate_option_update(&[
            0x54, 0, 0, 0, 0, 0, 0, 0, 0, 0x84
        ]));
    }
}
