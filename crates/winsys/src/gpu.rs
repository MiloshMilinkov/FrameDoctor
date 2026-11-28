//! GPU adapters (DXGI + D3D12 feature queries) and PCIe links (SetupAPI device properties).
//!
//! dxgi.dll and d3d12.dll are loaded at run time, never imported: overlay tools such as
//! RivaTuner inject themselves into any process that loads them (about 50 MB in the tray
//! process). The app runs `adapters()` in a short-lived child process (`--probe-gpus`).

use std::mem::size_of;

use framedoctor_core::model::{GpuAdapter, PcieLink};
use framedoctor_core::traits::ProbeError;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_PRESENT, GUID_DEVCLASS_DISPLAY, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
    SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_DeviceDesc, DEVPROPTYPE};
use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO, D3DKMT_WDDM_2_7_CAPS, D3DKMTCloseAdapter,
    D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, KMTQAITYPE_WDDM_2_7_CAPS,
};
use windows::Win32::Foundation::{DEVPROPKEY, LUID};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_ARCHITECTURE1, D3D12_FEATURE_D3D12_OPTIONS16, D3D12_FEATURE_DATA_ARCHITECTURE1,
    D3D12_FEATURE_DATA_D3D12_OPTIONS16, ID3D12Device,
};
use windows::Win32::Graphics::Dxgi::{DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIFactory1};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{GUID, HRESULT, Interface, PCSTR, s, w};

type CreateFactoryFn = unsafe extern "system" fn(*const GUID, *mut *mut std::ffi::c_void) -> HRESULT;
type CreateDeviceFn = unsafe extern "system" fn(*mut std::ffi::c_void, D3D_FEATURE_LEVEL, *const GUID, *mut *mut std::ffi::c_void) -> HRESULT;

/// Address of `name` in `dll`, loading the DLL on first use.
fn proc_address(dll: windows::core::PCWSTR, name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    // SAFETY: loading a system DLL by name and looking up an exported function.
    unsafe {
        let module = LoadLibraryW(dll).ok()?;
        GetProcAddress(module, name)
    }
}

fn create_factory() -> Result<IDXGIFactory1, ProbeError> {
    let f = proc_address(w!("dxgi.dll"), s!("CreateDXGIFactory1")).ok_or_else(|| ProbeError("dxgi.dll is not available".into()))?;
    // SAFETY: CreateDXGIFactory1 has exactly this signature; the out-pointer becomes an owned interface.
    unsafe {
        let f: CreateFactoryFn = std::mem::transmute(f);
        let mut raw = std::ptr::null_mut();
        f(&IDXGIFactory1::IID, &mut raw).ok().map_err(|e| ProbeError(format!("DXGI: {e}")))?;
        Ok(IDXGIFactory1::from_raw(raw))
    }
}

fn create_device(adapter: &IDXGIAdapter1) -> Option<ID3D12Device> {
    let f = proc_address(w!("d3d12.dll"), s!("D3D12CreateDevice"))?;
    // SAFETY: D3D12CreateDevice has exactly this signature; the out-pointer becomes an owned interface.
    unsafe {
        let f: CreateDeviceFn = std::mem::transmute(f);
        let mut raw = std::ptr::null_mut();
        f(adapter.as_raw(), D3D_FEATURE_LEVEL_11_0, &ID3D12Device::IID, &mut raw).ok().ok()?;
        (!raw.is_null()).then(|| ID3D12Device::from_raw(raw))
    }
}

use crate::wide::from_wide;
use crate::wmi;

/// D3D12 facts for one adapter: (UMA, GPU upload heap = Resizable BAR on).
fn d3d12_facts(adapter: &IDXGIAdapter1) -> (Option<bool>, Option<bool>) {
    let Some(device) = create_device(adapter) else { return (None, None) };
    let mut arch = D3D12_FEATURE_DATA_ARCHITECTURE1::default();
    // SAFETY: struct and size match the feature.
    let uma = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_ARCHITECTURE1, &mut arch as *mut _ as *mut _, size_of::<D3D12_FEATURE_DATA_ARCHITECTURE1>() as u32)
    }
    .ok()
    .map(|_| arch.UMA.as_bool());
    let mut o16 = D3D12_FEATURE_DATA_D3D12_OPTIONS16::default();
    // SAFETY: as above; older runtimes return an error, which means "can't tell".
    let upload = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS16, &mut o16 as *mut _ as *mut _, size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS16>() as u32)
    }
    .ok()
    .map(|_| o16.GPUUploadHeapSupported.as_bool());
    (uma, upload)
}

/// (supported, enabled) for hardware-accelerated GPU scheduling, from the driver's WDDM 2.7
/// capabilities. `None` when the driver doesn't report them (older than WDDM 2.7).
fn hags_caps(luid: LUID) -> Option<(bool, bool)> {
    let mut open = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: luid, hAdapter: 0 };
    // SAFETY: documented D3DKMT calls from gdi32; the adapter handle is closed below.
    unsafe {
        if D3DKMTOpenAdapterFromLuid(&mut open).is_err() {
            return None;
        }
        let mut caps = D3DKMT_WDDM_2_7_CAPS::default();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: open.hAdapter,
            Type: KMTQAITYPE_WDDM_2_7_CAPS,
            pPrivateDriverData: &mut caps as *mut _ as *mut std::ffi::c_void,
            PrivateDriverDataSize: size_of::<D3DKMT_WDDM_2_7_CAPS>() as u32,
        };
        let ok = D3DKMTQueryAdapterInfo(&mut query).is_ok();
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: open.hAdapter });
        // Bit 0: HwSchSupported, bit 1: HwSchEnabled.
        let bits = caps.Anonymous.Anonymous._bitfield;
        ok.then_some((bits & 1 != 0, bits & 2 != 0))
    }
}

/// Runs `adapters()` in a child process (`<exe> --probe-gpus`) so graphics DLLs, and anything
/// that hooks them, never load into the long-running tray process.
pub fn adapters_out_of_process() -> Result<Vec<GpuAdapter>, ProbeError> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| ProbeError(e.to_string()))?;
    let out = std::process::Command::new(exe)
        .arg("--probe-gpus")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| ProbeError(format!("couldn't start the GPU probe: {e}")))?;
    serde_json::from_slice(&out.stdout).map_err(|_| ProbeError(format!("the GPU probe failed: {}", String::from_utf8_lossy(&out.stderr).trim())))
}

/// Body of `<exe> --probe-gpus`: prints the adapters as JSON. Returns the exit code.
pub fn probe_gpus_main() -> i32 {
    match adapters() {
        Ok(a) => {
            println!("{}", serde_json::to_string(&a).unwrap_or_else(|_| "[]".into()));
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Hardware adapters (software adapters skipped), with driver details from WMI where the names match.
pub fn adapters() -> Result<Vec<GpuAdapter>, ProbeError> {
    let factory = create_factory()?;
    let drivers = wmi::video_drivers().unwrap_or_default();
    let mut out = Vec::new();
    for i in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else { break };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let name = from_wide(&desc.Description);
        let luid = ((desc.AdapterLuid.HighPart as u32 as u64) << 32) | u64::from(desc.AdapterLuid.LowPart);
        if out.iter().any(|a: &GpuAdapter| a.luid == luid) {
            continue;
        }
        let (uma, upload_heap) = d3d12_facts(&adapter);
        let (hags_supported, hags_enabled) = hags_caps(desc.AdapterLuid).unzip();
        let driver = drivers.iter().find(|d| d.name.trim().eq_ignore_ascii_case(name.trim()));
        out.push(GpuAdapter {
            name,
            vendor_id: desc.VendorId,
            luid,
            dedicated_vram: desc.DedicatedVideoMemory as u64,
            uma,
            upload_heap,
            driver_version: driver.and_then(|d| d.version.clone()),
            driver_date: driver.and_then(|d| d.date),
            hags_supported,
            hags_enabled,
        });
    }
    Ok(out)
}

const PCI_FMTID: GUID = GUID::from_u128(0x3ab22e31_8264_4b4e_9af5_a8d2d8e33e62);
const CURRENT_SPEED: DEVPROPKEY = DEVPROPKEY { fmtid: PCI_FMTID, pid: 9 };
const CURRENT_WIDTH: DEVPROPKEY = DEVPROPKEY { fmtid: PCI_FMTID, pid: 10 };
const MAX_SPEED: DEVPROPKEY = DEVPROPKEY { fmtid: PCI_FMTID, pid: 11 };
const MAX_WIDTH: DEVPROPKEY = DEVPROPKEY { fmtid: PCI_FMTID, pid: 12 };

struct DevInfo(HDEVINFO);

impl Drop for DevInfo {
    fn drop(&mut self) {
        // SAFETY: list created by SetupDiGetClassDevsW and destroyed once.
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

fn prop_bytes(set: &DevInfo, data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let mut kind = DEVPROPTYPE::default();
    let mut buf = vec![0u8; 512];
    let mut needed = 0u32;
    // SAFETY: buffer slice and out-pointers are valid.
    unsafe { SetupDiGetDevicePropertyW(set.0, data, key, &mut kind, Some(&mut buf), Some(&mut needed), 0) }.ok()?;
    buf.truncate(needed as usize);
    Some(buf)
}

fn prop_u32(set: &DevInfo, data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<u32> {
    let b = prop_bytes(set, data, key)?;
    (b.len() >= 4).then(|| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// PCIe links of display-class devices that report them (integrated GPUs usually don't).
pub fn pcie_links() -> Result<Vec<PcieLink>, ProbeError> {
    // SAFETY: class enumeration; the list is freed by DevInfo.
    let set = unsafe { SetupDiGetClassDevsW(Some(&GUID_DEVCLASS_DISPLAY), None, None, DIGCF_PRESENT) }
        .map_err(|e| ProbeError(format!("SetupAPI: {e}")))?;
    let set = DevInfo(set);
    let mut out = Vec::new();
    for i in 0.. {
        let mut data = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        // SAFETY: data is sized; an error ends the enumeration.
        if unsafe { SetupDiEnumDeviceInfo(set.0, i, &mut data) }.is_err() {
            break;
        }
        let (Some(cw), Some(mw), Some(cs), Some(ms)) = (
            prop_u32(&set, &data, &CURRENT_WIDTH),
            prop_u32(&set, &data, &MAX_WIDTH),
            prop_u32(&set, &data, &CURRENT_SPEED),
            prop_u32(&set, &data, &MAX_SPEED),
        ) else {
            continue;
        };
        let name = prop_bytes(&set, &data, &DEVPKEY_Device_DeviceDesc)
            .map(|b| {
                let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                from_wide(&units)
            })
            .unwrap_or_else(|| "Display adapter".into());
        out.push(PcieLink { gpu: name, current_width: cw, max_width: mw, current_gen: cs, max_gen: ms });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "queries real GPUs"]
    fn gpus_has_hardware_adapter() {
        let a = adapters().unwrap();
        assert!(!a.is_empty(), "no hardware adapter");
        assert!(a.iter().all(|a| a.vendor_id != 0x1414));
    }
}
