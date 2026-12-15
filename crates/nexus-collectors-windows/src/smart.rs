use compact_str::CompactString;

/// Unprivileged Windows disk SMART health and temperature snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowsDiskSmart {
    pub device_index: u32,
    pub device_path: CompactString,
    pub model: CompactString,
    pub driver_service: CompactString,
    pub temperature_celsius: Option<f64>,
    pub health_status: CompactString,
    pub wear_pct: Option<u8>,
    pub media_errors: Option<u64>,
    pub critical_warning: Option<u8>,
}

/// Decoded NVMe Health / SMART Log Page (`02h`) fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NvmeHealthLogSummary {
    pub critical_warning: u8,
    pub temperature_celsius: Option<f64>,
    pub percentage_used: u8,
    pub media_errors: u64,
}

/// Strict PnP storage controller driver service allowlist for unprivileged SMART / NVMe IOCTLs.
///
/// Intel RST / VMD (`iaStorVD`, `iaStorAC`, `vmd`) and third-party RAID controllers are explicitly
/// rejected so raw protocol-specific IOCTLs are never dispatched to proprietary RAID stacks.
pub fn is_allowed_smart_driver_service(service_name: &str) -> bool {
    matches!(
        service_name.trim().to_ascii_lowercase().as_str(),
        "stornvme" | "storahci" | "atapi"
    )
}

/// Selects the first storage controller/bus service from `[disk_svc, parent_svc, ...]` and
/// returns `Some(service)` only if it is on the safe allowlist.
///
/// Skips class/filter layers (`"disk"`, `"partmgr"`, empty strings), then validates the first
/// actual controller driver so a disallowed RAID/VMD driver is never bypassed by looking higher.
pub fn select_allowed_ancestor_service<'a>(services: &[&'a str]) -> Option<&'a str> {
    for &raw in services {
        let svc = raw.trim();
        if svc.is_empty() || svc.eq_ignore_ascii_case("disk") || svc.eq_ignore_ascii_case("partmgr")
        {
            continue;
        }
        return is_allowed_smart_driver_service(svc).then_some(svc);
    }
    None
}

/// Parses an NVMe SMART / Health Information Log Page (`02h`, 512 bytes) per NVMe specification.
pub fn parse_nvme_health_log(bytes: &[u8]) -> Option<NvmeHealthLogSummary> {
    if bytes.len() < 176 {
        return None;
    }
    let critical_warning = bytes[0];
    let temp_kelvin = u16::from_le_bytes([bytes[1], bytes[2]]);
    let temperature_celsius = if temp_kelvin > 0 {
        let c = f64::from(temp_kelvin) - 273.15;
        (-40.0..=200.0).contains(&c).then_some(c)
    } else {
        None
    };
    let percentage_used = bytes[5];
    let media_errors_u128 = u128::from_le_bytes(bytes[160..176].try_into().ok()?);
    let media_errors = u64::try_from(media_errors_u128).unwrap_or(u64::MAX);
    Some(NvmeHealthLogSummary {
        critical_warning,
        temperature_celsius,
        percentage_used,
        media_errors,
    })
}

/// Parses vendor + product model strings out of a Windows `STORAGE_DEVICE_DESCRIPTOR` buffer.
pub fn parse_storage_device_descriptor_model(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 32 {
        return None;
    }
    let read_cstr = |off_idx: usize| -> Option<String> {
        let off = u32::from_le_bytes(bytes.get(off_idx..off_idx + 4)?.try_into().ok()?) as usize;
        if off == 0 || off >= bytes.len() {
            return None;
        }
        let slice = &bytes[off..];
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        let s = String::from_utf8_lossy(&slice[..end]).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    };
    let vendor = read_cstr(12);
    let product = read_cstr(16);
    match (vendor, product) {
        (Some(v), Some(p)) => {
            if p.to_ascii_lowercase().starts_with(&v.to_ascii_lowercase()) {
                Some(p)
            } else {
                Some(format!("{v} {p}"))
            }
        }
        (None, Some(p)) => Some(p),
        (Some(v), None) => Some(v),
        (None, None) => None,
    }
}

/// Derives a normalized health status string from `PredictFailure` and NVMe `CriticalWarning`.
pub fn format_smart_health_status(
    predict_failure: Option<u32>,
    nvme_critical_warning: Option<u8>,
) -> CompactString {
    if let Some(pf) = predict_failure
        && pf != 0
    {
        return CompactString::const_new("Warning (Failure Predicted)");
    }
    if let Some(cw) = nvme_critical_warning
        && cw != 0
    {
        return CompactString::const_new("Warning");
    }
    if predict_failure.is_some() || nvme_critical_warning.is_some() {
        CompactString::const_new("Verified")
    } else {
        CompactString::const_new("Unknown")
    }
}

/// Enumerates physical disks on Windows with unprivileged SMART health and NVMe temperatures.
/// Returns an empty vector on non-Windows hosts.
pub fn read_windows_disk_smart() -> Vec<WindowsDiskSmart> {
    #[cfg(target_os = "windows")]
    {
        win32_smart::read_windows_disk_smart_impl()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "windows")]
mod win32_smart {
    use super::*;
    use std::collections::HashSet;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA, SP_DEVINFO_DATA,
        SPDRP_FRIENDLYNAME, SPDRP_SERVICE, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
        SetupDiEnumDeviceInterfaces, SetupDiGetDeviceInterfaceDetailW,
        SetupDiGetDeviceRegistryPropertyW,
    };
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_PREDICT_FAILURE,
        IOCTL_STORAGE_QUERY_PROPERTY, NVMeDataTypeLogPage, PropertyStandardQuery, ProtocolTypeNvme,
        STORAGE_DEVICE_NUMBER, STORAGE_PREDICT_FAILURE, STORAGE_PROPERTY_QUERY,
        STORAGE_PROTOCOL_DATA_DESCRIPTOR, STORAGE_PROTOCOL_SPECIFIC_DATA, StorageDeviceProperty,
        StorageDeviceProtocolSpecificProperty, StorageDeviceTemperatureProperty,
    };

    const CM_DRP_SERVICE: u32 = 5;
    const CR_SUCCESS: u32 = 0;

    #[link(name = "cfgmgr32")]
    unsafe extern "system" {
        fn CM_Get_Parent(pdn_devinst: *mut u32, dn_devinst: u32, ul_flags: u32) -> u32;
        fn CM_Get_DevNode_Registry_PropertyW(
            dn_devinst: u32,
            ul_property: u32,
            pul_reg_data_type: *mut u32,
            buffer: *mut c_void,
            pul_length: *mut u32,
            ul_flags: u32,
        ) -> u32;
    }

    struct DevInfoGuard(HDEVINFO);
    impl Drop for DevInfoGuard {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != -1 {
                // SAFETY: `self.0` was returned by `SetupDiGetClassDevsW`.
                unsafe {
                    let _ = SetupDiDestroyDeviceInfoList(self.0);
                }
            }
        }
    }

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: `self.0` is an open Win32 handle.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    fn decode_utf16_bytes(bytes: &[u8]) -> String {
        let mut units = Vec::with_capacity(bytes.len() / 2);
        for chunk in bytes.as_chunks::<2>().0 {
            let u = u16::from_le_bytes(*chunk);
            if u == 0 {
                break;
            }
            units.push(u);
        }
        String::from_utf16_lossy(&units).trim().to_string()
    }

    fn read_devinfo_reg_string(hdevinfo: HDEVINFO, devinfo: &SP_DEVINFO_DATA, prop: u32) -> String {
        let mut buf = [0u8; 512];
        let mut req_size = 0u32;
        // SAFETY: `buf` is a writable 512-byte stack buffer for a UTF-16 registry string.
        let ok = unsafe {
            SetupDiGetDeviceRegistryPropertyW(
                hdevinfo,
                devinfo,
                prop,
                ptr::null_mut(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                &raw mut req_size,
            )
        };
        if ok == 0 {
            return String::new();
        }
        let used = (req_size as usize).min(buf.len());
        decode_utf16_bytes(&buf[..used])
    }

    fn read_devnode_service(devinst: u32) -> String {
        let mut reg_type = 0u32;
        let mut buf = [0u8; 256];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` is writable for `CM_Get_DevNode_Registry_PropertyW`.
        let rc = unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                devinst,
                CM_DRP_SERVICE,
                &raw mut reg_type,
                buf.as_mut_ptr().cast::<c_void>(),
                &raw mut len,
                0,
            )
        };
        if rc != CR_SUCCESS {
            return String::new();
        }
        let used = (len as usize).min(buf.len());
        decode_utf16_bytes(&buf[..used])
    }

    fn resolve_allowed_driver_service(
        hdevinfo: HDEVINFO,
        devinfo: &SP_DEVINFO_DATA,
    ) -> Option<String> {
        let disk_svc = read_devinfo_reg_string(hdevinfo, devinfo, SPDRP_SERVICE);
        let mut chain = vec![disk_svc];
        let mut cur = devinfo.DevInst;
        for _ in 0..3 {
            let mut parent = 0u32;
            // SAFETY: `CM_Get_Parent` writes parent devinst handle when `CR_SUCCESS`.
            if unsafe { CM_Get_Parent(&raw mut parent, cur, 0) } != CR_SUCCESS || parent == 0 {
                break;
            }
            chain.push(read_devnode_service(parent));
            cur = parent;
        }
        let refs: Vec<&str> = chain.iter().map(String::as_str).collect();
        select_allowed_ancestor_service(&refs).map(ToString::to_string)
    }

    fn query_storage_device_model(handle: HANDLE) -> Option<String> {
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceProperty,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut out_buf = [0u8; 1024];
        let mut bytes_ret = 0u32;
        // SAFETY: `query` and `out_buf` are valid stack buffers for `IOCTL_STORAGE_QUERY_PROPERTY`.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                (&raw const query).cast::<c_void>(),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                out_buf.as_mut_ptr().cast::<c_void>(),
                out_buf.len() as u32,
                &raw mut bytes_ret,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        let used = (bytes_ret as usize).min(out_buf.len());
        parse_storage_device_descriptor_model(&out_buf[..used])
    }

    fn query_nvme_health_log(handle: HANDLE) -> Option<NvmeHealthLogSummary> {
        const NVME_LOG_LEN: usize = 512;
        let header_prefix = 8usize; // PropertyId (4) + QueryType (4)
        let spec_size = size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>();
        let total_size = header_prefix + spec_size + NVME_LOG_LEN;
        let mut buf = vec![0u8; total_size];

        // Fill STORAGE_PROPERTY_QUERY prefix
        let prop_id = StorageDeviceProtocolSpecificProperty as u32;
        let query_type = PropertyStandardQuery as u32;
        buf[0..4].copy_from_slice(&prop_id.to_le_bytes());
        buf[4..8].copy_from_slice(&query_type.to_le_bytes());

        let spec = STORAGE_PROTOCOL_SPECIFIC_DATA {
            ProtocolType: ProtocolTypeNvme,
            DataType: NVMeDataTypeLogPage as u32,
            ProtocolDataRequestValue: 0x02, // Health / SMART Information Log
            ProtocolDataRequestSubValue: 0,
            ProtocolDataOffset: spec_size as u32,
            ProtocolDataLength: NVME_LOG_LEN as u32,
            FixedProtocolReturnData: 0,
            ProtocolDataRequestSubValue2: 0,
            ProtocolDataRequestSubValue3: 0,
            ProtocolDataRequestSubValue4: 0,
        };
        // SAFETY: `buf[8..8 + spec_size]` is aligned enough via `write_unaligned` inside `buf`.
        unsafe {
            ptr::write_unaligned(
                buf.as_mut_ptr()
                    .add(header_prefix)
                    .cast::<STORAGE_PROTOCOL_SPECIFIC_DATA>(),
                spec,
            );
        }

        let mut bytes_ret = 0u32;
        // SAFETY: `buf` serves as both input query and output `STORAGE_PROTOCOL_DATA_DESCRIPTOR` + log data.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                buf.as_ptr().cast::<c_void>(),
                total_size as u32,
                buf.as_mut_ptr().cast::<c_void>(),
                total_size as u32,
                &raw mut bytes_ret,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        let used = (bytes_ret as usize).min(buf.len());
        if used < size_of::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>() {
            return None;
        }
        // SAFETY: `used >= size_of::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>()`.
        let desc =
            unsafe { ptr::read_unaligned(buf.as_ptr().cast::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>()) };
        let data_off = 8usize.saturating_add(desc.ProtocolSpecificData.ProtocolDataOffset as usize);
        let data_len = desc.ProtocolSpecificData.ProtocolDataLength as usize;
        let end = data_off.checked_add(data_len)?;
        if end > used {
            return None;
        }
        parse_nvme_health_log(&buf[data_off..end])
    }

    fn query_storage_temperature_fallback(handle: HANDLE) -> Option<f64> {
        // `STORAGE_TEMPERATURE_DATA_DESCRIPTOR` layout (winioctl.h):
        // Version (u32), Size (u32), CriticalTemperature (i16), WarningTemperature (i16),
        // InfoCount (u16), Reserved0 ([u8; 2]), Reserved1 ([u32; 2]),
        // TemperatureInfo[0] = { Index: u16, Temperature: i16, OverThreshold: i16, UnderThreshold: i16, ... }
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceTemperatureProperty,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut out_buf = [0u8; 256];
        let mut bytes_ret = 0u32;
        // SAFETY: `query` and `out_buf` are valid stack buffers.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                (&raw const query).cast::<c_void>(),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                out_buf.as_mut_ptr().cast::<c_void>(),
                out_buf.len() as u32,
                &raw mut bytes_ret,
                ptr::null_mut(),
            )
        };
        if ok == 0 || (bytes_ret as usize) < 40 {
            return None;
        }
        let info_count = u16::from_le_bytes([out_buf[12], out_buf[13]]);
        if info_count == 0 {
            return None;
        }
        let temp_c = i16::from_le_bytes([out_buf[26], out_buf[27]]);
        let c = f64::from(temp_c);
        (-40.0..=150.0).contains(&c).then_some(c)
    }

    fn query_predict_failure(handle: HANDLE) -> Option<u32> {
        let mut pf = STORAGE_PREDICT_FAILURE {
            PredictFailure: 0,
            VendorSpecific: [0; 512],
        };
        let mut bytes_ret = 0u32;
        // SAFETY: `pf` matches `STORAGE_PREDICT_FAILURE` output layout.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_PREDICT_FAILURE,
                ptr::null(),
                0,
                (&raw mut pf).cast::<c_void>(),
                size_of::<STORAGE_PREDICT_FAILURE>() as u32,
                &raw mut bytes_ret,
                ptr::null_mut(),
            )
        };
        if ok != 0 {
            Some(pf.PredictFailure)
        } else {
            None
        }
    }

    pub(super) fn read_windows_disk_smart_impl() -> Vec<WindowsDiskSmart> {
        let mut out = Vec::new();
        let disk_guid = GUID_DEVINTERFACE_DISK;
        // SAFETY: Enumerates present disk device interfaces via SetupAPI.
        let hdevinfo = unsafe {
            windows_sys::Win32::Devices::DeviceAndDriverInstallation::SetupDiGetClassDevsW(
                &raw const disk_guid,
                ptr::null(),
                ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        };
        if hdevinfo == 0 || hdevinfo == -1 {
            return out;
        }
        let _dev_guard = DevInfoGuard(hdevinfo);

        let mut seen_indices = HashSet::new();
        let mut index = 0u32;
        loop {
            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                InterfaceClassGuid: windows_sys::core::GUID::from_u128(0),
                Flags: 0,
                Reserved: 0,
            };
            // SAFETY: `iface_data.cbSize` is initialized.
            let enum_ok = unsafe {
                SetupDiEnumDeviceInterfaces(
                    hdevinfo,
                    ptr::null(),
                    &raw const disk_guid,
                    index,
                    &raw mut iface_data,
                )
            };
            if enum_ok == 0 {
                break;
            }
            index += 1;

            let mut req_size = 0u32;
            // SAFETY: First call queries required detail buffer size.
            unsafe {
                let _ = SetupDiGetDeviceInterfaceDetailW(
                    hdevinfo,
                    &raw const iface_data,
                    ptr::null_mut(),
                    0,
                    &raw mut req_size,
                    ptr::null_mut(),
                );
            }
            if !(8..=8192).contains(&req_size) {
                continue;
            }

            let mut detail_buf = vec![0u8; req_size as usize];
            // `SP_DEVICE_INTERFACE_DETAIL_DATA_W::cbSize` is 8 on 64-bit, 6 on 32-bit.
            let cb_detail = if size_of::<usize>() == 8 { 8u32 } else { 6u32 };
            detail_buf[0..4].copy_from_slice(&cb_detail.to_le_bytes());

            let mut devinfo = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ClassGuid: windows_sys::core::GUID::from_u128(0),
                DevInst: 0,
                Reserved: 0,
            };
            // SAFETY: `detail_buf` has `req_size` bytes and `cbSize` is initialized.
            let detail_ok = unsafe {
                SetupDiGetDeviceInterfaceDetailW(
                    hdevinfo,
                    &raw const iface_data,
                    detail_buf.as_mut_ptr().cast(),
                    req_size,
                    ptr::null_mut(),
                    &raw mut devinfo,
                )
            };
            if detail_ok == 0 {
                continue;
            }

            let Some(driver_service) = resolve_allowed_driver_service(hdevinfo, &devinfo) else {
                continue;
            };

            let friendly_name = read_devinfo_reg_string(hdevinfo, &devinfo, SPDRP_FRIENDLYNAME);
            let path_bytes = &detail_buf[4..];
            let device_path = decode_utf16_bytes(path_bytes);
            if device_path.is_empty() {
                continue;
            }

            let mut wide_path: Vec<u16> = device_path.encode_utf16().collect();
            wide_path.push(0);

            // SAFETY: `dwDesiredAccess = 0` queries storage properties unprivileged without admin.
            let handle = unsafe {
                CreateFileW(
                    wide_path.as_ptr(),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    ptr::null(),
                    OPEN_EXISTING,
                    0,
                    ptr::null_mut(),
                )
            };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                continue;
            }
            let _hguard = HandleGuard(handle);

            let mut dev_num = STORAGE_DEVICE_NUMBER {
                DeviceType: 0,
                DeviceNumber: 0,
                PartitionNumber: 0,
            };
            let mut bytes_ret = 0u32;
            // SAFETY: `dev_num` receives `STORAGE_DEVICE_NUMBER`.
            let got_num = unsafe {
                DeviceIoControl(
                    handle,
                    IOCTL_STORAGE_GET_DEVICE_NUMBER,
                    ptr::null(),
                    0,
                    (&raw mut dev_num).cast::<c_void>(),
                    size_of::<STORAGE_DEVICE_NUMBER>() as u32,
                    &raw mut bytes_ret,
                    ptr::null_mut(),
                )
            };
            let device_index = if got_num != 0 {
                dev_num.DeviceNumber
            } else {
                index
            };
            if !seen_indices.insert(device_index) {
                continue;
            }

            let model = query_storage_device_model(handle)
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| {
                    if friendly_name.is_empty() {
                        format!("PhysicalDrive{device_index}")
                    } else {
                        friendly_name
                    }
                });

            let nvme_health = if driver_service.eq_ignore_ascii_case("stornvme") {
                query_nvme_health_log(handle)
            } else {
                None
            };
            let temp_c = nvme_health
                .and_then(|h| h.temperature_celsius)
                .or_else(|| query_storage_temperature_fallback(handle));
            let predict_failure = query_predict_failure(handle);
            let crit_warn = nvme_health.map(|h| h.critical_warning);
            let health_status = format_smart_health_status(predict_failure, crit_warn);

            out.push(WindowsDiskSmart {
                device_index,
                device_path: CompactString::from(device_path),
                model: CompactString::from(model),
                driver_service: CompactString::from(driver_service),
                temperature_celsius: temp_c,
                health_status,
                wear_pct: nvme_health.map(|h| h.percentage_used),
                media_errors: nvme_health.map(|h| h.media_errors),
                critical_warning: crit_warn,
            });
        }

        // Also ensure unused `SetupDiEnumDeviceInfo` import warning doesn't occur
        let _ = SetupDiEnumDeviceInfo;
        out.sort_by_key(|d| d.device_index);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_smart_driver_allowlist_permits_inbox_and_blocks_raid_vmd() {
        assert!(is_allowed_smart_driver_service("stornvme"));
        assert!(is_allowed_smart_driver_service("StorNVMe"));
        assert!(is_allowed_smart_driver_service("storahci"));
        assert!(is_allowed_smart_driver_service("atapi"));

        assert!(!is_allowed_smart_driver_service("iaStorVD"));
        assert!(!is_allowed_smart_driver_service("iaStorAC"));
        assert!(!is_allowed_smart_driver_service("vmd"));
        assert!(!is_allowed_smart_driver_service("nvraid"));
        assert!(!is_allowed_smart_driver_service("megaSAS"));
        assert!(!is_allowed_smart_driver_service(""));

        assert_eq!(
            select_allowed_ancestor_service(&["disk", "stornvme"]),
            Some("stornvme")
        );
        assert_eq!(
            select_allowed_ancestor_service(&["disk", "iaStorVD", "stornvme"]),
            None
        );
        assert_eq!(select_allowed_ancestor_service(&["disk", "vmd"]), None);
        assert_eq!(
            select_allowed_ancestor_service(&["disk", "", "storahci"]),
            Some("storahci")
        );
    }

    #[test]
    fn windows_nvme_health_log_parser_decodes_kelvin_wear_and_media_errors() {
        let mut raw = [0u8; 512];
        raw[0] = 0x02; // CriticalWarning
        // 318 K -> 44.85 C
        raw[1..3].copy_from_slice(&318u16.to_le_bytes());
        raw[5] = 7; // PercentageUsed = 7%
        raw[160..168].copy_from_slice(&3u64.to_le_bytes()); // MediaErrors = 3

        let parsed = parse_nvme_health_log(&raw).expect("valid 512-byte log");
        assert_eq!(parsed.critical_warning, 0x02);
        let temp = parsed.temperature_celsius.expect("temp present");
        assert!((temp - 44.85).abs() < 1e-6);
        assert_eq!(parsed.percentage_used, 7);
        assert_eq!(parsed.media_errors, 3);

        assert!(parse_nvme_health_log(&raw[..100]).is_none());
        assert_eq!(format_smart_health_status(Some(0), Some(0)), "Verified");
        assert_eq!(format_smart_health_status(Some(0), Some(1)), "Warning");
        assert_eq!(
            format_smart_health_status(Some(1), Some(0)),
            "Warning (Failure Predicted)"
        );
    }
}
