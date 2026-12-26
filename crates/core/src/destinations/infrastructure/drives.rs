//! Discos externos plugados.

#[cfg(windows)]
pub use win::external_drives;

/// Bits das letras de unidade presentes (muda quando um disco entra ou sai).
/// Consulta barata, feita a cada volta do motor no lugar da lista completa.
#[cfg(windows)]
pub fn drive_mask() -> u32 {
    // SAFETY: GetLogicalDrives não recebe ponteiros.
    unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() }
}

#[cfg(not(windows))]
pub fn drive_mask() -> u32 {
    0
}

#[cfg(windows)]
mod win {
    use std::path::PathBuf;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        BusTypeUsb, CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW,
        GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
        STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
    };

    use crate::destinations::domain::DriveInfo;

    /// Valores de `GetDriveTypeW` (WinBase.h).
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Disco fixo ligado por USB (HD externo).
    fn is_usb(letter: char) -> bool {
        let path = wide(&format!("\\\\.\\{letter}:"));
        // SAFETY: chamadas Win32 com buffers locais de tamanho correto; o handle é fechado.
        unsafe {
            let h = CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if h == INVALID_HANDLE_VALUE {
                return false;
            }
            let query = STORAGE_PROPERTY_QUERY {
                PropertyId: StorageDeviceProperty,
                QueryType: PropertyStandardQuery,
                AdditionalParameters: [0],
            };
            let mut buf = [0u8; 1024];
            let mut ret = 0u32;
            let ok = DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                &query as *const _ as *const _,
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                buf.as_mut_ptr() as *mut _,
                buf.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            );
            CloseHandle(h);
            if ok == 0 || (ret as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
                return false;
            }
            let desc = std::ptr::read_unaligned(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
            desc.BusType == BusTypeUsb
        }
    }

    /// Pendrives e HDs externos plugados agora (nunca o disco do sistema).
    pub fn external_drives() -> Vec<DriveInfo> {
        let system = std::env::var("SystemDrive")
            .ok()
            .and_then(|s| s.chars().next())
            .unwrap_or('C')
            .to_ascii_uppercase();
        // SAFETY: GetLogicalDrives não recebe ponteiros.
        let mask = unsafe { GetLogicalDrives() };
        let mut out = Vec::new();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            if letter == system {
                continue;
            }
            let root = format!("{letter}:\\");
            let w = wide(&root);
            // SAFETY: `w` é uma string UTF-16 terminada em zero.
            let kind = unsafe { GetDriveTypeW(w.as_ptr()) };
            let external = kind == DRIVE_REMOVABLE || (kind == DRIVE_FIXED && is_usb(letter));
            if !external {
                continue;
            }
            let mut name = [0u16; 261];
            let mut serial = 0u32;
            let mut free = 0u64;
            // SAFETY: buffers locais com os tamanhos informados.
            let (has_vol, has_free) = unsafe {
                let v = GetVolumeInformationW(
                    w.as_ptr(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                    &mut serial,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                );
                let f = GetDiskFreeSpaceExW(
                    w.as_ptr(),
                    &mut free,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                (v != 0, f != 0)
            };
            if !has_vol {
                continue; // leitor de cartão vazio etc.
            }
            let len = name.iter().position(|&c| c == 0).unwrap_or(0);
            out.push(DriveInfo {
                root: PathBuf::from(&root),
                label: String::from_utf16_lossy(&name[..len]),
                serial,
                free_bytes: has_free.then_some(free),
            });
        }
        out
    }
}
